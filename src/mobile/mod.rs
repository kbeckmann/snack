//! The engine for phone apps, behind a small C interface.
//!
//! Nothing here belongs to one system. The app gives the engine its folders,
//! secret store, DNS answers, links and alerts through `host`, and tells it
//! when it moves to the background. iOS is the first client; an Android app
//! would call the same functions through JNI.
//!
//! `include/snack.h` declares the interface. `docs/mobile.md` describes the
//! events and actions, the threading and ownership rules, and what an Android
//! port needs.
//!
//! - `engine` runs the shared state on its own thread
//! - `model` turns that state into what the app shows
//! - `delta` sends the transcript as changes
//! - `host` is everything the engine asks the app for
//! - `action` is everything the app asks the engine for
#![warn(dead_code)]

mod action;
mod delta;
mod engine;
pub(crate) mod host;
mod json;
mod model;
mod time;

use std::ffi::c_void;
use std::panic::{ AssertUnwindSafe, catch_unwind };
use std::path::PathBuf;
use std::sync::Arc;

use engine::Input;
use host::{ Callback, Host, Kind };
use json::{ object, Value };

/// Raised when an app built for an older interface would misunderstand this
/// one. New event fields, events and actions do not raise it.
pub const ABI_VERSION: u32 = 1;

pub const OK: i32 = 0;
pub const ERROR_ARGUMENT: i32 = -1;
pub const ERROR_ENCODING: i32 = -2;
pub const ERROR_ACTION: i32 = -3;
pub const ERROR_STOPPED: i32 = -4;
pub const ERROR_THREAD: i32 = -5;
pub const ERROR_REQUEST: i32 = -6;

/// A running engine. Opaque to the app.
pub struct Engine {
    host: Arc<Host>,
    inputs: tokio::sync::mpsc::UnboundedSender<Input>,
    thread: std::thread::JoinHandle<()>,
}

/// # Safety
/// `data` must be readable for `length` bytes, or null with a length of 0.
unsafe fn bytes<'a>(data: *const u8, length: usize) -> Option<&'a [u8]> {
    if length == 0 { return Some(&[]); }
    if data.is_null() || length > isize::MAX as usize { return None; }
    // SAFETY: promised by the caller.
    Some(unsafe { std::slice::from_raw_parts(data, length) })
}

/// Turns a panic into `failure`: unwinding must not reach C.
fn guard<T>(failure: T, work: impl FnOnce() -> T) -> T { catch_unwind(AssertUnwindSafe(work)).unwrap_or(failure) }

#[unsafe(no_mangle)]
pub extern "C" fn snack_abi_version() -> u32 { ABI_VERSION }

fn start(config: &[u8], callback: Callback, context: *mut c_void) -> Result<Engine, String> {
    let config = std::str::from_utf8(config).ok().and_then(Value::parse).ok_or("The configuration is not valid JSON.")?;
    let folder = |name: &str| {
        let path = PathBuf::from(config.text(name)?);
        path.is_absolute().then_some(path)
    };
    let data = folder("data_dir").ok_or("data_dir must be an absolute path.")?;
    let cache = folder("cache_dir").ok_or("cache_dir must be an absolute path.")?;
    let host = Host::install(callback, context, data, cache).ok_or("Snack is already running in this process.")?;
    crate::logging::init(config.text("log").unwrap_or("info"));
    ::xmpp::set_srv_lookup(|name| Box::pin(host::lookup_srv(name)));

    let (inputs, receiver) = tokio::sync::mpsc::unbounded_channel();
    let running = host.clone();
    let thread = std::thread::Builder::new().name("snack-engine".into()).spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| engine::run(running.clone(), receiver)))
            .unwrap_or_else(|_| Err("Snack ran into an internal error.".into()));
        running.emit(Kind::Stopped, &object! { "error": result.err() }.encode());
    });
    match thread {
        Ok(thread) => Ok(Engine { host, inputs, thread }),
        Err(error) => { host.uninstall(); Err(error.to_string()) }
    }
}

