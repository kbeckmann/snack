//! The terminal interface, `snack --tui`.
//!
//! It drives the same `Snack` state and `update` as the window does, on the
//! same tokio executor and with iced's own task and subscription runtime, but
//! without a window, GPU or display server. Only drawing (view.rs) and keys
//! (input.rs) are its own.
mod input;
mod text;
mod view;

use std::io::{IsTerminal, Write};

use crossterm::event::{self, Event};
use crossterm::{clipboard::CopyToClipboard, execute, terminal};
use iced::advanced::widget::operation::{Operation, Outcome, Scrollable};
use iced::futures::{FutureExt, StreamExt, channel::mpsc};
use iced::widget::{Id, scrollable::{AbsoluteOffset, RelativeOffset}};
use iced::{Rectangle, Size, Vector};
use iced_winit::runtime::{Action, clipboard, futures::Runtime, task, window};

use crate::{Message, Snack};
use view::View;

/// What the terminal reports.
enum Input {
    Terminal(Event),
    /// The terminal is gone or the process was asked to stop.
    HangUp,
}

/// Puts the terminal in full-screen mode, and back when dropped.
struct Screen { enhanced: bool }

impl Screen {
    fn enter() -> std::io::Result<Self> {
        terminal::enable_raw_mode()?;
        // From here on, dropping it restores the terminal after a failure too.
        let mut screen = Self { enhanced: false };
        execute!(std::io::stdout(), terminal::EnterAlternateScreen, event::EnableBracketedPaste, event::EnableFocusChange)?;
        // Lets terminals that can tell Shift-Enter from Enter do so.
        if terminal::supports_keyboard_enhancement().unwrap_or(false) {
            screen.enhanced = execute!(std::io::stdout(),
                event::PushKeyboardEnhancementFlags(event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)).is_ok();
        }
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if self.enhanced { let _ = execute!(std::io::stdout(), event::PopKeyboardEnhancementFlags); }
        restore();
    }
}

fn restore() {
    let _ = execute!(std::io::stdout(), event::DisableFocusChange, event::DisableBracketedPaste,
        terminal::LeaveAlternateScreen, crossterm::cursor::Show);
    let _ = terminal::disable_raw_mode();
}

/// Reports a panic after leaving full-screen mode, where it can be read.
fn report_panics() {
    let report = std::panic::take_hook();
    let ui = std::thread::current().id();
    std::panic::set_hook(Box::new(move |panic| {
        if std::thread::current().id() == ui {
            restore();
            report(panic);
        } else { log::error!("{panic}"); }
    }));
}

/// Stops the ordinary way, saving drafts, when the terminal window is closed.
#[cfg(unix)]
async fn hang_up(input: tokio::sync::mpsc::UnboundedSender<Input>) {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut hangup), Ok(mut terminate)) = (signal(SignalKind::hangup()), signal(SignalKind::terminate())) else {
        log::warn!("Cannot watch for the terminal closing");
        return;
    };
    tokio::select! { _ = hangup.recv() => {}, _ = terminate.recv() => {} }
    let _ = input.send(Input::HangUp);
}

