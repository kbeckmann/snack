//! Draws the terminal interface from the application state.
use std::fmt::Write as _;
use std::ops::Range;

use super::image::{Cache, Picture};
use super::input::{Focus, Palette, Picked, Target, focus};
use super::term::{self, Attribute, Color, MoveTo, Style};
use super::text::{Line, bar, bold, color, current, danger, faint, found, found_here, offset_at, paragraph, plain, selected, warning, width, wrap};
use crate::app::{AppState, RoomConnection, Selection};
use crate::room::backlog::Backlog;
use crate::room::message::{ChatStatus, EventKind, Message as Entry, mentions_cached, sender_label};
use crate::{Message, Snack};

const SIDEBAR: usize = 24;
const MEMBERS: usize = 20;
/// The center keeps at least this much before a side panel may show.
const CENTER: usize = 44;
const COMPOSER_ROWS: usize = 6;

/// What only the terminal keeps track of.
pub struct View {
    pub window: iced::window::Id,
    size: (usize, usize),
    /// Lines between the end of the transcript and the bottom of the screen.
    pub scroll: usize,
    conversation: crate::uuid::Uuid,
    pub login_field: usize,
    /// Whether a login was under way, to notice when it fails.
    connecting: bool,
    /// The caret in the focused one-line field; the composer has its own.
    pub caret: usize,
    /// The highlighted message while browsing the transcript.
    pub mark: Option<i64>,
    /// Which of its images fills the screen.
    pub viewing: Option<usize>,
    pub images: Cache,
    /// The earlier message brought back into the composer.
    pub recalled: Option<super::input::Recalled>,
    pub pressed: Option<super::input::Pressed>,
    /// The mouse selection: where it began and where it is now, each a
    /// message and a place in its body.
    pub selected: Option<((i64, usize), (i64, usize))>,
    /// The message clicked last, to notice a double click.
    pub clicked: Option<(i64, std::time::Instant)>,
    /// Text on its way to the clipboard.
    pub clipboard: Option<String>,
    pub palette: Option<Palette>,
    /// The failed close already asked about.
    prompted: Option<crate::uuid::Uuid>,
    pub notice: Option<String>,
    /// What each screen row shows, to redraw only what changed.
    shown: Vec<String>,
    /// What can be clicked on each screen row, as last drawn.
    pub targets: Vec<Vec<(Range<usize>, Target)>>,
    title: String,
}

/// The columns and rows given to each part.
struct Layout { sidebar: usize, center: usize, members: usize, height: usize }

/// A line of the transcript and the message it belongs to.
struct Row {
    line: Line,
    id: Option<i64>,
    /// An image, which of its rows this is, and its column.
    image: Option<(Picture, usize, usize)>,
}

/// The parts of the center around the transcript.
struct Center { above: Vec<Line>, transcript: usize, below: Vec<Line>, cursor: Option<(usize, usize)> }

pub fn backlog(state: &Snack) -> Option<&dyn Backlog> {
    match state.active? {
        Selection::Room(index) => state.rooms.get(index).map(|room| room as &dyn Backlog),
        Selection::Chat(index) => state.chats.get(index).map(|chat| chat as &dyn Backlog),
    }
}

impl View {
    pub fn new(state: &Snack, (columns, rows): (u16, u16)) -> Self {
        Self {
            window: iced::window::Id::unique(), size: (columns.into(), rows.into()), scroll: 0, conversation: state.composer_id,
            login_field: usize::from(!state.jid_input.is_empty()), connecting: false, caret: usize::MAX, mark: None, viewing: None, images: Default::default(), recalled: None, pressed: None, selected: None, clicked: None, clipboard: None, palette: None,
            prompted: None, notice: None, shown: Vec::new(), targets: Vec::new(), title: String::new(),
        }
    }

    pub fn resize(&mut self, columns: u16, rows: u16) {
        self.size = (columns.into(), rows.into());
        self.shown.clear();
    }

    /// Repaints everything, e.g. after another program wrote on the screen.
    pub fn refresh(&mut self) {
        self.shown.clear();
        if let Some(graphics) = &self.images.graphics { graphics.resend(); }
    }

    fn layout(&self, state: &Snack) -> Layout {
        let (columns, rows) = self.size;
        // An image gets the whole window.
        let connected = state.state == AppState::Connected && self.viewing.is_none();
        let mut center = columns;
        let mut panel = |wanted: bool, size: usize| if wanted && center >= CENTER + size + 1 { center -= size + 1; size } else { 0 };
        let sidebar = panel(connected && !state.saved_config.sidebar_collapsed, SIDEBAR);
        let members = panel(connected && !state.saved_config.members_collapsed && matches!(state.active, Some(Selection::Room(_))), MEMBERS);
        Layout { sidebar, center, members, height: rows.saturating_sub(1) }
    }

