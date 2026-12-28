//! Keys, and the Ctrl-K list of actions, for the terminal interface.
use iced::widget::text_editor::{Action, Edit, Motion, Position};

use super::term::{Event, KeyCode, KeyEvent, KeyModifiers};
use super::text::{offset_at, width};
use super::view::{View, backlog, caret_row, composer_rows};
use crate::app::{AppState, RoomConnection, Selection};
use crate::message::{ComposerAction, FindAction, JoinFormAction, LoginAction, SaveNoticeAction, SidebarAction, TranscriptAction};
use crate::room::message::Message as Entry;
use crate::ui::composer_keys::EditCommand;
use crate::{Message, Snack};

/// Where typing goes. It follows from the state, so nothing can hold focus
/// after it has gone from the screen.
#[derive(Debug, PartialEq, Eq)]
pub enum Focus { Recovery, Login(usize), Waiting, Join, Find, Browse, Composer, Nothing }

pub fn focus(state: &Snack, view: &View) -> Focus {
    match state.state {
        _ if state.session_is_draining() => Focus::Nothing,
        AppState::Login if state.saved_config.load_error.is_some() => Focus::Recovery,
        AppState::Login => Focus::Login(view.login_field),
        AppState::Connecting => Focus::Waiting,
        AppState::Connected if state.join_panel_visible() => Focus::Join,
        AppState::Connected if state.active.is_none() => if state.unopened_room_jids().is_empty() { Focus::Join } else { Focus::Nothing },
        AppState::Connected if state.find.is_some() => Focus::Find,
        AppState::Connected if view.mark.is_some() => Focus::Browse,
        AppState::Connected => Focus::Composer,
    }
}

/// Something that can be clicked. It names what was on screen, not where it is
/// in a list, which may have changed since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Room(String),
    Chat(String),
    /// A room that is not open; a failed join can be tried again.
    Unopened(String),
    /// Someone in the room, by name.
    Person(String),
    /// The Ctrl-K list, filtered.
    Actions(&'static str),
    Item(usize, String),
    Sidebar,
    Members,
    /// Closes the direct conversation that had this composer.
    Close(crate::uuid::Uuid),
    JoinRoom,
    Link(String),
    Picture { id: i64, index: usize },
    Entry(i64),
    /// A row of a message's text: a part of its body.
    Text(i64, std::ops::Range<usize>),
    /// A row of the composer: a line of the draft and a part of it.
    Composer(usize, std::ops::Range<usize>),
    LoginField(usize),
    Connect,
    SaveRoom,
    FindScope,
}

/// The first send the server refused for this account.
pub fn rejected(state: &Snack) -> Option<&crate::app::RejectedSend> {
    let account = state.connected_jid.as_deref().map(|jid| jid.split('/').next().unwrap_or(jid));
    state.rejected_sends.iter().find(|send| send.account.as_deref() == account)
}

#[derive(Clone)]
pub enum Choice { Send(Message), Browse, Quit }

#[derive(Clone)]
pub struct Item { pub label: String, choice: Choice }

/// A list to choose from by typing part of a name.
pub struct Palette { pub title: &'static str, pub query: String, pub index: usize, items: Vec<Item> }

impl Palette {
    pub fn matches(&self) -> Vec<&Item> {
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        self.items.iter().filter(|item| {
            let label = item.label.to_lowercase();
            words.iter().all(|word| label.contains(word))
        }).collect()
    }

