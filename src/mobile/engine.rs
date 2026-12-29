//! Runs the engine on a thread of its own: feeds it actions, carries out what
//! it asks for, and tells the app what changed. The terminal interface drives
//! the same state the same way (see `tui`).
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{ Duration, Instant };

use iced_core::widget::operation::{ Operation, Outcome, Scrollable, scrollable::{ AbsoluteOffset, RelativeOffset } };
use iced_futures::{ Runtime, subscription::into_recipes, futures::{ FutureExt, StreamExt, channel::mpsc } };
use iced_runtime::{ Action as Effect, clipboard, task, window };

use crate::app::{ AppState, Selection, Snack };
use crate::executor::Executor;
use crate::message::Message;
use crate::widget::{ Id, text_editor };
use crate::xmpp::Link;
use crate::{ Point, Rectangle, Size, Vector };

use super::action::{ Action, Draft };
use super::host::{ self, Host, Kind };
use super::json::{ object, Value };
use super::{ delta, model };

pub enum Input { Act(Action), Stop }
pub type Inputs = tokio::sync::mpsc::UnboundedReceiver<Input>;

/// Changes are collected for this long, so a busy catch-up does not redraw
/// the app for every message.
const PUBLISH_EVERY: Duration = Duration::from_millis(16);
/// After this long in the background a connection is replaced, not checked.
const AWAY_LIMIT: i64 = 20_000;
const EMPTY_PAGES: usize = 10;

type Tasks = Runtime<Executor, mpsc::UnboundedSender<Effect<Message>>, Effect<Message>>;

struct Engine {
    host: Arc<Host>,
    tasks: Tasks,
    state: Snack,
    window: iced_core::window::Id,
    foreground: bool,
    covered: bool,
    paused: bool,
    stopping: bool,
    /// The engine asked for the newest message to be shown.
    to_bottom: bool,
    /// What the app said last about its position: the end, the start.
    near: (bool, bool),
    /// An archive page is on its way.
    paging: bool,
    /// Pages in a row that brought nothing new.
    empty_pages: usize,
    shown: Shown,
}

/// What the app was told last, to tell it only what changed.
#[derive(Default)]
struct Shown {
    events: HashMap<Kind, String>,
    /// Counts the conversations opened, so that late actions for an earlier
    /// one can be told apart.
    view: u64,
    conversation: Option<String>,
    rows: Vec<String>,
    revision: u64,
    stamp: Option<u64>,
    /// The draft in the app's text field and the number of its last change.
    draft: String,
    seq: i64,
    draft_due: bool,
    hit: Option<String>,
}

enum Next { Input(Input), Effect(Effect<Message>), Publish }

/// Runs until the engine has stopped, which saves drafts and closes the
/// connection first.
pub fn run(host: Arc<Host>, mut inputs: Inputs) -> Result<(), String> {
    let executor = <Executor as iced_futures::Executor>::new().map_err(|error| error.to_string())?;
    let (sender, mut effects) = mpsc::unbounded();
    let mut tasks: Tasks = Runtime::new(executor, sender);
    let (state, startup) = tasks.enter(Snack::new);
    if let Some(stream) = task::into_stream(startup) { tasks.run(stream); }
    let mut engine = Engine::new(host, tasks, state);

    let mut published = Instant::now();
    let mut due = Some(published);
    loop {
        engine.track();
        let mut next = Some(engine.tasks.block_on(async { tokio::select! {
            Some(input) = inputs.recv() => Next::Input(input),
            Some(effect) = effects.next() => Next::Effect(effect),
            _ = tokio::time::sleep_until(due.unwrap_or_else(Instant::now).into()), if due.is_some() => Next::Publish,
        } }));
        // Handle what is waiting before publishing, up to a limit that keeps
        // the app moving during a long catch-up.
        for round in 1.. {
            match next.take() {
                None | Some(Next::Publish) => break,
                Some(Next::Input(Input::Stop)) => { engine.stopping = true; engine.update(Message::WindowCloseRequested(engine.window)); }
                Some(Next::Input(Input::Act(action))) => engine.act(action),
                Some(Next::Effect(Effect::Window(window::Action::Close(_)) | Effect::Exit)) => return Ok(()),
                Some(Next::Effect(effect)) => engine.perform(effect),
            }
            // Nobody is left to ask about closing without saving.
            if engine.stopping && engine.state.pending_close.is_some_and(|close| !close.draining) {
                engine.update(Message::CloseWithoutSaving);
            }
            due.get_or_insert(published + PUBLISH_EVERY);
            if round == 200 { break; }
            next = match inputs.try_recv() {
                Ok(input) => Some(Next::Input(input)),
                Err(_) => effects.next().now_or_never().flatten().map(Next::Effect),
            };
        }
        if due.is_some_and(|due| due <= Instant::now()) {
            engine.publish();
            published = Instant::now();
            due = None;
        }
    }
}