/// Starts the engine. Returns null after an error and then, if `error` is not
/// null, stores a message there, to be freed with `snack_bytes_free`.
///
/// # Safety
/// `config` must be readable for `length` bytes. `error` and `error_length`
/// must each be null or writable. `callback` may be called from any thread
/// until `snack_free` returns, always with `context`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_start(config: *const u8, length: usize, callback: Option<Callback>, context: *mut c_void,
    error: *mut *mut u8, error_length: *mut usize) -> *mut Engine {
    guard(std::ptr::null_mut(), || {
        // SAFETY: promised by the caller.
        let result = match (unsafe { bytes(config, length) }, callback) {
            (Some(config), Some(callback)) => start(config, callback, context),
            _ => Err("The configuration or callback is missing.".into()),
        };
        match result {
            Ok(engine) => Box::into_raw(Box::new(engine)),
            Err(message) => {
                if !error.is_null() && !error_length.is_null() {
                    let message = message.into_bytes().into_boxed_slice();
                    // SAFETY: both are writable, as promised by the caller.
                    unsafe { *error_length = message.len(); *error = Box::into_raw(message).cast(); }
                }
                std::ptr::null_mut()
            }
        }
    })
}

/// Queues an action, a JSON object. Never waits. Callable from any thread,
/// also inside the callback.
///
/// # Safety
/// `engine` must come from `snack_start` and not be freed; `action` must be
/// readable for `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_send(engine: *const Engine, action: *const u8, length: usize) -> i32 {
    guard(ERROR_ARGUMENT, || {
        // SAFETY: promised by the caller.
        let (Some(engine), Some(action)) = (unsafe { engine.as_ref() }, unsafe { bytes(action, length) }) else { return ERROR_ARGUMENT; };
        let Some(action) = std::str::from_utf8(action).ok().and_then(Value::parse) else { return ERROR_ENCODING; };
        let Some(action) = action::Action::parse(&action) else { return ERROR_ACTION; };
        if engine.inputs.send(Input::Act(action)).is_ok() { OK } else { ERROR_STOPPED }
    })
}

/// Answers a request event. Callable from any thread, also inside the callback.
///
/// # Safety
/// As for `snack_send`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_reply(engine: *const Engine, request: u64, status: i32, data: *const u8, length: usize) -> i32 {
    guard(ERROR_ARGUMENT, || {
        // SAFETY: promised by the caller.
        let (Some(engine), Some(data)) = (unsafe { engine.as_ref() }, unsafe { bytes(data, length) }) else { return ERROR_ARGUMENT; };
        if engine.host.reply(request, (status, data.to_vec())) { OK } else { ERROR_REQUEST }
    })
}

/// Asks the engine to save and to close its connection. Returns at once; the
/// `stopped` event follows.
///
/// # Safety
/// `engine` must come from `snack_start` and not be freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_stop(engine: *const Engine) -> i32 {
    guard(ERROR_ARGUMENT, || {
        // SAFETY: promised by the caller.
        let Some(engine) = (unsafe { engine.as_ref() }) else { return ERROR_ARGUMENT; };
        if engine.inputs.send(Input::Stop).is_ok() { OK } else { ERROR_STOPPED }
    })
}

/// Stops the engine if it still runs, waits for it, and frees it. No callback
/// runs afterwards. Must not be called inside the callback; that is refused
/// on the engine's own thread, with nothing freed.
///
/// # Safety
/// `engine` must be null or come from `snack_start`, and no other call may use
/// it during or after this one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_free(engine: *mut Engine) -> i32 {
    guard(ERROR_ARGUMENT, || {
        // SAFETY: promised by the caller.
        let Some(running) = (unsafe { engine.as_ref() }) else { return ERROR_ARGUMENT; };
        if running.thread.thread().id() == std::thread::current().id() { return ERROR_THREAD; }
        // SAFETY: it came from `Box::into_raw`, and nobody else uses it now.
        let engine = unsafe { Box::from_raw(engine) };
        let Engine { host, inputs, thread } = *engine;
        let _ = inputs.send(Input::Stop);
        let _ = thread.join();
        host.uninstall();
        OK
    })
}

/// Frees a message from `snack_start`.
///
/// # Safety
/// `data` and `length` must be exactly what `snack_start` stored, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn snack_bytes_free(data: *mut u8, length: usize) {
    if data.is_null() { return; }
    // SAFETY: `snack_start` made it from a boxed slice of this length.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, length)) });
}