    /// Whether the window is wide enough for a side list.
    pub fn has_room_for_list(&self, beside_sidebar: bool) -> bool {
        self.size.0 >= CENTER + if beside_sidebar { SIDEBAR + 1 + MEMBERS + 1 } else { MEMBERS.max(SIDEBAR) + 1 }
    }

    /// The composer's columns, for moving the caret between wrapped rows.
    pub fn composer_columns(&self, state: &Snack) -> usize { self.layout(state).center.saturating_sub(3).max(2) }

    /// The transcript's lines, its height on screen, and the lines of the
    /// current search hit.
    pub fn measure(&self, state: &Snack) -> (usize, usize, Option<Range<usize>>) {
        let layout = self.layout(state);
        let height = self.center(state, &layout).transcript;
        let rows = self.transcript(state, layout.center);
        let hit = state.find.as_ref().and_then(|find| find.matches.get(find.index)).and_then(|hit| lines_of(&rows, hit.id));
        (rows.len(), height, hit)
    }

    /// Scrolls so the marked message is on screen.
    pub fn show_mark(&mut self, state: &Snack) {
        let layout = self.layout(state);
        let height = self.center(state, &layout).transcript;
        let rows = self.transcript(state, layout.center);
        let Some(lines) = self.mark.and_then(|id| lines_of(&rows, id)) else { return; };
        let above = rows.len() - lines.start;
        self.scroll = self.scroll.min(rows.len() - lines.end).max(above.saturating_sub(height));
    }

    /// Keeps this view consistent after the state changed. Returns messages
    /// when that moved the transcript to its end.
    pub fn follow(&mut self, state: &Snack) -> Vec<Message> {
        if self.conversation != state.composer_id {
            self.conversation = state.composer_id;
            self.scroll = 0;
            self.mark = None;
            self.recalled = None;
            (self.pressed, self.selected) = (None, None);
            self.caret = usize::MAX;
        }
        if self.mark.is_some_and(|mark| !backlog(state).is_some_and(|log| log.messages().iter().any(|entry| matches!(entry, Entry::Chat { id, .. } if *id == mark)))) {
            self.mark = None;
        }
        if self.mark.is_none() { self.viewing = None; }
        // After a refused login, the password is what to type next.
        let connecting = std::mem::replace(&mut self.connecting, state.state == AppState::Connecting);
        if connecting && state.state == AppState::Login && state.password_input.is_empty() {
            self.login_field = usize::from(!state.jid_input.is_empty());
            self.caret = usize::MAX;
        }
        // A failed close needs an answer; ask once for each attempt.
        let close = state.pending_close.filter(|close| !close.draining).map(|close| close.token);
        if close != self.prompted {
            self.prompted = close;
            self.palette = close.is_some().then(|| Palette::actions(state));
        }
        if self.scroll == 0 || state.state != AppState::Connected { return Vec::new(); }
        let (total, height, _) = self.measure(state);
        let furthest = total.saturating_sub(height);
        if self.scroll <= furthest { return Vec::new(); }
        self.scroll = furthest;
        if furthest == 0 { vec![Message::TerminalScrolled { at_bottom: true, near_top: false }] } else { Vec::new() }
    }

    pub fn draw(&mut self, state: &Snack) -> std::io::Result<()> {
        if let Some(graphics) = &self.images.graphics { graphics.trim(); }
        let (rows, targets, cursor) = self.compose(state);
        self.targets = targets;
        let mut out = self.images.graphics.as_ref().map(|graphics| graphics.take_outbox()).unwrap_or_default();
        if let Some(text) = self.clipboard.take() { term::copy(&text)?; }
        out.push_str(term::BEGIN_UPDATE);
        out.push_str(term::HIDE_CURSOR);
        if self.shown.len() != rows.len() {
            out.push_str(term::CLEAR);
            self.shown = vec![String::new(); rows.len()];
        }
        for (index, row) in rows.into_iter().enumerate() {
            if self.shown[index] != row {
                out.push_str(&row);
                self.shown[index] = row;
            }
        }
        let unread = state.rooms.iter().filter(|room| room.unread).count() + state.chats.iter().filter(|chat| chat.unread).count();
        let title = if unread > 0 { format!("({unread}) {}", state.title()) } else { state.title() };
        if self.title != title {
            let clean: String = title.chars().filter(|c| !c.is_control()).collect();
            out.push_str(&term::set_title(&clean));
            self.title = title;
        }
        if let Some((column, row)) = cursor { let _ = write!(out, "{}{}", MoveTo(column as u16, row as u16), term::SHOW_CURSOR); }
        out.push_str(term::END_UPDATE);
        term::print(&out)
    }

    #[cfg(test)]
    fn screen(&self, state: &Snack) -> (Vec<String>, Option<(usize, usize)>) {
        let (rows, _, cursor) = self.compose(state);
        (rows, cursor)
    }

