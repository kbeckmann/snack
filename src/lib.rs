//! Snack's engine and its interfaces.
//!
//! `desktop` builds have the window and `--tui`. `mobile` builds have the same
//! engine behind a C ABI (see `mobile`) and no window system.

// Phone apps draw their own interface, so some of what the window and the
// terminal need from shared code is unused there.
#![cfg_attr(feature = "mobile", allow(dead_code))]

#[cfg(all(feature = "desktop", feature = "mobile"))]
compile_error!("`mobile` replaces `desktop`: add --no-default-features");
#[cfg(not(any(feature = "desktop", feature = "mobile")))]
compile_error!("pick a feature: `desktop` (default) or `mobile`");

// Shared code names iced's plain types and tasks. Without a window system
// those names come from the parts of iced that need none.
#[cfg(feature = "mobile")]
extern crate self as iced;
#[cfg(feature = "mobile")]
mod toolkit;
#[cfg(feature = "mobile")]
pub use toolkit::*;

// The engine.
mod animation;
mod app;
mod edit_history;
mod executor;
mod http;
mod labels;
mod lightbox;
mod logging;
mod media;
mod message;
mod platform;
mod room;
mod row_heights;
mod sqlite;
mod storage;
mod subscription;
mod text;
mod update;
mod uuid;
mod xmpp;

#[cfg(feature = "mobile")]
pub mod mobile;
#[cfg(feature = "mobile")]
mod notifications { pub(crate) use crate::mobile::host::notify as send; }

#[cfg(feature = "desktop")]
mod hang_watch;
#[cfg(feature = "desktop")]
mod instance;
#[cfg(all(feature = "desktop", target_os = "macos"))]
mod memory;
#[cfg(feature = "desktop")]
mod notifications;
#[cfg(feature = "desktop")]
mod tui;
#[cfg(feature = "desktop")]
mod ui;
#[cfg(feature = "desktop")]
mod view;
#[cfg(all(feature = "desktop", windows))]
mod windows_shell;

pub use app::{
    AppState, FindMatch, FindState, NickCompleteState, Selection, Snack,
    ACCOUNT_JID_INPUT_ID, ACCOUNT_PASSWORD_INPUT_ID, FIND_INPUT_ID, JOIN_INPUT_ID,
    MESSAGE_INPUT_ID, MESSAGE_SCROLL_ID,
};
pub use message::Message;

#[cfg(all(feature = "desktop", target_os = "macos"))]
#[global_allocator]
static ALLOCATOR: memory::Allocator = memory::Allocator;

/// Runs the app: the window, or the terminal interface with `--tui`.
#[cfg(feature = "desktop")]
pub fn run() -> Result<(), Box<dyn std::error::Error>>
{
    let tui = std::env::args().skip(1).any(|argument| argument == "--tui");
    init_logging(tui);
    log::info!("Snack {} starting ({} build)", env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) { "debug" } else { "release" });
    // Keep the OS lock until the UI and its worker subscriptions have stopped.
    // A secondary launch only requests activation; it never loads user state.
    let Some(_instance) = instance::acquire()? else {
        if tui { return Err("Snack is already running with this profile. Quit it first.".into()); }
        return Ok(());
    };
    if tui {
        #[cfg(windows)]
        { windows_shell::start(); windows_shell::open_console()?; }
        return tui::run();
    }
    hang_watch::start();
    // Before the window opens, so its taskbar button carries Snack's app ID.
    #[cfg(windows)]
    windows_shell::start();
    application().run()?;
    Ok(())
}

// Give the running process a real dock icon. macOS takes the dock/app icon from
// an .app bundle's .icns, not from winit's per-window icon (which it ignores), so
// a binary launched straight from the terminal would otherwise show a generic
// icon. Setting NSApplication's icon image fixes that — but it only sticks once
// the app has finished launching, so it's invoked from a short delayed message
// after startup (see Snack::new / Message::SetDockIcon), not before run().
#[cfg(all(feature = "desktop", target_os = "macos"))]
pub(crate) fn set_macos_dock_icon()
{
    use objc2::ClassType;
    use objc2_app_kit::{ NSApplication, NSApplicationActivationPolicy, NSImage };
    use objc2_foundation::{ MainThreadMarker, NSData };

    let Some(mtm) = MainThreadMarker::new() else { return; };
    let app = NSApplication::sharedApplication(mtm);

    // A binary launched straight from the terminal is not a bundled .app, so it
    // can end up without regular-app status — which drops it out of the Cmd-Tab
    // switcher (and a Dock restart can surface this). Pin it to Regular so it is
    // always a focusable, switchable app.
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let data = NSData::with_bytes(include_bytes!("../icon/snack-transparent-256.png"));
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else { return; };
    unsafe { app.setApplicationIconImage(Some(&image)); }
}

/// Default to `debug` for snack + libxmpp when built without
/// optimisations (i.e. `cargo run`). `RUST_LOG`, when set, always wins.
#[cfg(feature = "desktop")]
fn init_logging(tui: bool)
{
    // Log lines would write over the terminal interface. They are kept when
    // stderr goes elsewhere: snack --tui 2>snack.log
    if tui && std::io::IsTerminal::is_terminal(&std::io::stderr()) { return; }
    let default_filter = if cfg!(debug_assertions)
    {
        "snack=debug,xmpp=debug,info"
    }
    else
    {
        "info"
    };

    logging::init(default_filter);
}

#[cfg(feature = "desktop")]
fn application() -> iced::Application<impl iced::Program<Message = Message, Theme = iced::Theme>>
{
    return iced::application(Snack::new, Snack::update, Snack::view)
                .subscription(Snack::subscription)
                .executor::<executor::Executor>()
                .title(Snack::title)
                .theme(Snack::theme)
                // Handle window-close ourselves so drafts are flushed to disk
                // before the app exits (see Message::WindowCloseRequested).
                .exit_on_close_request(false);
}