impl Engine {
    fn new(host: Arc<Host>, tasks: Tasks, mut state: Snack) -> Self {
        // The app draws text itself, so no editors are kept for the messages.
        state.terminal = true;
        state.images = true;
        Self {
            host, tasks, state, window: iced_core::window::Id::unique(), foreground: true, covered: false, paused: false,
            stopping: false, to_bottom: false, near: (true, false), paging: false, empty_pages: 0, shown: Shown::default(),
        }
    }

    fn track(&mut self) {
        let recipes = into_recipes(self.tasks.enter(|| self.state.engine_subscription().map(Effect::Output)));
        self.tasks.track(recipes);
    }

    fn update(&mut self, message: Message) {
        let task = self.tasks.enter(|| self.state.update(message));
        if let Some(stream) = task::into_stream(task) { self.tasks.run(stream); }
    }

    /// Whether `view` is the conversation that is open now. Actions can be on
    /// their way while the engine opens another.
    fn is_current(&self, view: u64) -> bool {
        view == self.shown.view && self.shown.conversation.is_some() && self.state.active_conv_jid() == self.shown.conversation
    }

    fn take_draft(&mut self, draft: Draft) -> bool {
        if !self.is_current(draft.view) { return false; }
        if self.state.message_input.text() != draft.text {
            self.state.message_input = text_editor::Content::with_text(&draft.text);
            self.state.send_error = None;
        }
        let position = position(&draft.text, draft.cursor);
        self.state.message_input.move_to(text_editor::Cursor { position, selection: None });
        (self.shown.draft, self.shown.seq) = (draft.text, draft.seq);
        true
    }

    fn link(&self, link: Link) {
        if let Some(channel) = &self.state.xmpp_cmd_rx { channel.set_link(link); }
    }

    /// Messages count as read while the transcript is on screen.
    fn update_focus(&mut self) {
        let focused = self.foreground && !self.covered;
        if focused != self.state.window_focused {
            self.update(if focused { Message::WindowFocused } else { Message::WindowUnfocused });
        }
    }

    fn select(&mut self, jid: String) {
        if self.state.rooms.iter().any(|room| room.jid == jid) { self.update(Message::SelectRoom(jid)); }
        else { self.update(Message::SelectChat(jid)); }
    }