    /// Every screen row, ready to print, what can be clicked on it, and where
    /// the cursor goes.
    #[allow(clippy::type_complexity)]
    fn compose(&self, state: &Snack) -> (Vec<String>, Vec<Vec<(Range<usize>, Target)>>, Option<(usize, usize)>) {
        let layout = self.layout(state);
        let mut center = self.center(state, &layout);
        let transcript = if center.transcript > 0 { self.transcript(state, layout.center) } else { Vec::new() };
        let mut lines = center.above;
        lines.truncate(layout.height);
        // Without enough messages to fill the space, they start at the top.
        let end = transcript.len() - self.scroll.min(transcript.len().saturating_sub(center.transcript));
        let start = end.saturating_sub(center.transcript);
        let from = lines.len();
        lines.extend(transcript.into_iter().skip(start).take(end - start).map(|row| match &row.image {
            Some((picture, index, indent)) => self.images.line(picture, *index, *indent).with_targets(row.line.targets),
            None => row.line,
        }));
        lines.resize(from + center.transcript, Line::default());
        lines.append(&mut center.below);
        lines.resize(layout.height, Line::default());

        let sidebar = if layout.sidebar > 0 { self.sidebar(state, layout.height) } else { Vec::new() };
        let members = if layout.members > 0 { members(state, layout.height) } else { Vec::new() };
        let empty = Line::default();
        let offset = if layout.sidebar > 0 { layout.sidebar + 1 } else { 0 };
        let mut rows = Vec::with_capacity(layout.height + 1);
        let mut targets = Vec::with_capacity(layout.height + 1);
        for (index, line) in lines.iter().enumerate() {
            let mut row = String::new();
            let mut clicks = Vec::new();
            // Each part is placed at its own column, so text that a terminal
            // measures differently cannot push the next part aside.
            let mut part = |column: usize, columns: usize, line: &Line| {
                let _ = write!(row, "{}", MoveTo(column as u16, index as u16));
                line.write(columns, &mut row);
                clicks.extend(line.targets.iter().map(|(range, target)|
                    (column + range.start.min(columns)..column + range.end.min(columns), target.clone())));
            };
            part(offset, layout.center, line);
            if layout.sidebar > 0 {
                part(0, layout.sidebar, sidebar.get(index).unwrap_or(&empty));
                part(layout.sidebar, 1, &Line::new("│", faint()));
            }
            if layout.members > 0 {
                part(offset + layout.center, 1, &Line::new("│", faint()));
                part(offset + layout.center + 1, layout.members, members.get(index).unwrap_or(&empty));
            }
            rows.push(row);
            targets.push(clicks);
        }
        if self.size.1 > 0 {
            // The last cell stays empty: some terminals scroll when it is written.
            let mut row = format!("{}", MoveTo(0, layout.height as u16));
            self.status(state).write(self.size.0.saturating_sub(1), &mut row);
            rows.push(row);
            targets.push(vec![(0..self.size.0, Target::Actions(""))]);
        }
        let cursor = center.cursor.map(|(column, row)| ((offset + column).min(self.size.0.saturating_sub(1)), row))
            .filter(|(_, row)| *row < layout.height);
        (rows, targets, cursor)
    }

