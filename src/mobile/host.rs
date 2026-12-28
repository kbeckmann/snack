//! What the engine asks the app for: folders, secrets, links, alerts, DNS and
//! logs. Shared code reaches the running app through the functions here, and
//! never learns which system it is on.
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{ Arc, Condvar, Mutex, MutexGuard, RwLock, atomic::{ AtomicU64, Ordering } };
use std::time::Duration;

use super::json::{ object, Value };

/// Called for every event. The bytes are only valid during the call.
pub type Callback = unsafe extern "C" fn(context: *mut c_void, kind: i32, data: *const u8, length: usize);

/// What an event is about. The numbers are part of the C interface
/// (`include/snack.h`): never change or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum Kind {
    Session = 1,
    Sidebar = 2,
    Conversation = 3,
    Transcript = 4,
    Members = 5,
    Composer = 6,
    Find = 7,
    Notify = 8,
    OpenUrl = 9,
    Copy = 10,
    Scroll = 11,
    Log = 12,
    Stopped = 13,
    // The app must answer these with `snack_reply`.
    SecretGet = 20,
    SecretSet = 21,
    SecretDelete = 22,
    LookupSrv = 23,
}

pub const REPLY_OK: i32 = 0;
pub const REPLY_NOT_FOUND: i32 = 1;

/// A forgotten answer must not block the engine for good.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

type Reply = (i32, Vec<u8>);
type Waiter = Box<dyn FnOnce(Reply) + Send>;

pub struct Host {
    callback: Callback,
    context: usize,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    /// Callbacks that are running, and whether no more may start.
    gate: Mutex<(usize, bool)>,
    idle: Condvar,
    waiting: Mutex<HashMap<u64, Waiter>>,
    next_request: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> { mutex.lock().unwrap_or_else(|poison| poison.into_inner()) }

/// The running app. There is one engine at a time in a process.
static HOST: RwLock<Option<Arc<Host>>> = RwLock::new(None);

fn host() -> Option<Arc<Host>> { HOST.read().unwrap_or_else(|poison| poison.into_inner()).clone() }

impl Host {
    /// Makes this the running app, unless there is one already.
    pub fn install(callback: Callback, context: *mut c_void, data_dir: PathBuf, cache_dir: PathBuf) -> Option<Arc<Self>> {
        let mut current = HOST.write().unwrap_or_else(|poison| poison.into_inner());
        if current.is_some() { return None; }
        let host = Arc::new(Self {
            callback, context: context as usize, data_dir, cache_dir, gate: Mutex::new((0, false)), idle: Condvar::new(),
            waiting: Default::default(), next_request: AtomicU64::new(1),
        });
        *current = Some(host.clone());
        Some(host)
    }

    /// Waits for running callbacks. None starts afterwards, on any thread.
    pub fn uninstall(&self) {
        let mut gate = lock(&self.gate);
        gate.1 = true;
        // Whoever waits for an answer gets none.
        lock(&self.waiting).clear();
        while gate.0 > 0 { gate = self.idle.wait(gate).unwrap_or_else(|poison| poison.into_inner()); }
        drop(gate);
        *HOST.write().unwrap_or_else(|poison| poison.into_inner()) = None;
    }

    pub fn emit(&self, kind: Kind, text: &str) {
        {
            let mut gate = lock(&self.gate);
            if gate.1 { return; }
            gate.0 += 1;
        }
        // SAFETY: the app promised a callback that works on any thread until
        // `snack_free` returns, which waits for this call (see `uninstall`).
        unsafe { (self.callback)(self.context as *mut c_void, kind as i32, text.as_ptr(), text.len()); }
        let mut gate = lock(&self.gate);
        gate.0 -= 1;
        if gate.0 == 0 { self.idle.notify_all(); }
    }

    /// Passes on the app's answer. False if nobody waits for it (any more).
    pub fn reply(&self, request: u64, reply: Reply) -> bool {
        // Released before the waiter runs.
        let waiter = lock(&self.waiting).remove(&request);
        waiter.map(|waiter| waiter(reply)).is_some()
    }