    fn act(&mut self, action: Action) {
        let connected = self.state.state == AppState::Connected;
        match action {
            Action::Login { jid, password, remember } => {
                self.update(Message::JidInputChanged(jid));
                self.update(Message::PasswordInputChanged(password));
                // Turning it off also removes the saved password.
                if remember != self.state.remember_me { self.update(Message::RememberMeToggled(remember)); }
                self.update(Message::Connect);
            }
            Action::CancelLogin => self.update(Message::CancelConnect),
            Action::SavedLogin => self.update(Message::RetrySavedLogin),
            Action::ForgetLogin => self.update(Message::ForgetAutoLogin),
            Action::RetryCleanup => self.update(Message::RetryCredentialRemoval),
            Action::RetryConfig => self.update(Message::RetryConfigLoad),
            Action::RecoverConfig => self.update(Message::RecoverConfiguration),
            Action::Disconnect => if connected { self.update(Message::Disconnect); },
            Action::Reconnect => self.link(Link::Check),
            Action::Save => self.update(Message::RetrySettingsSave),
            Action::Select { jid } => if connected { self.select(jid); },
            Action::Reopen { jid } => if connected { self.update(Message::ReopenChat(jid)); },
            Action::StartChat { jid } => if connected { self.update(Message::StartChat(jid)); },
            Action::MemberChat { view, name, jid } => if self.is_current(view) {
                self.update(Message::OpenMemberChat { context: self.state.composer_id, nick: name, jid });
            },
            Action::Close { jid } => if connected {
                if self.state.unopened_room_jids().contains(&jid.as_str()) { return self.update(Message::ForgetRoom(jid)); }
                if self.state.active_conv_jid().as_ref() != Some(&jid) { self.select(jid.clone()); }
                if self.state.active_conv_jid() == Some(jid) { self.update(Message::LeaveSelection); }
            },
            Action::Join { jid, save } => if connected && self.state.joining_room.is_none() {
                self.update(Message::JoinInputChanged(jid));
                self.update(Message::SaveRoomToggled(save));
                self.update(Message::JoinRoom);
            },
            Action::DismissJoin => self.update(Message::DismissJoinError),
            Action::RetryJoin { jid } => self.update(Message::RetryRoomJoin(jid)),
            Action::Compose(draft) => { self.take_draft(draft); }
            Action::Send(draft) => if self.take_draft(draft) {
                self.shown.draft_due = true;
                self.update(Message::SendMessage);
            },
            Action::Complete { draft, backward } => if self.take_draft(draft) && matches!(self.state.active, Some(Selection::Room(_))) {
                self.shown.draft_due = true;
                self.update(if backward { Message::ShiftTabPressed } else { Message::TabPressed });
            },
            Action::Quote { draft, id } => if self.take_draft(draft) {
                self.shown.draft_due = true;
                self.update(Message::QuoteMessage { id });
            },
            Action::Clean => {
                self.shown.draft_due = true;
                self.update(Message::CleanMessageInput);
            }
            Action::CopyRejected { token } => if let Ok(token) = crate::uuid::Uuid::parse_str(&token) { self.update(Message::CopyRejectedSend(token)); },
            Action::DiscardRejected { token } => if let Ok(token) = crate::uuid::Uuid::parse_str(&token) { self.update(Message::DiscardRejectedSend(token)); },
            // Until the app has gone to a search hit, its position is old.
            Action::Scrolled { view, bottom, top } => if self.is_current(view) && model::wanted_hit(&self.state).is_none() {
                (self.near, self.empty_pages) = ((bottom, top), 0);
                self.update(Message::TerminalScrolled { at_bottom: bottom, near_top: top });
            },
            Action::Found { token, bottom } => if let Ok(token) = crate::uuid::Uuid::parse_str(&token) {
                self.update(Message::SearchViewport { token, at_bottom: bottom });
            },
            Action::FindOpen => if self.state.find.is_none() { self.update(Message::ToggleFind); },
            Action::FindClose => if self.state.find.is_some() { self.update(Message::CloseFind); },
            Action::Find { query } => if self.state.find.is_some() { self.update(Message::FindInputChanged(query)); },
            Action::FindAll { all } => if self.state.find.is_some() { self.update(Message::FindScopeToggled(all)); },
            Action::FindNext => self.update(Message::FindNext),
            Action::FindPrevious => self.update(Message::FindPrev),
            Action::ImageMissing { url } => if self.state.previews.remove(&url).is_some() {
                // Any update looks for links without a preview again.
                self.state.preview_scan = None;
                self.update(Message::Ignore);
            },
            Action::Covered { covered } => { self.covered = covered; self.update_focus(); }
            Action::Foreground { away_ms } => {
                self.foreground = true;
                self.update_focus();
                self.link(if self.paused || away_ms > AWAY_LIMIT { Link::Replace } else { Link::Check });
                self.paused = false;
            }
            Action::Background => {
                self.foreground = false;
                self.update_focus();
                // The system may end the app without another word.
                if connected { self.update(Message::RetrySettingsSave); }
            }
            Action::Pause => { self.paused = true; self.link(Link::Pause); }
            Action::Network => if !self.paused { self.link(Link::Check); },
            Action::TimeZone => { super::time::zone_changed(); self.shown.stamp = None; }
            Action::LowMemory => {
                let shown: std::collections::HashSet<String> = self.state.active_backlog().into_iter().flat_map(|backlog| backlog.messages())
                    .filter_map(|message| match message { crate::room::message::Message::Chat { body, .. } => Some(body), _ => None })
                    .flat_map(|body| crate::text::links::parse_urls(body)).filter(|(_, url)| *url).map(|(url, _)| url.to_owned()).collect();
                self.state.previews.retain(|url, _| shown.contains(url));
                if let Some(history) = &self.state.history { history.release_memory(); }
            }
            Action::Resync => {
                let shown = std::mem::take(&mut self.shown);
                // Numbers go on, so that nothing old can pass for new.
                self.shown = Shown { view: shown.view, revision: shown.revision, seq: shown.seq, ..Shown::default() };
            }
        }
    }

    fn perform(&mut self, effect: Effect<Message>) {
        match effect {
            Effect::Output(message) => self.update(message),
            Effect::Clipboard(clipboard::Action::Write { contents, .. }) => host::copy(&contents),
            Effect::Widget(operation) => self.to_bottom |= scrolls_to_bottom(operation),
            // Dropping a request's channel ends the task that made it.
            _ => {}
        }
    }

    fn publish(&mut self) {
        let session = model::session(&self.state);
        self.show(Kind::Session, session);
        // Nothing else is drawn in the background; coming back publishes again.
        if !self.foreground && !self.stopping { return; }
        let sidebar = model::sidebar(&self.state);
        self.show(Kind::Sidebar, sidebar);

        let conversation = self.state.active_conv_jid();
        if conversation != self.shown.conversation || self.shown.view == 0 {
            self.shown.view += 1;
            self.shown.conversation = conversation;
            self.shown.rows.clear();
            self.shown.stamp = None;
            self.shown.draft_due = true;
            self.shown.hit = None;
            (self.near, self.paging, self.empty_pages) = ((true, false), false, 0);
        }
        self.keep_paging();
        let view = self.shown.view;
        self.show(Kind::Conversation, model::conversation(&self.state, view));
        self.show(Kind::Members, model::members(&self.state, view));
        self.show_draft();
        self.show_transcript();
        self.show(Kind::Find, model::find(&self.state));

        if std::mem::take(&mut self.to_bottom) {
            self.host.emit(Kind::Scroll, &object! { "view": view, "to": "bottom" }.encode());
        }
        match model::wanted_hit(&self.state) {
            Some((row, token)) if self.shown.hit.as_ref() != Some(&token) => {
                self.host.emit(Kind::Scroll, &object! { "view": view, "to": "row", "row": row, "token": &token }.encode());
                self.shown.hit = Some(token);
            }
            _ => {}
        }
    }