    /// Everything in the center but the transcript, whose height is what is left.
    fn center(&self, state: &Snack, layout: &Layout) -> Center {
        let (columns, height) = (layout.center, layout.height);
        if state.session_is_draining() {
            let closing = if state.pending_close.is_some_and(|close| close.draining) { "Closing…" } else { "Disconnecting…" };
            return Center { above: vec![Line::new(closing, bold()), Line::new("Finishing your connection and saving messages.", plain())],
                transcript: 0, below: Vec::new(), cursor: None };
        }
        let mut above = notices(state, columns);
        above.truncate(height * 2 / 5);
        if let Some(palette) = &self.palette {
            above.push(Line::new(palette.title, bold()));
            let mut cursor = None;
            field(&mut above, &mut cursor, "Filter: ", &palette.query, self.caret, columns, true);
            let matches = palette.matches();
            let space = height.saturating_sub(above.len()).max(1);
            let first = (palette.index + 1).saturating_sub(space);
            for (index, item) in matches.iter().enumerate().skip(first).take(space) {
                let style = if index == palette.index { current() } else { plain() };
                above.push(Line::new(&format!(" {} ", item.label), style).filled().to(Target::Item(index, item.label.clone())));
            }
            if matches.is_empty() { above.push(Line::new(" Nothing matches", faint())); }
            return Center { above, transcript: 0, below: Vec::new(), cursor };
        }
        let mut cursor = None;
        let focus = focus(state, self);
        if let (Focus::Browse, Some(index), Some(id)) = (&focus, self.viewing, self.mark) {
            let body = backlog(state).into_iter().flat_map(|log| log.messages()).find_map(|entry| match entry {
                Entry::Chat { id: entry, body, .. } if *entry == id => Some(body.as_str()),
                _ => None,
            }).unwrap_or_default();
            let pictures = self.images.pictures(state, body, columns, Some(height));
            if let Some(picture) = pictures.get(index) {
                let mut above = vec![Line::default(); height.saturating_sub(picture.rows()) / 2];
                let indent = columns.saturating_sub(picture.columns()) / 2;
                above.extend((0..picture.rows()).map(|row| self.images.line(picture, row, indent)));
                return Center { above, transcript: 0, below: Vec::new(), cursor: None };
            }
        }
        match focus {
            Focus::Login(_) | Focus::Waiting | Focus::Recovery => {
                self.login(state, &focus, &mut above, &mut cursor, columns);
                Center { above, transcript: 0, below: Vec::new(), cursor }
            }
            Focus::Join => {
                let joining = state.joining_room.is_some();
                above.push(Line::new(if joining { "Joining…" } else { "Join a room" }, bold()));
                field(&mut above, &mut cursor, "Room: ", &state.join_input, self.caret, columns, !joining);
                above.push(Line::new(&format!("{} Save this room (Tab)", tick(state.save_room)), plain()).to(Target::SaveRoom));
                if let Some(error) = &state.join_error { above.extend(paragraph(error, columns, danger())); }
                above.push(Line::new("Enter joins, e.g. room@conference.example.org. Esc cancels.", faint()));
                Center { above, transcript: 0, below: Vec::new(), cursor }
            }
            Focus::Nothing => {
                let joining = state.room_connections.values().any(|connection| matches!(connection, RoomConnection::Joining));
                above.push(Line::new(if state.reconnecting { "Reconnecting to your rooms…" }
                    else if joining { "Joining your rooms…" } else { "No conversation is open" }, bold()));
                above.push(Line::new("Ctrl-K lists what you can do.", faint()));
                Center { above, transcript: 0, below: Vec::new(), cursor }
            }
            Focus::Find | Focus::Browse | Focus::Composer => {
                let mut head = header(state, layout);
                head.append(&mut above);
                let mut below = Vec::new();
                below.push(Line::new(&"─".repeat(columns), faint()));
                if let Some(find) = &state.find {
                    let count = if find.query.trim().is_empty() || find.error.is_some() { String::new() }
                        else if find.matches.is_empty() { "no results".into() }
                        else { format!("{}/{}", find.index + 1, find.matches.len()) };
                    field(&mut below, &mut cursor, "Find: ", &find.query, self.caret, columns, true);
                    below.push(Line::new(&format!("{} All rooms (Tab)  {count}", tick(find.all_scope)), faint()).to(Target::FindScope));
                    if let Some(error) = &find.error { below.extend(paragraph(error, columns, danger()).into_iter().take(2)); }
                } else {
                    self.composer(state, &mut below, &mut cursor, matches!(focus, Focus::Composer));
                }
                // In a very low window the input matters most.
                below.truncate(height);
                head.truncate(height - below.len());
                let transcript = height - below.len() - head.len();
                let cursor = cursor.map(|(column, row)| (column, head.len() + transcript + row));
                Center { above: head, transcript, below, cursor }
            }
        }
    }

    fn login(&self, state: &Snack, focus: &Focus, lines: &mut Vec<Line>, cursor: &mut Option<(usize, usize)>, columns: usize) {
        if let Some(error) = &state.saved_config.load_error {
            lines.push(Line::new("Saved settings need recovery", bold()));
            lines.extend(paragraph(error, columns, danger()));
            lines.extend(paragraph("Your existing settings have been kept. Repair the file or its permissions and retry, or back it up and start with new settings. Press Ctrl-K to choose.", columns, plain()));
            if let Some(notice) = &state.config_notice { lines.extend(paragraph(notice, columns, plain())); }
            return;
        }
        let connecting = state.state == AppState::Connecting;
        lines.push(Line::new(if connecting { "Connecting…" } else { "Connect to account" }, bold()));
        lines.push(Line::default());
        let on = |index: usize| matches!(focus, Focus::Login(field) if *field == index);
        field(lines, cursor, "Address:  ", &state.jid_input, self.caret, columns, on(0));
        let click = |lines: &mut Vec<Line>, index| if let Some(line) = lines.last_mut() { *line = std::mem::take(line).to(Target::LoginField(index)); };
        click(lines, 0);
        // Never the password itself, only its length.
        let hidden = "•".repeat(state.password_input.chars().count());
        let caret = state.password_input.char_indices().take_while(|(index, _)| *index < self.caret).count() * "•".len();
        field(lines, cursor, "Password: ", &hidden, caret, columns, on(1));
        click(lines, 1);
        let style = if on(2) { plain().attribute(Attribute::Reverse) } else { plain() };
        lines.push(Line::new(&format!("{} Auto-login", tick(state.remember_me)), style).filled());
        click(lines, 2);
        if !connecting { lines.push(Line::new("[ Connect ]", bold()).to(Target::Connect)); }
        lines.push(Line::default());
        lines.push(Line::new(if connecting { "Esc cancels." } else { "Tab moves, Space ticks, Enter connects. Ctrl-K lists more." }, faint()));
        if state.saved_login_unlock.is_some() { lines.push(Line::new("Waiting for the saved password to be unlocked…", plain())); }
        if let Some(notice) = &state.config_notice { lines.extend(paragraph(notice, columns, plain())); }
        if let Some(error) = &state.connect_error { lines.extend(paragraph(error, columns, danger())); }
    }