#[cfg(not(unix))]
async fn hang_up(_input: tokio::sync::mpsc::UnboundedSender<Input>) {}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err("--tui needs an interactive terminal".into());
    }
    let (sender, mut actions) = mpsc::unbounded::<Action<Message>>();
    let mut runtime = Runtime::new(<crate::Executor as iced::Executor>::new()?, sender);
    let (mut state, startup) = runtime.enter(Snack::new);
    state.terminal = true;
    if let Some(stream) = task::into_stream(startup) { runtime.run(stream); }

    report_panics();
    let _screen = Screen::enter()?;
    let (input, mut inputs) = tokio::sync::mpsc::unbounded_channel();
    runtime.enter(|| tokio::spawn(hang_up(input.clone())));
    // Reading blocks, so it has a thread, which ends with the process.
    std::thread::Builder::new().name("snack-keys".into()).spawn(move || loop {
        match event::read() {
            Ok(event) => if input.send(Input::Terminal(event)).is_err() { break; },
            Err(error) => {
                log::warn!("Cannot read from the terminal: {error}");
                let _ = input.send(Input::HangUp);
                break;
            }
        }
    })?;

    let mut view = View::new(&state, terminal::size()?);
    let mut hung_up = false;
    loop {
        runtime.track(iced::advanced::subscription::into_recipes(runtime.enter(|| state.subscription().map(Action::Output))));
        if let Err(error) = view.draw(&state) {
            if !hung_up { return Err(error.into()); }
        }

        // Handle everything that is waiting before drawing again, up to a
        // limit that keeps the screen moving during a long catch-up.
        let mut next = Some(runtime.block_on(async { tokio::select! {
            Some(input) = inputs.recv() => Next::Input(input),
            Some(action) = actions.next() => Next::Action(action),
        } }));
        for _ in 0..200 {
            let Some(event) = next.take() else { break; };
            let messages = match event {
                Next::Input(Input::Terminal(event)) => view.input(&mut state, event),
                Next::Input(Input::HangUp) => {
                    hung_up = true;
                    vec![Message::WindowCloseRequested(view.window)]
                }
                Next::Action(Action::Window(window::Action::Close(_)) | Action::Exit) => return Ok(()),
                Next::Action(action) => perform(&state, &mut view, action)?,
            };
            for message in messages {
                let task = runtime.enter(|| state.update(message));
                if let Some(stream) = task::into_stream(task) { runtime.run(stream); }
            }
            // Nobody is left to answer whether to close without saving.
            if hung_up && state.pending_close.is_some_and(|close| !close.draining) {
                let task = state.update(Message::CloseWithoutSaving);
                if let Some(stream) = task::into_stream(task) { runtime.run(stream); }
            }
            for message in view.follow(&state) {
                let task = runtime.enter(|| state.update(message));
                if let Some(stream) = task::into_stream(task) { runtime.run(stream); }
            }
            next = inputs.try_recv().ok().map(Next::Input)
                .or_else(|| actions.next().now_or_never().flatten().map(Next::Action));
        }
    }
}

enum Next { Input(Input), Action(Action<Message>) }

/// Carries out what `update` asked its window for.
fn perform(state: &Snack, view: &mut View, action: Action<Message>) -> std::io::Result<Vec<Message>> {
    match action {
        // A terminal program has no Dock icon and cannot raise its window.
        Action::Output(Message::SetDockIcon) => {}
        Action::Output(Message::ActivateWindow) => {
            view.notice = Some("Snack was started again. It is already running here.".into());
            std::io::stdout().write_all(b"\x07")?;
        }
        Action::Output(message) => return Ok(vec![message]),
        Action::Widget(operation) => operate(state, view, operation),
        Action::Clipboard(clipboard::Action::Write { contents, .. }) => {
            execute!(std::io::stdout(), CopyToClipboard::to_clipboard_from(contents))?;
            view.notice = Some("Copied.".into());
        }
        // Dropping a request's channel ends the task that made it.
        _ => {}
    }
    Ok(Vec::new())
}

/// Runs a scroll operation against the transcript, measured in lines, so that
/// jumps to the newest message or a search hit work as in the window. Focus
/// operations find nothing here: the terminal's focus follows from the state.
fn operate(state: &Snack, view: &mut View, operation: Box<dyn Operation>) {
    struct Transcript<'a>(&'a mut usize);
    impl Scrollable for Transcript<'_> {
        // Offsets count from the end, as in the bottom-anchored transcript.
        fn snap_to(&mut self, offset: RelativeOffset<Option<f32>>) { if offset.y == Some(0.0) { *self.0 = 0; } }
        fn scroll_to(&mut self, offset: AbsoluteOffset<Option<f32>>) {
            if let Some(y) = offset.y { *self.0 = y.round() as usize; }
        }
        fn scroll_by(&mut self, _: AbsoluteOffset, _: Rectangle, _: Rectangle) {}
    }
    let (total, height, hit) = view.measure(state);
    let area = |top: usize, height: usize| Rectangle::new(iced::Point::new(0.0, top as f32), Size::new(1.0, height as f32));
    let mut current = Some(operation);
    while let Some(mut operation) = current.take() {
        if let (Some(token), Some(hit)) = (state.find.as_ref().and_then(|find| find.pending_scroll), &hit) {
            operation.container(Some(&crate::ui::search_scroll::marker_id(token)), area(hit.start, hit.len()));
        }
        operation.scrollable(Some(&Id::new(crate::MESSAGE_SCROLL_ID)), area(0, height), area(0, total), Vector::ZERO,
            &mut Transcript(&mut view.scroll));
        if let Outcome::Chain(next) = operation.finish() { current = Some(next); }
    }
}