    /// Everything that can be done now: fixes for problems first, then
    /// conversations, then the rest.
    pub fn actions(state: &Snack) -> Self {
        let mut items = Vec::new();
        let mut add = |label: String, message: Message| items.push(Item { label, choice: Choice::Send(message) });
        let prompt = state.pending_close.map(|close| close.token);
        let save = |action| Message::SaveNotice { prompt, action };
        if prompt.is_some() {
            add("Retry save and close".into(), save(SaveNoticeAction::Retry));
            add("Keep open".into(), save(SaveNoticeAction::KeepOpen));
            add("Close without saving".into(), save(SaveNoticeAction::Discard));
            return Self { title: "Closing is paused until pending changes are saved", query: String::new(), index: 0, items };
        }
        if state.settings_save_error.is_some() { add("Retry saving".into(), save(SaveNoticeAction::Retry)); }
        let cleanup = !state.saved_config.pending_credential_removals.is_empty();
        if cleanup { add("Retry password cleanup".into(), Message::RetryCredentialRemoval); }

        if state.state == AppState::Login {
            if state.saved_config.load_error.is_some() {
                add("Retry loading settings".into(), login(state, LoginAction::RetryConfigLoad));
                add("Back up settings and start fresh".into(), login(state, LoginAction::RecoverConfiguration));
            } else if state.saved_config.jid.as_ref().is_some_and(|jid| !state.saved_config.pending_credential_removals.contains(jid)) {
                add("Use saved login".into(), login(state, LoginAction::RetrySavedLogin));
            }
        }
        if state.state == AppState::Connected {
            let sidebar = |action| Message::ScopedSidebar { channel: state.xmpp_cmd_rx.clone(), profile: state.connected_jid.clone(), action };
            let text = state.message_input.text();
            if state.send_error.is_some() && ::xmpp::validate_message_text(&text).is_err() {
                add("Remove control characters from the message".into(), composer(state, ComposerAction::Clean(text.into())));
            }
            if let Some(send) = rejected(state) {
                add(format!("Copy the message not sent to {}", send.conversation), Message::CopyRejectedSend(send.token));
                add(format!("Discard the message not sent to {}", send.conversation), Message::DiscardRejectedSend(send.token));
            }
            if state.reconnecting { add("Reconnect now".into(), sidebar(SidebarAction::ForceReconnect)); }
            else {
                for (jid, connection) in &state.room_connections {
                    if matches!(connection, RoomConnection::Failed(_)) {
                        add(format!("Retry joining {jid}"), Message::ScopedRoomRetry(state.room_retry_context(jid)));
                    }
                }
            }
            let context = state.composer_id;
            if let (Some(Selection::Chat(index)), false) = (state.active, state.join_panel_visible()) {
                add(format!("Close {}", state.chats[index].title), Message::CloseConversation { context });
            }
            // Unread conversations first: that is where one usually goes.
            let rooms = state.rooms.iter().enumerate().map(|(index, room)| (Selection::Room(index), room.unread,
                format!("Go to #{}", room.title), SidebarAction::SelectRoom(room.jid.clone())));
            let chats = state.chats.iter().enumerate().map(|(index, chat)| (Selection::Chat(index), chat.unread,
                format!("Go to {}", chat.title), SidebarAction::SelectChat(chat.jid.clone())));
            let mut conversations: Vec<_> = rooms.chain(chats).filter(|(selection, ..)| state.active != Some(*selection)).collect();
            conversations.sort_by_key(|(_, unread, ..)| !unread);
            for (_, unread, label, action) in conversations {
                add(if unread { format!("{label} (unread)") } else { label }, sidebar(action));
            }
            add("Join a room (Ctrl-N)".into(), sidebar(SidebarAction::ShowJoinPanel));
            if state.active.is_some() && !state.join_panel_visible() {
                add("Find in messages (Ctrl-F)".into(), Message::ToggleFind);
                items.push(Item { label: "Browse messages: select, copy, quote, open links, view images (Ctrl-P)".into(), choice: Choice::Browse });
            }
            let mut add = |label: String, message: Message| items.push(Item { label, choice: Choice::Send(message) });
            if !state.join_panel_visible() {
                if let Some(Selection::Room(index)) = state.active {
                    let room = &state.rooms[index];
                    for user in &room.users {
                        if let Some(jid) = &user.jid {
                            add(format!("Message {}", user.name), Message::OpenMemberChat { context, nick: user.name.clone(), jid: jid.clone() });
                        }
                    }
                    add(format!("Leave #{}", room.title), Message::CloseConversation { context });
                }
            }
            for chat in &state.earlier_chats {
                add(format!("Reopen {} ({})", chat.title, chat.conversation), sidebar(SidebarAction::ReopenChat(chat.conversation.clone())));
            }
            add("Show or hide the conversation list".into(), Message::ToggleSidebar);
            add("Show or hide the member list".into(), Message::ToggleMembers);
            add("Disconnect".into(), sidebar(SidebarAction::Disconnect));
            if state.saved_config.jid.is_some() { add("Remove auto-login".into(), sidebar(SidebarAction::ForgetAutoLogin)); }
        }
        items.push(Item { label: "Quit (Ctrl-Q)".into(), choice: Choice::Quit });
        Self { title: "Actions", query: String::new(), index: 0, items }
    }