    fn composer(&self, state: &Snack, lines: &mut Vec<Line>, cursor: &mut Option<(usize, usize)>, focused: bool) {
        let columns = self.composer_columns(state);
        let text = state.message_input.text();
        if text.is_empty() {
            if focused { *cursor = Some((2, lines.len())); }
            lines.push(Line::new("> ", faint()).then("Type a message…", faint()));
            return;
        }
        let rows = composer_rows(&text, columns);
        let position = state.message_input.cursor().position;
        let at = caret_row(&rows, position.line, position.column);
        let first = (at + 1).saturating_sub(COMPOSER_ROWS);
        let logical: Vec<&str> = text.split('\n').collect();
        for (index, (line, range)) in rows.iter().enumerate().skip(first).take(COMPOSER_ROWS) {
            let row = &logical[*line][range.clone()];
            if index == at && focused {
                let before = &row[..position.column.saturating_sub(range.start).min(row.len())];
                *cursor = Some((2 + width(before).min(columns), lines.len()));
            }
            let mut shown = Line::new(if index == 0 { "> " } else { "  " }, faint()).then(row, plain());
            shown.targets.push((2..usize::MAX, Target::Composer(*line, range.clone())));
            lines.push(shown);
        }
    }

    fn transcript(&self, state: &Snack, columns: usize) -> Vec<Row> {
        let Some(log) = backlog(state) else { return Vec::new(); };
        let (nick, markers): (Option<&str>, &[usize]) = match state.active {
            Some(Selection::Room(index)) => (Some(&state.rooms[index].own_nick), &state.rooms[index].history_markers),
            _ => (state.connected_jid.as_deref().and_then(|jid| jid.split('@').next()), &[]),
        };
        let entries = log.messages();
        // One column for all names, unless that would squeeze the messages.
        let names = entries.iter().filter_map(|entry| match entry { Entry::Chat { from, .. } => Some(width(sender_label(from))), _ => None })
            .max().unwrap_or(4).min(16);
        let hits: std::collections::HashSet<i64> = state.find.iter().flat_map(|find| find.matches.iter().map(|hit| hit.id)).collect();
        let query = state.find.as_ref().map_or("", |find| find.query.trim());
        let here = state.find.as_ref().and_then(|find| find.matches.get(find.index)).map(|hit| hit.id);
        let picked = self.picked(state);
        let mut rows = Vec::with_capacity(entries.len() * 2);
        let rule = |label: &str, style: Style| {
            let side = "─".repeat(columns.saturating_sub(width(label) + 2) / 2);
            Row { line: Line::new(&format!("{side} {label} {side}"), style), id: None, image: None }
        };
        if log.more_history() { rows.push(rule("PageUp for earlier messages", faint())); }
        let mut day = None;
        for (index, entry) in entries.iter().enumerate() {
            let received = match entry { Entry::Chat { received, .. } | Entry::Event { received, .. } => received.with_timezone(&chrono::Local) };
            if day != Some(received.date_naive()) {
                day = Some(received.date_naive());
                rows.push(rule(&received.format("%a %-d %b %Y").to_string(), faint()));
            }
            if markers.contains(&index) { rows.push(rule("reconnected — history below", color(Color::Blue))); }
            else if log.read_marker() == Some(index) { rows.push(rule("new messages", danger())); }
            let time = received.format("%H:%M ").to_string();
            match entry {
                Entry::Event { kind, nick, .. } => {
                    let text = event_text(kind, nick);
                    for (index, range) in wrap(&text, columns.saturating_sub(8)).into_iter().enumerate() {
                        rows.push(Row { line: Line::new(if index == 0 { " " } else { "       " }, faint())
                            .then(if index == 0 { &time } else { "" }, faint()).then(&text[range], faint()), id: None, image: None });
                    }
                }
                Entry::Chat { id, from, body, status, .. } => {
                    let mark = self.mark == Some(*id);
                    let chosen = state.selected_msgs.contains(id) || matches!(&picked, Some(Picked::Messages(picked)) if picked.contains(id));
                    let mention = nick.is_some_and(|nick| from != nick && mentions_cached(body, nick));
                    let name_style = if from.is_empty() { warning() } else { color(name_color(from)).bold() };
                    // Names line up in a column; in a narrow window the
                    // message goes below its name instead.
                    let beside = columns >= names + 32;
                    let indent = if beside { 1 + time.len() + names + 1 } else { 3 };
                    let name = sender_label(from);
                    let gutter = Line::new(if chosen { "✓" } else if mark || here == Some(*id) { "›" } else if mention { "▌" } else { " " }, warning()).then(&time, faint());
                    let in_room = matches!(state.active, Some(Selection::Room(_))) && !from.is_empty();
                    let push_name = |line: &mut Line, shown: &str| if in_room { line.push_target(shown, name_style, Target::Person(from.clone())); }
                        else { line.push(shown, name_style); };
                    let mut lines = Vec::new();
                    let mut first = if beside {
                        let shown = &name[..offset_at(name, names)];
                        let mut line = gutter;
                        push_name(&mut line, shown);
                        Some(line.then(&" ".repeat(names + 1 - width(shown)), plain()))
                    } else {
                        let mut line = gutter;
                        push_name(&mut line, name);
                        lines.push(line);
                        None
                    };
                    // Words to pick out: the search, or else one's own name.
                    let (word, word_style) = if hits.contains(id) { (query, if here == Some(*id) { found_here() } else { found() }) }
                        else if mention { (nick.unwrap_or_default(), found()) } else { ("", plain()) };
                    let part = match &picked { Some(Picked::Text(picked, part)) if picked == id => Some(part), _ => None };
                    let word_style = if part.is_some() { current() } else { word_style };
                    let mut base = 0;
                    for text in body.split('\n') {
                        let from = base;
                        base += text.len() + 1;
                        let words = match part {
                            Some(part) => vec![part.start.saturating_sub(from).min(text.len())..part.end.saturating_sub(from).min(text.len())],
                            None => occurrences(text, word),
                        };
                        for range in wrap(text, columns.saturating_sub(indent)) {
                            let mut line = first.take().unwrap_or_else(|| Line::new(&" ".repeat(indent), plain()));
                            let (column, shown) = (line.width(), from + range.start..from + range.end);
                            push_body(&mut line, text, range, if mention { warning() } else { plain() }, &words, word_style);
                            line.targets.push((column..usize::MAX, Target::Text(*id, shown)));
                            lines.push(line);
                        }
                    }
                    let badge = match status {
                        ChatStatus::Pending(_) | ChatStatus::Queued(_) => Some(("sending…", faint())),
                        ChatStatus::Unconfirmed => Some(("not confirmed", faint())),
                        ChatStatus::Failed(_) => Some(("not sent", danger())),
                        ChatStatus::Sending(_) | ChatStatus::Confirmed | ChatStatus::Submitted(_) => None,
                    };
                    if let Some((badge, style)) = badge {
                        let badge = format!(" ({badge})");
                        let fits = lines.last().is_some_and(|line| line.width() + width(&badge) <= columns);
                        if fits { lines.last_mut().unwrap().push(&badge, style); }
                        else { lines.push(Line::new(&" ".repeat(indent - 1), plain()).then(&badge, style)); }
                    }
                    for line in lines {
                        // One color for the whole row: parts in colors of
                        // their own are hard to read on a background.
                        let line = if mark { line.restyle(|_| current()) } else if chosen { line.restyle(|_| selected()) } else { line };
                        rows.push(Row { line: line.to(Target::Entry(*id)), id: Some(*id), image: None });
                    }
                    for (index, picture) in self.images.pictures(state, body, columns.saturating_sub(indent), None).into_iter().enumerate() {
                        let mut line = Line::default();
                        line.targets.push((indent..indent + picture.columns(), Target::Picture { id: *id, index }));
                        rows.extend((0..picture.rows()).map(|row| Row { line: line.clone(), id: Some(*id), image: Some((picture.clone(), row, indent)) }));
                    }
                }
            }
        }
        rows
    }