    fn ask(&self, kind: Kind, mut question: Vec<(std::borrow::Cow<'static, str>, Value)>, waiter: Waiter) -> u64 {
        let request = self.next_request.fetch_add(1, Ordering::Relaxed);
        lock(&self.waiting).insert(request, waiter);
        question.insert(0, ("request".into(), request.into()));
        self.emit(kind, &Value::Object(question).encode());
        if lock(&self.gate).1 { lock(&self.waiting).remove(&request); }
        request
    }

    fn ask_and_wait(&self, kind: Kind, question: Value) -> Result<Reply, String> {
        let Value::Object(question) = question else { unreachable!("questions are objects") };
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let request = self.ask(kind, question, Box::new(move |reply| { let _ = sender.send(reply); }));
        receiver.recv_timeout(REPLY_TIMEOUT).map_err(|_| {
            lock(&self.waiting).remove(&request);
            "the app did not answer".to_string()
        })
    }
}

/// The app's folders; see `platform::dirs`.
pub fn dirs() -> Option<crate::platform::Dirs> {
    let host = host()?;
    Some(crate::platform::Dirs { config: host.data_dir.clone(), data: host.data_dir.clone(), cache: host.cache_dir.clone() })
}

pub fn open_url(url: &str) -> Result<(), String> {
    host().ok_or("the app is gone")?.emit(Kind::OpenUrl, &object! { "url": url }.encode());
    Ok(())
}

pub fn copy(text: &str) {
    if let Some(host) = host() { host.emit(Kind::Copy, &object! { "text": text }.encode()); }
}

/// Alerts can be long; systems cut them off anyway.
const ALERT_LIMIT: usize = 512;

pub fn notify(conversation: &str, title: &str, body: &str) {
    let Some(host) = host() else { return; };
    let short: String = body.chars().take(ALERT_LIMIT).collect();
    host.emit(Kind::Notify, &object! { "conversation": conversation, "title": title, "body": short }.encode());
}

pub fn log(record: &log::Record) {
    let Some(host) = host() else { return; };
    host.emit(Kind::Log, &object! {
        "level": record.level() as usize, "target": record.target(), "text": record.args().to_string(),
    }.encode());
}

/// Looks up an SRV record name, e.g. `_xmpp-client._tcp.example.org.`.
pub async fn lookup_srv(name: String) -> Option<Vec<::xmpp::SrvRecord>> {
    let host = host()?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let request = host.ask(Kind::LookupSrv, vec![("name".into(), name.into())], Box::new(move |reply| { let _ = sender.send(reply); }));
    // Dropped when the caller stops waiting.
    struct Forget(Arc<Host>, u64);
    impl Drop for Forget { fn drop(&mut self) { lock(&self.0.waiting).remove(&self.1); } }
    let _forget = Forget(host, request);
    let (status, bytes) = receiver.await.ok()?;
    if status != REPLY_OK { return None; }
    parse_srv(std::str::from_utf8(&bytes).ok()?)
}

fn parse_srv(text: &str) -> Option<Vec<::xmpp::SrvRecord>> {
    let Value::List(records) = Value::parse(text)? else { return None; };
    records.iter().map(|record| Some(::xmpp::SrvRecord {
        host: record.text("host")?.to_owned(),
        port: record.int("port")?.try_into().ok()?,
        priority: record.int("priority")?.try_into().ok()?,
        weight: record.int("weight")?.try_into().ok()?,
    })).collect()
}

/// The app's secret store; see `storage::secrets`.
#[cfg_attr(test, allow(dead_code))]
pub mod secrets {
    use super::*;
    use crate::storage::secrets::Error;

    fn ask(kind: Kind, question: Value) -> Result<Vec<u8>, Error> {
        let host = host().ok_or_else(|| Error::Failed("the app is gone".into()))?;
        match host.ask_and_wait(kind, question).map_err(Error::Failed)? {
            (REPLY_OK, bytes) => Ok(bytes),
            (REPLY_NOT_FOUND, _) => Err(Error::NoEntry),
            (status, bytes) if bytes.is_empty() => Err(Error::Failed(format!("error {status}"))),
            (_, bytes) => Err(Error::Failed(String::from_utf8_lossy(&bytes).into_owned())),
        }
    }

    pub fn get(service: &str, user: &str) -> Result<String, Error> {
        String::from_utf8(ask(Kind::SecretGet, object! { "service": service, "user": user })?)
            .map_err(|_| Error::Failed("the saved password is not text".into()))
    }

    pub fn set(service: &str, user: &str, secret: &str) -> Result<(), Error> {
        ask(Kind::SecretSet, object! { "service": service, "user": user, "secret": secret }).map(|_| ())
    }

    pub fn delete(service: &str, user: &str) -> Result<(), Error> {
        ask(Kind::SecretDelete, object! { "service": service, "user": user }).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_srv;

    #[test]
    fn srv_answers_are_checked() {
        let records = parse_srv(r#"[{"host":"a.example.org.","port":5222,"priority":1,"weight":0}]"#).unwrap();
        assert_eq!((records[0].host.as_str(), records[0].port), ("a.example.org.", 5222));
        assert_eq!(parse_srv("[]"), Some(Vec::new()));
        for bad in ["", "{}", r#"[{"host":"a","port":70000,"priority":1,"weight":0}]"#, r#"[{"port":1}]"#] {
            assert_eq!(parse_srv(bad), None, "{bad}");
        }
    }
}