    fn links(links: Vec<String>) -> Self {
        let items = links.into_iter().map(|url| Item { label: url.clone(), choice: Choice::Send(Message::OpenUrl(url)) }).collect();
        Self { title: "Open a link", query: String::new(), index: 0, items }
    }
}

fn login(state: &Snack, action: LoginAction) -> Message {
    Message::ScopedLogin { context: state.login_form_id, phase: state.state.clone(), action }
}

fn composer(state: &Snack, action: ComposerAction) -> Message { Message::ScopedComposer { context: state.composer_id, action } }

fn insert(state: &Snack, text: String) -> Message {
    composer(state, ComposerAction::Input(Action::Edit(Edit::Paste(std::sync::Arc::new(text)))))
}

/// The caret as a valid position in `text`; past the end means at the end.
pub fn boundary(text: &str, caret: usize) -> usize {
    let mut caret = caret.min(text.len());
    while !text.is_char_boundary(caret) { caret -= 1; }
    caret
}

/// Edits a one-line field. Returns its new text when that changed.
fn edit(text: &str, caret: &mut usize, key: &KeyEvent) -> Option<String> {
    *caret = boundary(text, *caret);
    let previous = text[..*caret].char_indices().next_back().map_or(0, |(index, _)| index);
    let next = text[*caret..].chars().next().map_or(*caret, |c| *caret + c.len_utf8());
    let word = text[..*caret].trim_end().rfind(char::is_whitespace).map_or(0, |index| index + 1);
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    let remove = match key.code {
        KeyCode::Left => { *caret = previous; return None; }
        KeyCode::Right => { *caret = next; return None; }
        KeyCode::Home => { *caret = 0; return None; }
        KeyCode::End => { *caret = text.len(); return None; }
        KeyCode::Char('a') if control => { *caret = 0; return None; }
        KeyCode::Char('e') if control => { *caret = text.len(); return None; }
        KeyCode::Char('u') if control => 0..*caret,
        KeyCode::Char('w') if control => boundary(text, word)..*caret,
        KeyCode::Backspace => previous..*caret,
        KeyCode::Delete => *caret..next,
        KeyCode::Char(c) if types(key) => {
            let mut text = text.to_string();
            text.insert(*caret, c);
            *caret += c.len_utf8();
            return Some(text);
        }
        _ => return None,
    };
    if remove.is_empty() { return None; }
    *caret = remove.start;
    Some(format!("{}{}", &text[..remove.start], &text[remove.end..]))
}

/// Whether a character key types itself. AltGr arrives as Ctrl-Alt on Windows.
fn types(key: &KeyEvent) -> bool {
    let held = key.modifiers & (KeyModifiers::CONTROL | KeyModifiers::ALT);
    held.is_empty() || (cfg!(windows) && held == KeyModifiers::CONTROL | KeyModifiers::ALT)
}

/// Where the mouse button went down, and what was there.
pub struct Pressed { column: usize, row: usize, target: Option<(std::ops::Range<usize>, Target)>, at: Option<(i64, usize)> }

/// What the mouse selected.
pub enum Picked { Text(i64, std::ops::Range<usize>), Messages(Vec<i64>) }

fn body_of(state: &Snack, id: i64) -> Option<&str> {
    backlog(state)?.messages().iter().find_map(|entry| match entry {
        Entry::Chat { id: entry, body, .. } if *entry == id => Some(body.as_str()),
        _ => None,
    })
}

/// One's own message brought back with Up, and the draft it replaced.
pub struct Recalled { id: i64, text: String, draft: String }

impl View {
    pub fn input(&mut self, state: &mut Snack, event: Event) -> Vec<Message> {
        match event {
            Event::Resize(columns, rows) => { self.resize(columns, rows); Vec::new() }
            Event::FocusGained => {
                if let Some(graphics) = &self.images.graphics { graphics.shown_again(); }
                vec![Message::WindowFocused]
            }
            Event::FocusLost => vec![Message::WindowUnfocused],
            Event::Paste(text) => self.paste(state, &text),
            Event::Wheel { up } => self.wheel(state, up),
            Event::Press { column, row } => {
                self.notice = None;
                self.selected = None;
                self.pressed = Some(Pressed { column, row, target: self.target_at(column, row), at: self.text_at(state, column, row) });
                Vec::new()
            }
            Event::Drag { column, row } => {
                self.drag(state, column, row);
                Vec::new()
            }
            Event::Release { column, row } => {
                // The last movement may not have been reported.
                self.drag(state, column, row);
                let Some(pressed) = self.pressed.take() else { return Vec::new(); };
                if self.selected.is_some() { return self.copy_selected(state); }
                if (pressed.column, pressed.row) == (column, row) { self.click(state, column, pressed) } else { Vec::new() }
            }
            Event::Key(key) => {
                self.notice = None;
                // Copied already, but the habit must not quit Snack.
                let copy = key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) && self.selected.is_some();
                let messages = if copy { self.copy_selected(state) } else { self.key(state, key) };
                self.selected = None;
                messages
            }
            // The main loop's business.
            Event::KeyProtocol | Event::Redraw | Event::HangUp => Vec::new(),
        }
    }

    fn wheel(&mut self, state: &Snack, up: bool) -> Vec<Message> {
        const LINES: isize = 3;
        if state.session_is_draining() || self.viewing.is_some() { return Vec::new(); }
        if let Some(palette) = &mut self.palette {
            let last = palette.matches().len().saturating_sub(1);
            palette.index = if up { palette.index.saturating_sub(1) } else { (palette.index + 1).min(last) };
            return Vec::new();
        }
        if !matches!(focus(state, self), Focus::Composer | Focus::Browse | Focus::Find) { return Vec::new(); }
        self.scroll_by(state, if up { LINES } else { -LINES })
    }

    fn paste(&mut self, state: &Snack, text: &str) -> Vec<Message> {
        // Terminals send pasted line breaks as carriage returns.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.palette.is_none() && focus(state, self) == Focus::Composer { return vec![insert(state, text)]; }
        let line: String = text.trim().chars().filter(|c| !c.is_control()).collect();
        let (field, _) = self.field(state);
        let Some(mut field) = field else { return Vec::new(); };
        self.caret = boundary(&field, self.caret);
        field.insert_str(self.caret, &line);
        self.caret += line.len();
        self.set_field(state, field)
    }

    /// The text of the focused one-line field and what it is.
    fn field(&self, state: &Snack) -> (Option<String>, Focus) {
        let focus = focus(state, self);
        let text = if let Some(palette) = &self.palette { Some(palette.query.clone()) } else { match focus {
            Focus::Login(0) => Some(state.jid_input.clone()),
            Focus::Login(1) => Some(state.password_input.clone()),
            Focus::Join if state.joining_room.is_none() => Some(state.join_input.clone()),
            Focus::Find => state.find.as_ref().map(|find| find.query.clone()),
            _ => None,
        } };
        (text, focus)
    }