    fn sidebar(&self, state: &Snack, height: usize) -> Vec<Line> {
        let mut lines = vec![Line::new(" ROOMS", faint()).then("  + join", faint()).to(Target::JoinRoom)];
        let mut active = 0;
        let entry = |title: &str, sign: &str, selected: bool, unread: bool| {
            let style = if selected { current() } else if unread { bold() } else { plain() };
            Line::new(if unread { "•" } else { " " }, if selected { style } else { warning() }).then(&format!("{sign}{title}"), style).filled()
        };
        for (index, room) in state.rooms.iter().enumerate() {
            let selected = state.active == Some(Selection::Room(index));
            if selected { active = lines.len(); }
            lines.push(entry(&room.title, "#", selected, room.unread).to(Target::Room(room.jid.clone())));
        }
        for jid in state.unopened_room_jids() {
            let (sign, style) = match state.room_connections.get(jid) {
                Some(RoomConnection::Failed(_)) => (" ! ", danger()),
                _ => (" … ", faint()),
            };
            lines.push(Line::new(sign, style).then(jid, style).to(Target::Unopened(jid.to_string())));
        }
        lines.push(Line::default());
        lines.push(Line::new(" DIRECT MESSAGES", faint()));
        for (index, chat) in state.chats.iter().enumerate() {
            let selected = state.active == Some(Selection::Chat(index));
            if selected { active = lines.len(); }
            lines.push(entry(&chat.title, "", selected, chat.unread).to(Target::Chat(chat.jid.clone())));
        }
        if !state.earlier_chats.is_empty() { lines.push(Line::new(&format!(" {} earlier (Ctrl-K)", state.earlier_chats.len()), faint()).to(Target::Actions("reopen "))); }
        // Keep the open conversation in view in a long list.
        let first = (active + 2).saturating_sub(height).min(lines.len().saturating_sub(height));
        lines.split_off(first)
    }

