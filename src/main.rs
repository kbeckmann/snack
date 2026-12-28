#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use iced::{ Application, Program, Theme };

mod app;
mod edit_history;
mod hang_watch;
mod http;
mod instance;
mod lightbox;
mod media;
#[cfg(target_os = "macos")]
mod memory;
mod logging;
mod notifications;
mod platform;
mod message;
mod room;
mod sqlite;
mod storage;
mod text;
mod tui;
mod subscription;
mod ui;
mod update;
mod uuid;
mod view;
#[cfg(windows)]
mod windows_shell;
mod xmpp;

pub use app::{
    AppState, FindMatch, FindState, NickCompleteState, Selection, Snack,
    ACCOUNT_JID_INPUT_ID, ACCOUNT_PASSWORD_INPUT_ID, FIND_INPUT_ID, JOIN_INPUT_ID,
    MESSAGE_INPUT_ID, MESSAGE_SCROLL_ID,
};
pub use message::Message;

#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOCATOR: memory::Allocator = memory::Allocator;

fn main() -> Result<(), Box<dyn std::error::Error>>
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
#[cfg(target_os = "macos")]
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

/// Iced's stock tokio executor starts one worker thread per CPU core. The UI's
/// async work (timers, a channel relay, short storage tasks) needs far less,
/// and every extra parked worker is another thread the scheduler may wake to
/// steal work on each event.
struct Executor(tokio::runtime::Runtime);

impl iced::Executor for Executor
{
    fn new() -> Result<Self, std::io::Error>
    {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("snack-ui-rt")
            .enable_all()
            .build()
            .map(Self)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static)
    {
        drop(self.0.spawn(future));
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R
    {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T
    {
        self.0.block_on(future)
    }
}

fn application() -> Application<impl Program<Message = Message, Theme = Theme>>
{
    return iced::application(Snack::new, Snack::update, Snack::view)
                .subscription(Snack::subscription)
                .executor::<Executor>()
                .title(Snack::title)
                .theme(Snack::theme)
                // Handle window-close ourselves so drafts are flushed to disk
                // before the app exits (see Message::WindowCloseRequested).
                .exit_on_close_request(false);
}
