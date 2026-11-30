use std::sync::{Mutex, mpsc::{self, SyncSender, TrySendError}};

const QUEUE_CAPACITY: usize = 32;
const SUMMARY_CHAR_LIMIT: usize = 128;
const BODY_CHAR_LIMIT: usize = 512;

struct Notice
{
    summary: String,
    body: String,
}

fn preview(text: &str, limit: usize) -> String
{
    let mut chars = text.chars();
    let mut preview: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { preview.push('…'); }
    preview
}

impl Notice
{
    fn new(summary: &str, body: &str) -> Self
    {
        Self { summary: preview(summary, SUMMARY_CHAR_LIMIT), body: preview(body, BODY_CHAR_LIMIT) }
    }
}

#[derive(Default)]
struct Dispatcher
{
    sender: Mutex<Option<SyncSender<Notice>>>,
}

impl Dispatcher
{
    // Notification delivery can block indefinitely in the desktop service.
    // Never block the UI or create another thread for every incoming message.
    fn send(&self, notice: Notice, mut show: impl FnMut(Notice) + Send + 'static) -> bool
    {
        let mut sender = self.sender.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if sender.is_none() {
            let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
            if let Err(error) = std::thread::Builder::new().name("snack-notifications".into()).spawn(move || {
                for notice in rx { show(notice); }
            }) {
                log::warn!("Could not start desktop notification worker: {error}");
                return false;
            }
            *sender = Some(tx);
        }
        match sender.as_ref().unwrap().try_send(notice) {
            Ok(()) => true,
            // Alerts are best effort. The actual messages remain in chat/history.
            Err(TrySendError::Full(_)) => false,
            Err(TrySendError::Disconnected(_)) => {
                // A crashed worker must not disable alerts permanently. The
                // next notification will start a new worker.
                *sender = None;
                false
            }
        }
    }
}

pub fn send(summary: &str, body: &str)
{
    static DISPATCHER: Dispatcher = Dispatcher { sender: Mutex::new(None) };
    if DISPATCHER.send(Notice::new(summary, body), show) {
        log::debug!("Queued desktop alert \"{summary}\"");
    } else {
        log::warn!("Dropped desktop alert \"{summary}\": the notification worker is busy or unavailable");
    }
}

/// What the desktop shows: a title and plain or escaped body text.
#[derive(Debug)]
struct Notification
{
    summary: String,
    body: String,
}

fn prepare_notification(notice: &Notice, body_markup: Result<bool, String>) -> Result<Notification, String>
{
    let body = if body_markup? {
        // Escape once for XML character data. Literal entity spellings must
        // also survive one decode by the desktop service.
        notice.body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    } else { notice.body.clone() };
    Ok(Notification { summary: notice.summary.clone(), body })
}

#[cfg(not(test))]
fn show(notice: Notice)
{
    // Freedesktop bodies can be XML markup; native macOS/Windows bodies are
    // plain text. Query on the worker for each alert so daemon restarts or a
    // failed capability lookup cannot leave a stale rendering mode cached.
    #[cfg(all(unix, not(target_os = "macos")))]
    let body_markup = freedesktop::body_markup();
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let body_markup = Ok(false);
    #[cfg(target_os = "macos")]
    if !macos::sender_ready() { return; }
    log::debug!("Showing desktop alert \"{}\" ({} characters)", notice.summary, notice.body.chars().count());
    let started = std::time::Instant::now();
    let result = prepare_notification(&notice, body_markup).and_then(|notification| deliver(&notification));
    match result {
        Ok(()) => log::debug!("Desktop alert \"{}\" accepted by the system after {:?}", notice.summary, started.elapsed()),
        Err(error) => log::warn!("Failed to send notification \"{}\": {error}", notice.summary),
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn deliver(notification: &Notification) -> Result<(), String> { macos::deliver(notification) }

#[cfg(all(unix, not(target_os = "macos"), not(test)))]
fn deliver(notification: &Notification) -> Result<(), String> { freedesktop::deliver(notification) }

#[cfg(all(windows, not(test)))]
fn deliver(notification: &Notification) -> Result<(), String> { windows::deliver(notification) }

#[cfg(all(not(unix), not(windows), not(test)))]
fn deliver(_: &Notification) -> Result<(), String> { Err("desktop notifications are not supported here".into()) }

/// Runs a helper program and fails on a non-zero exit.
#[allow(dead_code)]
fn run(command: &mut std::process::Command) -> Result<std::process::Output, String>
{
    let output = command.stdin(std::process::Stdio::null()).output().map_err(|error| error.to_string())?;
    if output.status.success() { Ok(output) }
    else { Err(format!("{}", String::from_utf8_lossy(&output.stderr).trim())) }
}

// Linux and other freedesktop systems: libnotify's notify-send, and gdbus to
// ask the notification server whether it renders body markup. Built on every
// platform so it is always type-checked.
#[allow(dead_code)]
mod freedesktop
{
    use std::process::Command;

    pub fn capabilities_from(output: &str) -> Vec<String>
    {
        // gdbus prints a GVariant tuple: (['actions', 'body', 'body-markup'],)
        output.split('\'').skip(1).step_by(2).map(str::to_string).collect()
    }

    pub fn body_markup() -> Result<bool, String>
    {
        let output = super::run(Command::new("gdbus").args(["call", "--session", "--dest", "org.freedesktop.Notifications",
            "--object-path", "/org/freedesktop/Notifications", "--method", "org.freedesktop.Notifications.GetCapabilities"]))
            .map_err(|error| format!("Could not inspect desktop notification capabilities: {error}"))?;
        Ok(capabilities_from(&String::from_utf8_lossy(&output.stdout)).iter().any(|capability| capability == "body-markup"))
    }

    pub fn deliver(notification: &super::Notification) -> Result<(), String>
    {
        super::run(Command::new("notify-send").args(["--app-name=Snack", "--"]).arg(&notification.summary).arg(&notification.body))
            .map(|_| ())
    }
}

// Windows: a toast through PowerShell's registered app identity. The text is
// passed in environment variables, never in the script.
#[allow(dead_code)]
mod windows
{
    const SCRIPT: &str = "$m = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]; \
        $t = $m::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
        $x = $t.GetElementsByTagName('text'); \
        $null = $x.Item(0).AppendChild($t.CreateTextNode($env:SNACK_TITLE)); \
        $null = $x.Item(1).AppendChild($t.CreateTextNode($env:SNACK_BODY)); \
        $m::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe').Show([Windows.UI.Notifications.ToastNotification]::new($t))";

    pub fn deliver(notification: &super::Notification) -> Result<(), String>
    {
        let mut command = std::process::Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("SNACK_TITLE", &notification.summary).env("SNACK_BODY", &notification.body);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        super::run(&mut command).map(|_| ())
    }
}

// macOS delivers a notification on behalf of an application bundle. A
// development build has none, so its main bundle reports a registered one
// (the launching app, e.g. Terminal) to the notification center. Snack's
// own bundle is used when running from snack.app or when one is installed.
#[cfg(all(target_os = "macos", not(test)))]
mod macos
{
    #![allow(deprecated)]
    use std::sync::OnceLock;
    use objc2::rc::Retained;
    use objc2::runtime::{ AnyObject, NSObject, NSObjectProtocol, ProtocolObject };
    use objc2::{ declare_class, msg_send_id, mutability, ClassType, DeclaredClass };
    use objc2_foundation::{ NSString, NSUserNotification, NSUserNotificationCenter, NSUserNotificationCenterDelegate };

    fn registered(bundle: &str) -> bool
    {
        use objc2_app_kit::NSWorkspace;
        unsafe { NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle)) }.is_some()
    }

    /// The bundle to send as, and whether it is Snack's own main bundle.
    fn sender() -> Option<(String, bool)>
    {
        use objc2_foundation::NSBundle;
        let own = unsafe { NSBundle::mainBundle().bundleIdentifier() }.map(|bundle| bundle.to_string());
        let launcher = std::env::var("__CFBundleIdentifier").ok();
        log::debug!("Notification sender candidates: own bundle {own:?}, launcher {launcher:?}");
        if let Some(own) = own.filter(|own| registered(own)) { return Some((own, true)); }
        [Some("org.snack.snack".to_string()), launcher, Some("com.apple.Terminal".to_string())]
            .into_iter().flatten().find(|bundle| {
                let found = registered(bundle);
                log::debug!("Notification sender {bundle}: {}", if found { "registered" } else { "not registered" });
                found
            }).map(|bundle| (bundle, false))
    }

    // Report `bundle` as the main bundle's identifier. Other bundles keep
    // their own. The identifier string is leaked: it lives for the process.
    fn impersonate(bundle: &str) -> bool
    {
        use objc2::ffi;
        type Getter = unsafe extern "C" fn(*mut ffi::objc_object, *const ffi::objc_selector) -> *mut ffi::objc_object;
        static ORIGINAL: OnceLock<Getter> = OnceLock::new();
        static FAKE: OnceLock<usize> = OnceLock::new();

        unsafe extern "C" fn identifier(this: *mut ffi::objc_object, cmd: *const ffi::objc_selector) -> *mut ffi::objc_object
        {
            let main: *mut AnyObject = unsafe { objc2::msg_send![objc2::class!(NSBundle), mainBundle] };
            if this as *mut AnyObject == main && let Some(fake) = FAKE.get() { return *fake as *mut ffi::objc_object; }
            match ORIGINAL.get() { Some(original) => unsafe { original(this, cmd) }, None => std::ptr::null_mut() }
        }

        let _ = FAKE.set(Retained::into_raw(NSString::from_str(bundle)) as usize);
        unsafe {
            let class = ffi::objc_getClass(c"NSBundle".as_ptr());
            let selector = ffi::sel_registerName(c"bundleIdentifier".as_ptr());
            let method = if class.is_null() { std::ptr::null() } else { ffi::class_getInstanceMethod(class, selector) };
            let Some(original) = (!method.is_null()).then(|| ffi::method_getImplementation(method)).flatten() else { return false; };
            let _ = ORIGINAL.set(std::mem::transmute::<_, Getter>(original));
            ffi::method_setImplementation(method, std::mem::transmute::<Getter, ffi::IMP>(identifier));
        }
        true
    }

    declare_class!(
        // Clicking an alert reports here; macOS does not bring the app
        // forward by itself, so raise Snack's window.
        struct Delegate;

        unsafe impl ClassType for Delegate {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "SnackNotificationDelegate";
        }

        impl DeclaredClass for Delegate {}

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl NSUserNotificationCenterDelegate for Delegate {
            #[method(userNotificationCenter:didActivateNotification:)]
            fn did_activate(&self, _center: &NSUserNotificationCenter, _notification: &NSUserNotification)
            {
                log::debug!("Desktop alert clicked; activating the window");
                crate::instance::request_activation();
            }
        }
    );

    // The sender is chosen once per process.
    pub fn sender_ready() -> bool
    {
        static READY: OnceLock<bool> = OnceLock::new();
        *READY.get_or_init(|| {
            let Some((bundle, own)) = sender() else {
                log::warn!("No registered application can send notifications; alerts are disabled");
                return false;
            };
            if !own && !impersonate(&bundle) {
                log::warn!("Cannot send notifications as {bundle}");
                return false;
            }
            // The center keeps its delegate weakly; this one lives for the process.
            let delegate: Retained<Delegate> = unsafe { msg_send_id![Delegate::alloc(), init] };
            unsafe { NSUserNotificationCenter::defaultUserNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
            std::mem::forget(delegate);
            log::debug!("Sending notifications as {bundle}");
            true
        })
    }

    pub fn deliver(notification: &super::Notification) -> Result<(), String>
    {
        unsafe {
            let alert = NSUserNotification::new();
            alert.setTitle(Some(&NSString::from_str(&notification.summary)));
            alert.setInformativeText(Some(&NSString::from_str(&notification.body)));
            alert.setHasActionButton(false);
            NSUserNotificationCenter::defaultUserNotificationCenter().deliverNotification(&alert);
        }
        Ok(())
    }
}

// Application tests may exercise unfocused-message behavior. Never display a
// real desktop alert or contact the user's notification service in a test.
#[cfg(test)]
fn show(_: Notice) {}

#[cfg(test)]
mod tests
{
    use super::*;
    use std::sync::{Arc, Condvar, atomic::{AtomicUsize, Ordering}};
    use std::time::Duration;

    #[test]
    fn markup_capable_notifications_display_message_content_literally()
    {
        let notice = Notice::new("<alice> & friends", "<b>literal</b> &amp; <img src='file:///private/image'/>");
        let notification = prepare_notification(&notice, Ok(true)).unwrap();
        assert_eq!(notification.summary, notice.summary);
        assert_eq!(notification.body, "&lt;b&gt;literal&lt;/b&gt; &amp;amp; &lt;img src='file:///private/image'/&gt;");
        let plain = prepare_notification(&notice, Ok(false)).unwrap();
        assert_eq!(plain.body, notice.body);
    }

    #[test]
    fn unknown_capabilities_do_not_send_potential_markup_and_can_be_retried()
    {
        let notice = Notice::new("title", "<a href='https://example.invalid'>literal link</a>");
        assert!(prepare_notification(&notice, Err("service unavailable".into())).is_err());
        let recovered = prepare_notification(&notice, Ok(true)).unwrap();
        assert_eq!(recovered.body, "&lt;a href='https://example.invalid'&gt;literal link&lt;/a&gt;");
        let plain_daemon = prepare_notification(&notice, Ok(false)).unwrap();
        assert_eq!(plain_daemon.body, notice.body);
    }

    #[test]
    fn markup_escaping_happens_after_preview_truncation_without_dangling_entities()
    {
        let notice = Notice::new("title", &"&".repeat(BODY_CHAR_LIMIT + 1));
        let markup = prepare_notification(&notice, Ok(true)).unwrap();
        assert_eq!(markup.body, format!("{}…", "&amp;".repeat(BODY_CHAR_LIMIT)));
    }

    #[test]
    fn slow_backend_cannot_create_unbounded_threads_or_block_message_processing()
    {
        let dispatcher = Arc::new(Dispatcher::default());
        let (started_tx, started_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let worker_gate = gate.clone();
        let worker_active = active.clone();
        assert!(dispatcher.send(Notice::new("first", "body"), move |notice| {
            let previous = worker_active.fetch_add(1, Ordering::SeqCst);
            assert_eq!(previous, 0);
            started_tx.send(()).unwrap();
            let (ready, changed) = &*worker_gate;
            let mut ready = ready.lock().unwrap();
            while !*ready { ready = changed.wait(ready).unwrap(); }
            worker_active.fetch_sub(1, Ordering::SeqCst);
            finished_tx.send(notice.summary).unwrap();
        }));
        started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let submitter = dispatcher.clone();
        let (submitted_tx, submitted_rx) = mpsc::channel();
        let submission = std::thread::spawn(move || {
            let accepted = (0..1000).filter(|index| submitter.send(Notice::new(&format!("queued{index}"), "body"), |_| panic!("must reuse the existing worker"))).count();
            submitted_tx.send(accepted).unwrap();
        });
        let accepted = submitted_rx.recv_timeout(Duration::from_secs(1));
        let active_before_release = active.load(Ordering::SeqCst);
        // Release before asserting so a blocking-send regression fails the
        // deadline without stranding the submitter or notification worker.
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        submission.join().unwrap();
        let accepted = accepted.expect("notification queue blocked message processing");
        assert_eq!(accepted, QUEUE_CAPACITY);
        assert_eq!(active_before_release, 1);
        assert_eq!(finished_rx.recv_timeout(Duration::from_secs(1)).unwrap(), "first");
        for index in 0..accepted {
            assert_eq!(finished_rx.recv_timeout(Duration::from_secs(1)).unwrap(), format!("queued{index}"));
        }
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn freedesktop_capabilities_are_read_from_gdbus_output()
    {
        let capabilities = freedesktop::capabilities_from("(['actions', 'body', 'body-markup', 'persistence'],)\n");
        assert_eq!(capabilities, ["actions", "body", "body-markup", "persistence"]);
        assert!(freedesktop::capabilities_from("(@as [],)").is_empty());
    }

    #[test]
    fn previews_bound_unicode_payloads_without_modifying_short_messages()
    {
        let notice = Notice::new("short title", "normal body");
        assert_eq!(notice.summary, "short title");
        assert_eq!(notice.body, "normal body");
        let notice = Notice::new(&"🦀".repeat(1000), &"é".repeat(10000));
        assert_eq!(notice.summary, format!("{}…", "🦀".repeat(SUMMARY_CHAR_LIMIT)));
        assert_eq!(notice.body, format!("{}…", "é".repeat(BODY_CHAR_LIMIT)));
    }

    #[test]
    fn disconnected_worker_is_replaced_on_a_later_notification()
    {
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        drop(rx);
        let dispatcher = Dispatcher { sender: Mutex::new(Some(tx)) };
        assert!(!dispatcher.send(Notice::new("lost", "body"), |_| panic!("old sender must be detected")));
        let (shown_tx, shown_rx) = mpsc::channel();
        assert!(dispatcher.send(Notice::new("new worker", "body"), move |notice| { shown_tx.send(notice.summary).unwrap(); }));
        assert_eq!(shown_rx.recv_timeout(Duration::from_secs(1)).unwrap(), "new worker");
    }
}