    fn status(&self, state: &Snack) -> Line {
        let bar = bar();
        let who = state.own_jid().map(|jid| jid.split('/').next().unwrap_or(jid)).unwrap_or("Not connected");
        let presence = if state.reconnecting { " (reconnecting…)" } else { "" };
        let hint = if self.palette.is_some() { "Up/Down choose · Enter run · Esc back" }
            else { match focus(state, self) {
                Focus::Browse if self.viewing.is_some() => "Left/Right other images · Click or Esc back",
                Focus::Browse => "Up/Down move · Space select · C copy · R quote · O link · V image · Esc done",
                Focus::Find => "Enter next · Up/Down previous/next · Esc close",
                Focus::Composer if backlog(state).is_some_and(|log| !log.anchored_bottom()) => "Scrolled back · Esc newest · Ctrl-K actions",
                Focus::Composer => "Ctrl-K actions · Ctrl-F find · Ctrl-P browse · Ctrl-Q quit",
                _ => "Ctrl-K actions · Ctrl-Q quit",
            } };
        let left = format!(" {who}{presence}  ");
        let right = self.notice.as_deref().unwrap_or(hint);
        let gap = self.size.0.saturating_sub(width(&left) + width(right) + 2);
        Line::new(&left, bar.bold()).then(&" ".repeat(gap), bar).then(right, bar).filled()
    }
}

fn lines_of(rows: &[Row], id: i64) -> Option<Range<usize>> {
    let start = rows.iter().position(|row| row.id == Some(id))?;
    Some(start..start + rows[start..].iter().take_while(|row| row.id == Some(id)).count())
}

fn tick(on: bool) -> &'static str { if on { "[x]" } else { "[ ]" } }

/// A one-line input. Long text scrolls so the caret stays visible.
fn field(lines: &mut Vec<Line>, cursor: &mut Option<(usize, usize)>, label: &str, text: &str, caret: usize, columns: usize, focused: bool) {
    let space = columns.saturating_sub(width(label) + 1).max(1);
    let caret = super::input::boundary(text, caret);
    let before = width(&text[..caret]);
    let start = if focused { offset_at(text, before.saturating_sub(space)) } else { 0 };
    if focused { *cursor = Some((width(label) + width(&text[start..caret]), lines.len())); }
    lines.push(Line::new(label, if focused { bold() } else { faint() }).then(&text[start..], plain()));
}

/// The composer's rows on screen: a line of the draft and a part of it.
pub fn composer_rows(text: &str, columns: usize) -> Vec<(usize, Range<usize>)> {
    text.split('\n').enumerate().flat_map(|(index, line)| wrap(line, columns).into_iter().map(move |range| (index, range))).collect()
}

pub fn caret_row(rows: &[(usize, Range<usize>)], line: usize, column: usize) -> usize {
    rows.iter().rposition(|(index, range)| *index == line && range.start <= column).unwrap_or(0)
}

/// Where `word` is in `text`. Case matters only outside ASCII, as in search.
fn occurrences(text: &str, word: &str) -> Vec<Range<usize>> {
    if word.is_empty() { return Vec::new(); }
    // This keeps every byte in its place.
    text.to_ascii_lowercase().match_indices(&word.to_ascii_lowercase()).map(|(at, word)| at..at + word.len()).collect()
}

/// Adds part of a message, underlining its links and picking out `words`.
fn push_body(line: &mut Line, text: &str, range: Range<usize>, style: Style, words: &[Range<usize>], word_style: Style) {
    let mut at = 0;
    for (part, link) in crate::ui::chat::parse_urls(text) {
        let (start, end) = (at.max(range.start), (at + part.len()).min(range.end));
        at += part.len();
        let style = if link { color(Color::Cyan).attribute(Attribute::Underlined) } else { style };
        let first_column = line.width();
        let mut from = start;
        for word in words {
            let (first, last) = (word.start.max(from), word.end.min(end));
            if first >= last { continue; }
            line.push(&text[from..first], style);
            line.push(&text[first..last], word_style);
            from = last;
        }
        if from < end { line.push(&text[from..end], style); }
        if link && start < end { line.targets.push((first_column..line.width(), Target::Link(part.to_string()))); }
    }
}

/// A steady color for each name. Yellow and red have other meanings here.
fn name_color(name: &str) -> Color {
    const COLORS: [Color; 6] = [Color::Green, Color::Blue, Color::Magenta, Color::Cyan, Color::DarkGreen, Color::DarkCyan];
    COLORS[name.bytes().fold(0usize, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into())) % COLORS.len()]
}