    fn set_field(&mut self, state: &Snack, text: String) -> Vec<Message> {
        if let Some(palette) = &mut self.palette {
            palette.query = text;
            palette.index = 0;
            return Vec::new();
        }
        match focus(state, self) {
            Focus::Login(0) => vec![login(state, LoginAction::Jid(text))],
            Focus::Login(1) => vec![login(state, LoginAction::Password(text))],
            Focus::Join => vec![Message::ScopedJoinForm { context: state.composer_id, action: JoinFormAction::Input(text) }],
            Focus::Find => find(state, FindAction::Input(text)),
            _ => Vec::new(),
        }
    }

    fn key(&mut self, state: &mut Snack, key: KeyEvent) -> Vec<Message> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('c') if control && !state.selected_msgs.is_empty() => return self.copy(state),
            KeyCode::Char('q' | 'c') if control && !alt => return vec![Message::WindowCloseRequested(self.window)],
            KeyCode::Char('l') if control && !alt => { self.refresh(); return Vec::new(); }
            _ => {}
        }
        if let (Some(index), Some(id)) = (self.viewing, self.mark) {
            let count = self.images.count(state, id).max(1);
            self.viewing = match key.code {
                KeyCode::Right | KeyCode::Down | KeyCode::Tab => Some((index + 1) % count),
                KeyCode::Left | KeyCode::Up | KeyCode::BackTab => Some((index + count - 1) % count),
                _ => None,
            };
            return Vec::new();
        }
        if state.session_is_draining() { return Vec::new(); }
        if self.palette.is_some() { return self.palette_key(state, key); }
        match key.code {
            KeyCode::Char('k') if control && !alt => {
                self.palette = Some(Palette::actions(state));
                self.caret = 0;
                return Vec::new();
            }
            KeyCode::Char('n') if control && !alt && state.state == AppState::Connected => {
                self.caret = 0;
                return vec![Message::ShowJoinPanel];
            }
            KeyCode::Up | KeyCode::Down if alt => return vec![Message::Navigate { context: state.navigation_context(), forward: key.code == KeyCode::Down }],
            _ => {}
        }
        let focus = focus(state, self);
        if matches!(focus, Focus::Composer | Focus::Browse | Focus::Find) {
            match key.code {
                KeyCode::Char('f') if control && !alt => {
                    self.mark = None;
                    self.caret = usize::MAX;
                    return vec![Message::ToggleFind];
                }
                KeyCode::PageUp | KeyCode::PageDown => {
                    let page = self.measure(state).1.saturating_sub(2).max(1) as isize;
                    return self.scroll_by(state, if key.code == KeyCode::PageUp { page } else { -page });
                }
                _ => {}
            }
        }
        match focus {
            Focus::Login(field) => match key.code {
                KeyCode::Tab | KeyCode::Down => { self.login_field = (field + 1) % 3; self.caret = usize::MAX; Vec::new() }
                KeyCode::BackTab | KeyCode::Up => { self.login_field = (field + 2) % 3; self.caret = usize::MAX; Vec::new() }
                KeyCode::Enter if field == 0 => { self.login_field = 1; self.caret = usize::MAX; Vec::new() }
                KeyCode::Enter => vec![login(state, LoginAction::Connect)],
                KeyCode::Char(' ') if field == 2 => vec![login(state, LoginAction::Remember(!state.remember_me))],
                _ => self.edit_field(state, &key),
            },
            Focus::Waiting if key.code == KeyCode::Esc => vec![login(state, LoginAction::Cancel)],
            Focus::Join => {
                let form = |action| vec![Message::ScopedJoinForm { context: state.composer_id, action }];
                match key.code {
                    KeyCode::Enter => form(JoinFormAction::Submit),
                    KeyCode::Tab => form(JoinFormAction::Save(!state.save_room)),
                    KeyCode::Esc if state.active.is_some() || !state.unopened_room_jids().is_empty() => form(JoinFormAction::Cancel),
                    _ => self.edit_field(state, &key),
                }
            }
            Focus::Find => match key.code {
                KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => find(state, FindAction::Prev),
                KeyCode::Enter => find(state, FindAction::Submit),
                KeyCode::Up => find(state, FindAction::Prev),
                KeyCode::Down => find(state, FindAction::Next),
                KeyCode::Tab => find(state, FindAction::Scope(!state.find.as_ref().is_some_and(|find| find.all_scope))),
                KeyCode::Esc => find(state, FindAction::Close),
                _ => self.edit_field(state, &key),
            },
            Focus::Browse => self.browse_key(state, key),
            Focus::Composer => self.composer_key(state, key),
            Focus::Recovery | Focus::Waiting | Focus::Nothing => Vec::new(),
        }
    }

    fn edit_field(&mut self, state: &Snack, key: &KeyEvent) -> Vec<Message> {
        let (Some(text), _) = self.field(state) else { return Vec::new(); };
        match edit(&text, &mut self.caret, key) {
            Some(text) => self.set_field(state, text),
            None => Vec::new(),
        }
    }

    fn palette_key(&mut self, state: &Snack, key: KeyEvent) -> Vec<Message> {
        let Some(palette) = &mut self.palette else { return Vec::new(); };
        let count = palette.matches().len();
        match key.code {
            KeyCode::Esc => { self.palette = None; self.caret = usize::MAX; }
            KeyCode::Up => palette.index = palette.index.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            KeyCode::Down | KeyCode::Tab => palette.index = if palette.index + 1 < count { palette.index + 1 } else { 0 },
            KeyCode::PageUp => palette.index = palette.index.saturating_sub(10),
            KeyCode::PageDown => palette.index = (palette.index + 10).min(count.saturating_sub(1)),
            KeyCode::Enter => {
                return self.choose(state);
            }
            _ => return self.edit_field(state, &key),
        }
        Vec::new()
    }

    /// Does what is highlighted in the list.
    fn choose(&mut self, state: &Snack) -> Vec<Message> {
        let choice = self.palette.as_ref().and_then(|palette| palette.matches().get(palette.index).map(|item| item.choice.clone()));
        let Some(choice) = choice else { return Vec::new(); };
        self.palette = None;
        self.caret = usize::MAX;
        match choice {
            Choice::Send(message) => vec![message],
            Choice::Browse => self.browse(state, false),
            Choice::Quit => vec![Message::WindowCloseRequested(self.window)],
        }
    }

    fn target_at(&self, column: usize, row: usize) -> Option<(std::ops::Range<usize>, Target)> {
        self.targets.get(row)?.iter().find(|(range, _)| range.contains(&column)).cloned()
    }

    /// The message and the place in its body under a cell of its rows.
    fn text_at(&self, state: &Snack, column: usize, row: usize) -> Option<(i64, usize)> {
        let targets = self.targets.get(row)?;
        // Not in the side lists, whose rows are the same.
        targets.iter().find(|(range, target)| matches!(target, Target::Entry(_)) && range.contains(&column))?;
        self.place_in_row(state, column, row)
    }

    fn place_in_row(&self, state: &Snack, column: usize, row: usize) -> Option<(i64, usize)> {
        self.targets.get(row)?.iter().find_map(|(range, target)| match target {
            Target::Text(id, part) => Some((*id, part.start + offset_at(body_of(state, *id)?.get(part.clone())?, column.saturating_sub(range.start)))),
            _ => None,
        })
    }

    /// Selects text from where the button went down to this cell.
    fn drag(&mut self, state: &Snack, column: usize, row: usize) {
        let Some(pressed) = &self.pressed else { return; };
        let Some(anchor) = pressed.at else { return; };
        if self.selected.is_none() && (pressed.column, pressed.row) == (column, row) { return; }
        // Beside the messages, the nearest text toward the start counts.
        let head = if row >= pressed.row { (pressed.row..=row).rev().find_map(|at| self.place_in_row(state, if at == row { column } else { usize::MAX }, at)) }
            else { (row..=pressed.row).find_map(|at| self.place_in_row(state, if at == row { column } else { 0 }, at)) };
        if let Some(head) = head { self.selected = Some((anchor, head)); }
    }

    /// What the mouse selected: text in one message, or whole messages.
    pub fn picked(&self, state: &Snack) -> Option<Picked> {
        let (anchor, head) = self.selected?;
        if anchor.0 == head.0 {
            let body = body_of(state, anchor.0)?;
            let (start, end) = (anchor.1.min(head.1), anchor.1.max(head.1));
            // The character under the pointer is included, a line break is not.
            let next = body.get(end..)?.chars().next().filter(|c| *c != '\n').map_or(0, char::len_utf8);
            body.get(start..end + next)?;
            return Some(Picked::Text(anchor.0, start..end + next));
        }
        let ids: Vec<i64> = backlog(state)?.messages().iter().filter_map(|entry| match entry { Entry::Chat { id, .. } => Some(*id), _ => None }).collect();
        let place = |id: i64| ids.iter().position(|other| *other == id);
        let (from, to) = (place(anchor.0)?, place(head.0)?);
        Some(Picked::Messages(ids[from.min(to)..=from.max(to)].to_vec()))
    }

    fn copy_selected(&mut self, state: &Snack) -> Vec<Message> {
        match self.picked(state) {
            Some(Picked::Text(id, range)) => {
                if let Some(text) = body_of(state, id).and_then(|body| body.get(range)).filter(|text| !text.is_empty()) {
                    self.clipboard = Some(text.to_string());
                    self.notice = Some("Copied.".into());
                }
                Vec::new()
            }
            Some(Picked::Messages(picked)) => {
                // Exactly these, whatever was selected before.
                let all = backlog(state).into_iter().flat_map(|log| log.messages()).filter_map(|entry| match entry { Entry::Chat { id, .. } => Some(*id), _ => None });
                all.filter(|id| picked.contains(id) != state.selected_msgs.contains(id)).map(|id| Message::SelectMessage { id })
                    .chain([Message::CopySelection]).collect()
            }
            None => Vec::new(),
        }
    }

    fn click(&mut self, state: &mut Snack, column: usize, pressed: Pressed) -> Vec<Message> {
        if state.session_is_draining() { return Vec::new(); }
        // An image that fills the screen: any click puts it away.
        if self.viewing.take().is_some() { self.mark = None; return Vec::new(); }
        let Some((range, target)) = pressed.target else { return Vec::new(); };
        // A second click soon after copies the message.
        let before = self.clicked.take();
        if let Target::Text(id, _) = &target {
            if before.is_some_and(|(other, at)| other == *id && at.elapsed() < std::time::Duration::from_millis(400)) {
                self.selected = Some(((*id, 0), (*id, body_of(state, *id).map_or(0, str::len))));
                return self.copy_selected(state);
            }
            self.clicked = Some((*id, std::time::Instant::now()));
        }
        if let Some(palette) = &mut self.palette {
            if let Target::Item(index, label) = &target {
                if palette.matches().get(*index).is_none_or(|item| item.label != *label) { return Vec::new(); }
                palette.index = *index;
                return self.choose(state);
            }
            // Whether to close without saving must be answered.
            if state.pending_close.is_some() { return Vec::new(); }
            self.palette = None;
            self.caret = usize::MAX;
            if matches!(target, Target::Actions(_)) { return Vec::new(); }
        }
        let sidebar = |action| vec![Message::ScopedSidebar { channel: state.xmpp_cmd_rx.clone(), profile: state.connected_jid.clone(), action }];
        match target {
            Target::Room(jid) => sidebar(SidebarAction::SelectRoom(jid)),
            Target::Chat(jid) => sidebar(SidebarAction::SelectChat(jid)),
            Target::JoinRoom => { self.caret = 0; sidebar(SidebarAction::ShowJoinPanel) }
            Target::Unopened(jid) => match state.room_connections.get(&jid) {
                Some(RoomConnection::Failed(_)) if !state.reconnecting => vec![Message::ScopedRoomRetry(state.room_retry_context(&jid))],
                _ => Vec::new(),
            },
            Target::Person(name) => self.message_person(state, name),
            Target::Actions(query) => {
                let mut palette = Palette::actions(state);
                palette.query = query.into();
                self.palette = Some(palette);
                self.caret = usize::MAX;
                Vec::new()
            }
            Target::Item(..) => Vec::new(),
            Target::Sidebar => self.toggle(state.saved_config.sidebar_collapsed, false, Message::ToggleSidebar),
            Target::Members => self.toggle(state.saved_config.members_collapsed, !state.saved_config.sidebar_collapsed, Message::ToggleMembers),
            Target::Close(context) => vec![Message::CloseConversation { context }],
            Target::Link(url) => vec![Message::OpenUrl(url)],
            Target::Picture { id, index } => {
                (self.mark, self.viewing) = (Some(id), Some(index));
                // The search bar would keep the keyboard.
                find(state, FindAction::Close)
            }
            Target::Entry(id) | Target::Text(id, _) => { if self.mark.is_some() { self.mark = Some(id); } Vec::new() }
            Target::Composer(line, part) => {
                self.mark = None;
                let text = state.message_input.text();
                let Some(shown) = text.split('\n').nth(line).and_then(|text| text.get(part.clone())) else { return Vec::new(); };
                let column = part.start + offset_at(shown, column - range.start);
                state.place_composer_caret(Position { line, column }, false);
                Vec::new()
            }
            Target::LoginField(field) => {
                self.login_field = field;
                self.caret = usize::MAX;
                if field == 2 { vec![login(state, LoginAction::Remember(!state.remember_me))] } else { Vec::new() }
            }
            Target::Connect => vec![login(state, LoginAction::Connect)],
            Target::SaveRoom => vec![Message::ScopedJoinForm { context: state.composer_id, action: JoinFormAction::Save(!state.save_room) }],
            Target::FindScope => find(state, FindAction::Scope(!state.find.as_ref().is_some_and(|find| find.all_scope))),
        }
    }

    /// Shows or hides a side list, or says why it cannot be shown.
    fn toggle(&mut self, hidden: bool, beside_sidebar: bool, message: Message) -> Vec<Message> {
        if !self.has_room_for_list(beside_sidebar) {
            self.notice = Some("The window is too narrow for this list.".into());
            // Hiding it still counts for when there is more room.
            if hidden { return Vec::new(); }
        }
        vec![message]
    }

    /// Opens a direct chat with someone in the room, if their address is known.
    fn message_person(&mut self, state: &Snack, name: String) -> Vec<Message> {
        let Some(Selection::Room(index)) = state.active else { return Vec::new(); };
        let room = &state.rooms[index];
        if name == room.own_nick { return Vec::new(); }
        match room.users.iter().find(|user| user.name == name) {
            Some(user) => if let Some(jid) = &user.jid {
                return vec![Message::OpenMemberChat { context: state.composer_id, nick: name, jid: jid.clone() }];
            } else { self.notice = Some(format!("This room hides the address of {name}.")); }
            None => self.notice = Some(format!("{name} is not in the room now.")),
        }
        Vec::new()
    }

    /// Scrolls the transcript up by `lines` (down when negative) and reports
    /// it as the window's scrollbar does, which loads older history.
    fn scroll_by(&mut self, state: &Snack, lines: isize) -> Vec<Message> {
        let (total, height, _) = self.measure(state);
        let furthest = total.saturating_sub(height);
        self.scroll = self.scroll.min(furthest).saturating_add_signed(lines).min(furthest);
        vec![Message::TerminalScrolled { at_bottom: self.scroll == 0 && lines <= 0, near_top: lines > 0 && self.scroll * 100 >= furthest * 92 }]
    }

    /// Moves the highlight to the next message up or down, starting at the
    /// newest one.
    fn browse(&mut self, state: &Snack, down: bool) -> Vec<Message> {
        let ids: Vec<i64> = backlog(state).map(|log| log.messages().iter()
            .filter_map(|entry| match entry { Entry::Chat { id, .. } => Some(*id), _ => None }).collect()).unwrap_or_default();
        let current = self.mark.and_then(|mark| ids.iter().position(|id| *id == mark));
        let next = match current {
            None => ids.len().checked_sub(1),
            Some(index) if down => Some((index + 1).min(ids.len() - 1)),
            Some(index) => Some(index.saturating_sub(1)),
        };
        let Some(next) = next else { return Vec::new(); };
        self.mark = Some(ids[next]);
        let before = self.scroll;
        self.show_mark(state);
        let top = next == 0 && !down;
        if self.scroll == before && !top { return Vec::new(); }
        vec![Message::TerminalScrolled { at_bottom: self.scroll == 0, near_top: top }]
    }

    fn browse_key(&mut self, state: &Snack, key: KeyEvent) -> Vec<Message> {
        let Some(id) = self.mark else { return Vec::new(); };
        let transcript = |action| Message::ScopedTranscript { context: state.composer_id, action };
        match key.code {
            KeyCode::Up | KeyCode::Char('k' | 'p') => self.browse(state, false),
            KeyCode::Down | KeyCode::Char('j') => self.browse(state, true),
            KeyCode::Char(' ') => vec![transcript(TranscriptAction::Select(id))],
            KeyCode::Char('c' | 'y') => self.copy(state),
            KeyCode::Char('v') => {
                if self.images.count(state, id) > 0 { self.viewing = Some(0); }
                else { self.notice = Some(if state.images { "This message has no image." } else { "Images need a terminal with 24-bit color." }.into()); }
                Vec::new()
            }
            KeyCode::Char('r') => { self.mark = None; vec![transcript(TranscriptAction::Quote(id))] }
            KeyCode::Char('o') | KeyCode::Enter => {
                let mut links: Vec<String> = backlog(state).into_iter().flat_map(|log| log.messages()).filter_map(|entry| match entry {
                    Entry::Chat { id: entry, body, .. } if *entry == id => Some(crate::ui::chat::parse_urls(body)),
                    _ => None,
                }).flatten().filter(|(_, link)| *link).map(|(url, _)| url.to_string()).collect();
                match links.len() {
                    0 => { self.notice = Some("This message has no link.".into()); Vec::new() }
                    1 => vec![Message::OpenUrl(links.remove(0))],
                    _ => { self.palette = Some(Palette::links(links)); self.caret = 0; Vec::new() }
                }
            }
            KeyCode::Esc | KeyCode::Char('q') => {
                self.mark = None;
                vec![transcript(TranscriptAction::Clear(state.selection_id))]
            }
            _ => Vec::new(),
        }
    }

    /// Copies the selected messages, or else the highlighted one.
    fn copy(&mut self, state: &Snack) -> Vec<Message> {
        let mark = self.mark.take().filter(|_| state.selected_msgs.is_empty());
        mark.map(|id| Message::SelectMessage { id }).into_iter().chain([Message::CopySelection]).collect()
    }

    fn composer_key(&mut self, state: &mut Snack, key: KeyEvent) -> Vec<Message> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let send = |state: &Snack, action| vec![composer(state, action)];
        let go = |state: &Snack, motion| vec![composer(state, ComposerAction::Input(Action::Move(motion)))];
        let modify = |state: &Snack, edit| vec![composer(state, ComposerAction::Input(Action::Edit(edit)))];
        match key.code {
            KeyCode::Enter if alt || shift || control => modify(state, Edit::Enter),
            // What Alt-Enter and Ctrl-Enter are in some terminals.
            KeyCode::Char('j') if control => modify(state, Edit::Enter),
            KeyCode::Enter => send(state, ComposerAction::Send),
            KeyCode::Tab if matches!(state.active, Some(Selection::Room(_))) => send(state, ComposerAction::Complete(false)),
            KeyCode::BackTab if matches!(state.active, Some(Selection::Room(_))) => send(state, ComposerAction::Complete(true)),
            KeyCode::Esc => self.newest(),
            // macOS keeps Ctrl-Up for itself.
            KeyCode::Char('p') if control && !alt => self.browse(state, false),
            KeyCode::Up if control => self.browse(state, false),
            KeyCode::End if control => self.newest(),
            KeyCode::Up | KeyCode::Down => self.vertical(state, key.code == KeyCode::Down),
            KeyCode::Left => go(state, if control || alt { Motion::WordLeft } else { Motion::Left }),
            KeyCode::Right => go(state, if control || alt { Motion::WordRight } else { Motion::Right }),
            KeyCode::Char('b') if alt => go(state, Motion::WordLeft),
            KeyCode::Char('f') if alt => go(state, Motion::WordRight),
            KeyCode::Home => self.line_edge(state, false),
            KeyCode::Char('a') if control => self.line_edge(state, false),
            KeyCode::End => self.line_edge(state, true),
            KeyCode::Char('e') if control => self.line_edge(state, true),
            KeyCode::Backspace if control || alt => send(state, ComposerAction::Edit(EditCommand::DeleteWordBackward)),
            KeyCode::Char('w' | 'h') if control => send(state, ComposerAction::Edit(EditCommand::DeleteWordBackward)),
            KeyCode::Delete if control || alt => send(state, ComposerAction::Edit(EditCommand::DeleteWordForward)),
            KeyCode::Char('u') if control => {
                let caret = state.message_input.cursor().position;
                if caret.column == 0 { return Vec::new(); }
                state.place_composer_caret(Position { line: caret.line, column: 0 }, true);
                modify(state, Edit::Backspace)
            }
            KeyCode::Char('z') if control => send(state, if shift { ComposerAction::Redo } else { ComposerAction::Undo }),
            KeyCode::Char('y') if control => send(state, ComposerAction::Redo),
            KeyCode::Backspace => modify(state, Edit::Backspace),
            KeyCode::Delete => modify(state, Edit::Delete),
            KeyCode::Char(c) if types(&key) => modify(state, Edit::Insert(c)),
            _ => Vec::new(),
        }
    }

    /// Back to the newest message.
    fn newest(&mut self) -> Vec<Message> {
        self.scroll = 0;
        vec![Message::TerminalScrolled { at_bottom: true, near_top: false }]
    }

    fn line_edge(&mut self, state: &mut Snack, end: bool) -> Vec<Message> {
        let line = state.message_input.cursor().position.line;
        let column = if end { state.message_input.line(line).map_or(0, |line| line.text.len()) } else { 0 };
        state.place_composer_caret(Position { line, column }, false);
        Vec::new()
    }

    /// Puts the previous message sent here into the composer, or the next one,
    /// and after the last one what was being written.
    fn recall(&mut self, state: &Snack, text: &str, down: bool) -> Vec<Message> {
        let text = text.trim_end_matches('\n');
        // Once changed, the text is a draft of its own.
        let current = self.recalled.take().filter(|recalled| recalled.text.trim_end_matches('\n') == text);
        let me = match state.active {
            Some(Selection::Room(index)) => Some(state.rooms[index].own_nick.as_str()),
            _ => state.connected_jid.as_deref().and_then(|jid| jid.split('@').next()),
        };
        let mut sent: Vec<(i64, &str)> = backlog(state).into_iter().flat_map(|log| log.messages()).filter_map(|entry| match entry {
            Entry::Chat { id, from, body, .. } if Some(from.as_str()) == me && !from.is_empty() => Some((*id, body.as_str())),
            _ => None,
        }).collect();
        // The same message twice in a row is one step.
        sent.dedup_by(|next, before| next.1 == before.1);
        // By its text too: a message gets another id once the server has it.
        let at = current.as_ref().and_then(|recalled| sent.iter().rposition(|(id, _)| *id == recalled.id)
            .or_else(|| sent.iter().rposition(|(_, body)| *body == recalled.text)));
        let next = match (at, down) {
            (Some(at), true) => Some(at + 1),
            (Some(at), false) => Some(at.saturating_sub(1)),
            (None, false) => sent.len().checked_sub(1),
            (None, true) => None,
        };
        let Some(next) = next else { return Vec::new(); };
        let draft = current.map_or_else(|| text.to_string(), |recalled| recalled.draft);
        let body = match sent.get(next) {
            Some((id, body)) => {
                self.recalled = Some(Recalled { id: *id, text: body.to_string(), draft });
                body.to_string()
            }
            None => draft,
        };
        let edit = if body.is_empty() { Edit::Delete } else { Edit::Paste(std::sync::Arc::new(body)) };
        vec![composer(state, ComposerAction::Input(Action::SelectAll)), composer(state, ComposerAction::Input(Action::Edit(edit)))]
    }

    /// Moves the caret between rows as wrapped here. Past the first or last
    /// row it brings back one's own earlier messages, as a shell does.
    fn vertical(&mut self, state: &mut Snack, down: bool) -> Vec<Message> {
        let text = state.message_input.text();
        let rows = composer_rows(&text, self.composer_columns(state));
        let caret = state.message_input.cursor().position;
        let row = caret_row(&rows, caret.line, caret.column);
        let target = if down { row + 1 } else { row.wrapping_sub(1) };
        let Some((line, range)) = rows.get(target).cloned() else { return self.recall(state, &text, down); };
        let lines: Vec<&str> = text.split('\n').collect();
        let column = width(&lines[caret.line][rows[row].1.start..caret.column]);
        let shown = &lines[line][range.clone()];
        let mut offset = offset_at(shown, column);
        // The end of a wrapped row is the start of the next one.
        if offset == shown.len() && range.end < lines[line].len() {
            offset = shown.char_indices().next_back().map_or(0, |(index, _)| index);
        }
        state.place_composer_caret(Position { line, column: range.start + offset }, false);
        Vec::new()
    }
}

fn find(state: &Snack, action: FindAction) -> Vec<Message> {
    state.find.as_ref().map(|find| Message::ScopedFind { context: find.id, action }).into_iter().collect()
}