    /// Asks for the next archive page if the last one held only messages that
    /// are here already. The app sees no change then, so it would not ask.
    fn keep_paging(&mut self) {
        let paging = self.state.active_backlog().is_some_and(|backlog| backlog.mam_in_flight());
        let ended = std::mem::replace(&mut self.paging, paging) && !paging;
        if !ended || !self.near.1 || self.shown.stamp != Some(model::transcript_stamp(&self.state)) { return; }
        // Failing requests look the same, and must not go on for ever.
        if self.empty_pages >= EMPTY_PAGES || model::wanted_hit(&self.state).is_some() { return; }
        self.empty_pages += 1;
        self.update(Message::TerminalScrolled { at_bottom: self.near.0, near_top: true });
        self.paging = self.state.active_backlog().is_some_and(|backlog| backlog.mam_in_flight());
    }

    fn show(&mut self, kind: Kind, value: Value) {
        let text = value.encode();
        if self.shown.events.get(&kind) == Some(&text) { return; }
        self.host.emit(kind, &text);
        self.shown.events.insert(kind, text);
    }

    fn show_draft(&mut self) {
        let text = self.state.message_input.text();
        if !std::mem::take(&mut self.shown.draft_due) && text == self.shown.draft { return; }
        let cursor = units_before(&text, self.state.message_input.cursor().position);
        self.host.emit(Kind::Composer, &object! {
            "view": self.shown.view, "seq": self.shown.seq, "text": &text, "cursor": cursor,
        }.encode());
        self.shown.draft = text;
    }

    fn show_transcript(&mut self) {
        let stamp = model::transcript_stamp(&self.state);
        if self.shown.stamp == Some(stamp) { return; }
        let first = self.shown.stamp.replace(stamp).is_none();
        let rows = model::transcript(&self.state);
        if rows == self.shown.rows && !first { return; }
        let base = if self.shown.rows.is_empty() { 0 } else { self.shown.revision };
        self.shown.revision += 1;
        self.host.emit(Kind::Transcript, &object! {
            "view": self.shown.view, "base": base, "revision": self.shown.revision, "count": rows.len(),
            "segments": Value::Raw(delta::segments(&self.shown.rows, &rows)),
        }.encode());
        self.shown.rows = rows;
    }
}

/// Whether an operation on the widgets shows the newest message. Offsets count
/// from the end, as in the window's bottom-anchored transcript.
fn scrolls_to_bottom(operation: Box<dyn Operation>) -> bool {
    struct Transcript(bool);
    impl Scrollable for Transcript {
        fn snap_to(&mut self, offset: RelativeOffset<Option<f32>>) { self.0 |= offset.y == Some(0.0); }
        fn scroll_to(&mut self, _: AbsoluteOffset<Option<f32>>) {}
        fn scroll_by(&mut self, _: AbsoluteOffset, _: Rectangle, _: Rectangle) {}
    }
    let mut transcript = Transcript(false);
    let area = Rectangle::new(Point::ORIGIN, Size::new(1.0, 1.0));
    let mut current = Some(operation);
    while let Some(mut operation) = current.take() {
        operation.scrollable(Some(&Id::new(crate::MESSAGE_SCROLL_ID)), area, area, Vector::ZERO, &mut transcript);
        if let Outcome::Chain(next) = operation.finish() { current = Some(next); }
    }
    transcript.0
}

/// The editor position after `cursor` UTF-16 units.
fn position(text: &str, cursor: usize) -> text_editor::Position {
    let (mut position, mut at) = (text_editor::Position { line: 0, column: 0 }, 0);
    for character in text.chars() {
        if at >= cursor { break; }
        at += character.len_utf16();
        if character == '\n' { position.line += 1; position.column = 0; } else { position.column += character.len_utf8(); }
    }
    position
}

fn units_before(text: &str, position: text_editor::Position) -> usize {
    let mut units = 0;
    for (index, line) in text.split('\n').enumerate() {
        if index == position.line { return units + line.get(..position.column).unwrap_or(line).encode_utf16().count(); }
        units += line.encode_utf16().count() + 1;
    }
    units.saturating_sub(1)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