fn event_text(kind: &EventKind, nick: &str) -> String {
    match kind {
        EventKind::Joined => format!("* {nick} has joined the room"),
        EventKind::Left => format!("* {nick} has left the room"),
        EventKind::StatusChanged(show) => match show.as_deref() {
            None => format!("* {nick} is now online"),
            Some("away") => format!("* {nick} is now away"),
            Some("xa") => format!("* {nick} is now extended away"),
            Some("dnd") => format!("* {nick} is do not disturb"),
            Some("chat") => format!("* {nick} is free for chat"),
            Some(other) => format!("* {nick} status: {other}"),
        },
    }
}

/// The conversation's title between the buttons for the side lists.
fn header(state: &Snack, layout: &Layout) -> Vec<Line> {
    let columns = layout.center;
    // The arrows point to where the list goes.
    let mut title = Line::default();
    title.push_target(if layout.sidebar > 0 { "[«]" } else { "[»]" }, faint(), Target::Sidebar);
    title.push(" ", plain());
    let mut lines = Vec::new();
    match state.active {
        Some(Selection::Room(index)) => {
            let room = &state.rooms[index];
            let topic = room.topic.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut title = title.then(&format!("#{}  ", room.title), bold()).then(&topic, faint()).fit(columns.saturating_sub(4)).then(" ", plain());
            title.push_target(if layout.members > 0 { "[»]" } else { "[«]" }, faint(), Target::Members);
            lines.push(title);
            for notice in crate::ui::chat::privacy_notices(room.privacy) { lines.extend(paragraph(notice, columns, warning())); }
        }
        Some(Selection::Chat(index)) => {
            let chat = &state.chats[index];
            // A long name leaves room for the button.
            let name = &chat.title[..offset_at(&chat.title, columns.saturating_sub(title.width() + 4))];
            title.push(name, bold());
            title.push(" ", plain());
            title.push_target("[x]", faint(), Target::Close(state.composer_id));
            lines.push(title.then("  ", plain()).then(&chat.jid, faint()));
        }
        None => {}
    }
    lines.push(Line::new(&"─".repeat(columns), faint()));
    lines
}

fn members(state: &Snack, height: usize) -> Vec<Line> {
    let Some(Selection::Room(index)) = state.active else { return Vec::new(); };
    let users = &state.rooms[index].users;
    let mut lines = vec![Line::new(&format!(" MEMBERS ({})", users.len()), faint())];
    // The rest can be reached by name through Ctrl-K.
    let fits = if users.len() < height { users.len() } else { height.saturating_sub(2) };
    for user in &users[..fits] {
        let (dot, style) = match user.show.as_deref() {
            Some("away") | Some("xa") => (warning(), faint()),
            Some("dnd") => (danger(), plain()),
            _ => (color(Color::Green), plain()),
        };
        lines.push(Line::new(" ● ", dot).then(&user.name, style).to(Target::Person(user.name.clone())));
    }
    if fits < users.len() { lines.push(Line::new(&format!("   {} more", users.len() - fits), faint()).to(Target::Actions("message "))); }
    lines
}

/// Problems that need attention, as the window shows them above the
/// conversation. What to do about each is listed first under Ctrl-K.
fn notices(state: &Snack, columns: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut add = |text: &str, style| lines.extend(paragraph(text, columns, style));
    if let Some(error) = &state.settings_save_error { add(error, danger()); }
    else if state.pending_close.is_some() { add("Closing is paused until pending changes are saved.", danger()); }
    if let Some(error) = &state.credential_error { add(error, danger()); }
    else if !state.saved_config.pending_credential_removals.is_empty() { add("Saved password cleanup is pending.", warning()); }
    if let Some(error) = &state.saved_login_error { add(error, danger()); }
    if state.state == AppState::Connected {
        if let Some(Selection::Room(index)) = state.active {
            let room = &state.rooms[index];
            if !state.reconnecting && matches!(state.room_connections.get(&room.jid), Some(RoomConnection::Joining)) {
                add(&format!("Joining {}… Messages will remain queued until entry is confirmed.", room.title), plain());
            }
        }
        for (jid, connection) in &state.room_connections {
            if let RoomConnection::Failed(reason) = connection {
                add(&format!("Could not join {jid}: {reason} Messages will remain queued. Ctrl-K retries."), danger());
            }
        }
    }
    if let Some(error) = &state.send_error { add(error, danger()); }
    if let Some(send) = super::input::rejected(state) {
        add(&format!("Could not send to {}: {} Ctrl-K copies or discards it.", send.conversation, send.reason), danger());
    }
    if state.has_unsaved_message_updates() {
        add("Some message updates have not been saved. Keep Snack open while it retries.", danger());
    } else if !state.outbox_replay_pending.is_empty() {
        add("Queued messages cannot be loaded yet. Snack will retry automatically.", danger());
    }
    lines
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
