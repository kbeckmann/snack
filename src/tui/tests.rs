use super::*;
use crate::tui::term::{Event, KeyCode, KeyEvent, KeyModifiers};

/// What the terminal would show, as rows of text.
fn grid(view: &View, state: &Snack) -> Vec<String> {
    let (columns, rows) = view.size;
    let mut cells = vec![vec![String::from(" "); columns]; rows];
    for row in view.screen(state).0 {
        let (mut x, mut y) = (0, 0);
        let mut rest = row.as_str();
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            if c != '\u{1b}' {
                assert!(!c.is_control(), "{c:?} reached the terminal");
                let wide = width(&c.to_string());
                if wide == 0 { continue; }
                cells[y][x] = c.to_string();
                for cell in cells[y].iter_mut().take(x + wide).skip(x + 1) { cell.clear(); }
                x += wide;
                continue;
            }
            let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap();
            let (sequence, command) = (&rest[1..end], &rest[end..end + 1]);
            assert!(rest.starts_with('[') && matches!(command, "H" | "m"), "{rest:?}");
            if command == "H" {
                let (row, column) = sequence.split_once(';').unwrap();
                (y, x) = (row.parse::<usize>().unwrap() - 1, column.parse::<usize>().unwrap() - 1);
            }
            rest = &rest[end + 1..];
        }
    }
    cells.into_iter().map(|row| row.concat()).collect()
}

fn shows(view: &View, state: &Snack, text: &str) -> bool { grid(view, state).iter().any(|row| row.contains(text)) }

fn chat(jid: &str, bodies: &[&str]) -> crate::room::chat::Chat {
    crate::room::chat::Chat {
        jid: jid.into(), title: jid.split('@').next().unwrap().into(), unread: false, read_marker: None, read_boundary: None,
        parked_messages: Vec::new(),
        messages: bodies.iter().enumerate().map(|(index, body)| Entry::Chat {
            id: index as i64 + 1, from: "alice".into(), body: (*body).into(), received: chrono::Utc::now(), status: crate::room::message::ChatStatus::Confirmed,
        }).collect(),
        oldest_loaded_id: None, local_cursor: None, has_older: false, at_live_tail: true, anchored_bottom: true,
        mam_in_flight: false, mam_exhausted: true, mam_cursor: None,
    }
}

fn connected(bodies: &[&str]) -> (Snack, View) {
    let mut state = Snack::test_state();
    state.terminal = true;
    state.images = false;
    state.state = AppState::Connected;
    state.connected_jid = Some("me@example.org/device".into());
    state.chats = vec![chat("alice@example.org", bodies), chat("bob@example.org", &["from bob"])];
    state.active = Some(Selection::Chat(0));
    let view = View::new(&state, (100, 24));
    (state, view)
}

/// Runs an event as the main loop does, including scroll operations.
fn send(state: &mut Snack, view: &mut View, event: Event) {
    let mut messages = view.input(state, event);
    loop {
        for message in std::mem::take(&mut messages) {
            let task = state.update(message);
            let Some(mut stream) = iced_winit::runtime::task::into_stream(task) else { continue; };
            use iced::futures::{FutureExt, StreamExt};
            while let Some(Some(action)) = stream.next().now_or_never() {
                if let iced_winit::runtime::Action::Widget(operation) = action { crate::tui::operate(state, view, operation); }
                else if let iced_winit::runtime::Action::Output(message) = action { messages.push(message); }
            }
        }
        messages.extend(view.follow(state));
        if messages.is_empty() { break; }
    }
}

fn press(state: &mut Snack, view: &mut View, code: KeyCode, modifiers: KeyModifiers) {
    send(state, view, Event::Key(KeyEvent::new(code, modifiers)));
}

fn key(state: &mut Snack, view: &mut View, code: KeyCode) { press(state, view, code, KeyModifiers::NONE); }

fn control(state: &mut Snack, view: &mut View, c: char) { press(state, view, KeyCode::Char(c), KeyModifiers::CONTROL); }

fn type_text(state: &mut Snack, view: &mut View, text: &str) {
    for c in text.chars() { key(state, view, KeyCode::Char(c)); }
}

#[test]
fn a_conversation_shows_its_messages_lists_and_composer() {
    let (state, view) = connected(&["hello there", "see https://example.org/x"]);
    let grid = grid(&view, &state);
    let text = grid.join("\n");
    for part in ["ROOMS", "DIRECT MESSAGES", "alice hello there", "https://example.org/x", "Type a message…", "me@example.org"] {
        assert!(text.contains(part), "{part} in\n{text}");
    }
    assert!(!text.contains("from bob"));
}

#[test]
fn hostile_text_cannot_leave_its_place() {
    let (mut state, view) = connected(&["\u{9b}2J\u{1b}]0;owned\u{7}\u{202e}evil"]);
    state.chats[1].title = "\u{1b}[31mbob\r".into();
    // `grid` fails on any sequence other than Snack's own.
    assert!(shows(&view, &state, "evil"));
}

#[test]
fn every_window_size_can_be_drawn() {
    let (mut state, mut view) = connected(&["日本語 and some more text to wrap", "b"]);
    for draft in ["", "a draft that is long enough to wrap several times in here"] {
        send(&mut state, &mut view, Event::Paste(draft.into()));
        for columns in (1..110).step_by(3) {
            for rows in 1..12 {
                view.resize(columns, rows);
                let (screen, cursor) = view.screen(&state);
                assert_eq!(screen.len(), rows as usize);
                assert!(cursor.is_none_or(|(x, y)| x < columns as usize && y < rows as usize), "{columns}x{rows} {cursor:?}");
            }
        }
    }
}

#[test]
fn typing_edits_the_draft_by_wrapped_rows() {
    let (mut state, mut view) = connected(&["hi"]);
    type_text(&mut state, &mut view, "one two");
    control(&mut state, &mut view, 'w');
    press(&mut state, &mut view, KeyCode::Enter, KeyModifiers::ALT);
    type_text(&mut state, &mut view, "åäö");
    assert_eq!(state.message_input.text(), "one \nåäö");
    key(&mut state, &mut view, KeyCode::Up);
    type_text(&mut state, &mut view, "X");
    key(&mut state, &mut view, KeyCode::Down);
    key(&mut state, &mut view, KeyCode::Home);
    type_text(&mut state, &mut view, "Y");
    assert_eq!(state.message_input.text(), "oneX \nYåäö");
    control(&mut state, &mut view, 'e');
    control(&mut state, &mut view, 'u');
    assert_eq!(state.message_input.text(), "oneX \n");
    control(&mut state, &mut view, 'z');
    assert_eq!(state.message_input.text(), "oneX \nYåäö");
}

#[test]
fn the_caret_moves_through_a_long_wrapped_line() {
    let (mut state, mut view) = connected(&["hi"]);
    let draft = "word ".repeat(40);
    send(&mut state, &mut view, Event::Paste(draft.clone()));
    let rows = composer_rows(&draft, view.composer_columns(&state));
    assert!(rows.len() > 2);
    let row = |state: &Snack| caret_row(&rows, 0, state.message_input.cursor().position.column);
    for expected in (0..rows.len() - 1).rev() {
        key(&mut state, &mut view, KeyCode::Up);
        assert_eq!(row(&state), expected);
    }
    for expected in 1..rows.len() {
        key(&mut state, &mut view, KeyCode::Down);
        assert_eq!(row(&state), expected);
    }
}

#[test]
fn scrolling_back_detaches_and_escape_returns_to_the_newest() {
    let bodies: Vec<String> = (0..100).map(|index| format!("message {index}.")).collect();
    let (mut state, mut view) = connected(&bodies.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(shows(&view, &state, "message 99."));
    key(&mut state, &mut view, KeyCode::PageUp);
    assert!(!shows(&view, &state, "message 99.") && !state.chats[0].anchored_bottom);
    for _ in 0..20 { key(&mut state, &mut view, KeyCode::PageUp); }
    assert!(shows(&view, &state, "message 0."));
    // Everything fits now, so this is the end of the conversation again.
    send(&mut state, &mut view, Event::Resize(100, 200));
    assert!(state.chats[0].anchored_bottom && view.scroll == 0);
    send(&mut state, &mut view, Event::Resize(100, 24));
    key(&mut state, &mut view, KeyCode::PageUp);
    key(&mut state, &mut view, KeyCode::Esc);
    assert!(state.chats[0].anchored_bottom && shows(&view, &state, "message 99."));
}

#[test]
fn searching_scrolls_to_the_hit() {
    let bodies: Vec<String> = (0..100).map(|index| format!("message {index}.")).collect();
    let (mut state, mut view) = connected(&[]);
    let history = crate::storage::history::History::open_in_memory();
    for body in &bodies { history.insert("alice@example.org", "alice", body, chrono::Utc::now(), false, None).unwrap(); }
    state.history = Some(history);
    key(&mut state, &mut view, KeyCode::PageDown);
    control(&mut state, &mut view, 'f');
    type_text(&mut state, &mut view, "message 20.");
    assert_eq!(state.find.as_ref().unwrap().query, "message 20.");
    assert_eq!(state.find.as_ref().unwrap().matches.len(), 1);
    assert!(shows(&view, &state, "message 20.") && shows(&view, &state, "1/1") && !shows(&view, &state, "message 99."));
    assert!(state.find.as_ref().unwrap().pending_scroll.is_none());
    key(&mut state, &mut view, KeyCode::Esc);
    assert!(state.find.is_none());
    key(&mut state, &mut view, KeyCode::Esc);
    assert!(shows(&view, &state, "message 99."));
}

#[test]
fn messages_can_be_browsed_selected_and_quoted() {
    let (mut state, mut view) = connected(&["first", "second", "third"]);
    press(&mut state, &mut view, KeyCode::Up, KeyModifiers::CONTROL);
    assert_eq!(view.mark, Some(3));
    key(&mut state, &mut view, KeyCode::Up);
    key(&mut state, &mut view, KeyCode::Char(' '));
    assert!(state.selected_msgs.contains(&2) && shows(&view, &state, "✓"));
    let messages = view.input(&mut state, Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)));
    assert!(matches!(messages[..], [Message::CopySelection]));
    press(&mut state, &mut view, KeyCode::Up, KeyModifiers::CONTROL);
    key(&mut state, &mut view, KeyCode::Char('r'));
    assert_eq!(state.message_input.text().trim_end(), "> third");
    assert_eq!(focus(&state, &view), Focus::Composer);
}

#[test]
fn actions_are_found_by_name() {
    let (mut state, mut view) = connected(&["hi"]);
    type_text(&mut state, &mut view, "draft");
    control(&mut state, &mut view, 'k');
    type_text(&mut state, &mut view, "go BOB");
    assert_eq!(view.palette.as_ref().unwrap().matches().len(), 1);
    key(&mut state, &mut view, KeyCode::Enter);
    assert!(state.active == Some(Selection::Chat(1)) && shows(&view, &state, "from bob"));
    press(&mut state, &mut view, KeyCode::Up, KeyModifiers::ALT);
    assert!(state.active == Some(Selection::Chat(0)));
    assert_eq!(state.message_input.text(), "draft");
}

#[test]
fn the_login_form_hides_the_password() {
    let mut state = Snack::test_state();
    state.terminal = true;
    let mut view = View::new(&state, (80, 24));
    type_text(&mut state, &mut view, "me@example.org");
    key(&mut state, &mut view, KeyCode::Enter);
    send(&mut state, &mut view, Event::Paste("sécret\n".into()));
    key(&mut state, &mut view, KeyCode::Backspace);
    assert_eq!((state.jid_input.as_str(), state.password_input.as_str()), ("me@example.org", "sécre"));
    assert!(shows(&view, &state, "Password: ••••• ") && !shows(&view, &state, "cre"));
}

#[test]
fn a_failed_close_asks_what_to_do() {
    let (mut state, mut view) = connected(&["hi"]);
    state.pending_close = Some(crate::app::PendingClose { window: view.window, token: crate::uuid::Uuid::new_v4(), draining: false, discard: false });
    assert!(view.follow(&state).is_empty());
    assert!(shows(&view, &state, "Close without saving"));
    key(&mut state, &mut view, KeyCode::Down);
    key(&mut state, &mut view, KeyCode::Enter);
    assert!(state.pending_close.is_none() && view.palette.is_none());
}

#[test]
fn links_are_not_fetched_for_previews() {
    let (mut state, mut view) = connected(&["https://example.org/a.png"]);
    key(&mut state, &mut view, KeyCode::Char('x'));
    assert!(state.previews.is_empty() && state.body_editors.is_empty());
}

/// The rows with their styling, without the cursor movements.
fn styled(view: &View, state: &Snack) -> String { view.screen(state).0.join("\n") }

fn in_style(style: Style, text: &str) -> String {
    let mut out = String::new();
    style.write(text, &mut out);
    out
}

#[test]
fn what_is_highlighted_stands_out() {
    let (mut state, view) = connected(&["one Needle, two needles", "hello ME: look", "plain"]);
    // Searching picks out the words in any case.
    state.find = Some(crate::app::FindState {
        query: "needle".into(),
        matches: vec![crate::app::FindMatch { conversation: "alice@example.org".into(), id: 1, received: chrono::Utc::now() }],
        ..Default::default()
    });
    let screen = styled(&view, &state);
    assert_eq!((screen.matches("48;5;10mNeedle\u{1b}").count(), screen.matches("48;5;10mneedle\u{1b}").count()), (1, 1), "{screen:?}");
    state.find = None;
    // One's own name.
    assert!(styled(&view, &state).contains("48;5;11mME\u{1b}"));
    // Only the name: not what follows it, here or at the end of a row.
    state.chats[0].messages.truncate(2);
    if let Entry::Chat { body, .. } = &mut state.chats[0].messages[1] { *body = "hello me".into(); }
    assert!(styled(&view, &state).contains("48;5;11mme\u{1b}[0m  "));
    let (mut state, mut view) = connected(&["one", "two", "plain"]);
    // The browsed message is one bar, without other colors inside.
    press(&mut state, &mut view, KeyCode::Up, KeyModifiers::CONTROL);
    assert!(styled(&view, &state).contains(&in_style(current(), "plain")));
    key(&mut state, &mut view, KeyCode::Char(' '));
    key(&mut state, &mut view, KeyCode::Up);
    assert!(styled(&view, &state).contains("48;5;8mplain\u{1b}"));
}

#[test]
fn images_show_below_their_message_and_full_size() {
    let url = "https://example.org/a.png";
    let (mut state, mut view) = connected(&[url, "after"]);
    let file = std::env::temp_dir().join(format!("snack-tui-{}.png", crate::uuid::Uuid::new_v4()));
    ::image::RgbImage::from_pixel(200, 100, ::image::Rgb([1, 2, 3])).save(&file).unwrap();
    let preview = crate::media::Preview::Ready { path: file.clone().into(), thumb: file.clone().into(), width: 200, height: 100, frames: None };
    let before = view.measure(&state).0;
    // Known already, so nothing is fetched.
    state.previews.insert(url.into(), preview);
    state.images = true;
    // Fitted into what is left beside the name.
    let columns = grid(&view, &state).iter().map(|row| row.matches('▀').count()).max().unwrap();
    let rows = grid(&view, &state).iter().filter(|row| row.contains('▀')).count();
    assert_eq!((columns, rows, view.measure(&state).0 - before), (60, 15, 15));
    assert!(shows(&view, &state, "after"));
    press(&mut state, &mut view, KeyCode::Up, KeyModifiers::CONTROL);
    key(&mut state, &mut view, KeyCode::Char('v'));
    assert!(view.viewing.is_none() && view.notice.is_some());
    key(&mut state, &mut view, KeyCode::Up);
    key(&mut state, &mut view, KeyCode::Char('v'));
    assert!(view.viewing == Some(0) && !shows(&view, &state, "after"));
    let columns = grid(&view, &state).iter().map(|row| row.matches('▀').count()).max().unwrap();
    // As large as 23 rows allow, over the whole window.
    assert_eq!(columns, 92);
    assert!(!shows(&view, &state, "ROOMS"));
    for size in [(1, 1), (3, 2), (46, 5), (200, 60)] {
        send(&mut state, &mut view, Event::Resize(size.0, size.1));
        view.screen(&state);
    }
    key(&mut state, &mut view, KeyCode::Esc);
    assert!(view.viewing.is_none() && view.mark.is_some());
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn up_brings_back_earlier_messages() {
    let (mut state, mut view) = connected(&["one", "theirs", "two\nlines", "two\nlines"]);
    for (index, message) in state.chats[0].messages.iter_mut().enumerate() {
        if let Entry::Chat { from, .. } = message && index != 1 { *from = "me".into(); }
    }
    let text = |state: &Snack| state.message_input.text().trim_end().to_string();
    type_text(&mut state, &mut view, "draft");
    key(&mut state, &mut view, KeyCode::Up);
    assert_eq!(text(&state), "two\nlines");
    // First through the lines of the message, then to the one before.
    key(&mut state, &mut view, KeyCode::Up);
    assert_eq!(text(&state), "two\nlines");
    key(&mut state, &mut view, KeyCode::Up);
    assert_eq!(text(&state), "one");
    key(&mut state, &mut view, KeyCode::Up);
    assert_eq!(text(&state), "one");
    key(&mut state, &mut view, KeyCode::Down);
    assert_eq!(text(&state), "two\nlines");
    key(&mut state, &mut view, KeyCode::Down);
    assert_eq!(text(&state), "draft");
    key(&mut state, &mut view, KeyCode::Down);
    assert_eq!(text(&state), "draft");
    // A changed message is a draft.
    key(&mut state, &mut view, KeyCode::Up);
    type_text(&mut state, &mut view, "!");
    key(&mut state, &mut view, KeyCode::Up);
    key(&mut state, &mut view, KeyCode::Up);
    assert_eq!(text(&state), "two\nlines");
    key(&mut state, &mut view, KeyCode::Down);
    assert_eq!(text(&state), "two\nlines!");
}

#[test]
fn the_wheel_scrolls_and_leaves_the_draft_alone() {
    let bodies: Vec<String> = (0..100).map(|index| format!("message {index}.")).collect();
    let (mut state, mut view) = connected(&bodies.iter().map(String::as_str).collect::<Vec<_>>());
    type_text(&mut state, &mut view, "draft");
    send(&mut state, &mut view, Event::Wheel { up: true });
    assert!(view.scroll == 3 && !shows(&view, &state, "message 99.") && !state.chats[0].anchored_bottom);
    for _ in 0..2 { send(&mut state, &mut view, Event::Wheel { up: false }); }
    assert!(view.scroll == 0 && shows(&view, &state, "message 99.") && state.chats[0].anchored_bottom);
    assert_eq!(state.message_input.text().trim_end(), "draft");
    control(&mut state, &mut view, 'k');
    send(&mut state, &mut view, Event::Wheel { up: false });
    assert!(view.palette.as_ref().unwrap().index == 1 && view.scroll == 0);
}

/// Presses and releases on the first place that shows `text`.
fn click(state: &mut Snack, view: &mut View, text: &str) {
    let (column, row) = place(view, state, text);
    send(state, view, Event::Press { column, row });
    send(state, view, Event::Release { column, row });
}

fn place(view: &mut View, state: &Snack, text: &str) -> (usize, usize) {
    // What `draw` keeps.
    view.targets = view.compose(state).1;
    let grid = grid(view, state);
    let row = grid.iter().position(|row| row.contains(text)).unwrap_or_else(|| panic!("{text} in\n{}", grid.join("\n")));
    (width(&grid[row][..grid[row].find(text).unwrap()]), row)
}

fn drag(state: &mut Snack, view: &mut View, from: &str, to: &str) -> Vec<Message> {
    let ((column, row), (last_column, last_row)) = (place(view, state, from), place(view, state, to));
    send(state, view, Event::Press { column, row });
    send(state, view, Event::Drag { column: last_column, row: last_row });
    view.input(state, Event::Release { column: last_column, row: last_row })
}

fn in_room() -> (Snack, View) {
    let (mut state, view) = connected(&["hello"]);
    let user = |name: &str, jid: Option<&str>| crate::room::user::User { jid: jid.map(Into::into), name: name.into(), show: None, status: None };
    let messages = chat("", &["good morning"]).messages;
    state.rooms = vec![crate::room::Room {
        jid: "den@rooms.example.org".into(), title: "den".into(), topic: "a topic".into(), privacy: Default::default(), own_nick: "me".into(),
        users: vec![user("me", Some("me@example.org")), user("alice", Some("carol@example.org")), user("ghost", None)],
        messages, parked_messages: Vec::new(), unread: false, read_marker: None, read_boundary: None, history_markers: Vec::new(),
        oldest_loaded_id: None, local_cursor: None, has_older: false, at_live_tail: true, anchored_bottom: true,
        mam_in_flight: false, mam_exhausted: true, mam_cursor: None,
    }];
    state.active = Some(Selection::Room(0));
    (state, view)
}

#[test]
fn clicks_switch_conversations_and_message_people() {
    let (mut state, mut view) = in_room();
    click(&mut state, &mut view, " bob");
    assert!(state.active == Some(Selection::Chat(1)));
    click(&mut state, &mut view, "#den");
    assert!(state.active == Some(Selection::Room(0)));
    // Without a known address there is nobody to write to.
    click(&mut state, &mut view, "ghost");
    assert!(state.active == Some(Selection::Room(0)) && view.notice.as_ref().unwrap().contains("ghost"));
    // The name beside a message, which is from "alice".
    click(&mut state, &mut view, "alice good");
    let Some(Selection::Chat(index)) = state.active else { panic!("no chat") };
    assert_eq!(state.chats[index].jid, "carol@example.org");
}

#[test]
fn side_lists_open_and_close_by_click() {
    let (mut state, mut view) = in_room();
    click(&mut state, &mut view, "[«]");
    assert!(!shows(&view, &state, "ROOMS") && shows(&view, &state, "MEMBERS"));
    click(&mut state, &mut view, "[»] #den");
    assert!(shows(&view, &state, "ROOMS"));
    let (column, row) = place(&mut view, &state, "[»]");
    assert!(column > 60);
    send(&mut state, &mut view, Event::Press { column, row });
    send(&mut state, &mut view, Event::Release { column, row });
    assert!(!shows(&view, &state, "MEMBERS"));
    // Where no list fits, nothing changes but the notice.
    send(&mut state, &mut view, Event::Resize(50, 24));
    click(&mut state, &mut view, "[«]");
    assert!(state.saved_config.members_collapsed && view.notice.is_some());
}

#[test]
fn the_action_list_and_composer_take_clicks() {
    let (mut state, mut view) = connected(&["hi"]);
    type_text(&mut state, &mut view, "hello wörld");
    click(&mut state, &mut view, "rld");
    type_text(&mut state, &mut view, "X");
    assert_eq!(state.message_input.text().trim_end(), "hello wöXrld");
    click(&mut state, &mut view, "Ctrl-K actions");
    click(&mut state, &mut view, "Go to bob");
    assert!(state.active == Some(Selection::Chat(1)) && view.palette.is_none());
}

#[test]
fn dragging_copies_text_or_whole_messages() {
    let (mut state, mut view) = connected(&["one twö three\nnext line", "https://example.org/x", "last"]);
    assert!(drag(&mut state, &mut view, "twö", "ree").is_empty());
    assert_eq!(view.clipboard.take().as_deref(), Some("twö thr"));
    assert!(styled(&view, &state).contains(&in_style(current(), "twö thr")));
    // Backward, over a line break.
    drag(&mut state, &mut view, "xt line", "three");
    assert_eq!(view.clipboard.take().as_deref(), Some("three\nnex"));
    // Ctrl-C copies again and does not quit.
    let messages = view.input(&mut state, Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)));
    assert!(messages.is_empty() && view.clipboard.take().is_some() && view.selected.is_none());
    // Dragging over a link selects it; clicking opens it.
    drag(&mut state, &mut view, "https", "org/x");
    assert_eq!(view.clipboard.take().as_deref(), Some("https://example.o"));
    let (column, row) = place(&mut view, &state, "example.org/x");
    send(&mut state, &mut view, Event::Press { column, row });
    assert!(matches!(&view.input(&mut state, Event::Release { column, row })[..], [Message::OpenUrl(url)] if url == "https://example.org/x"));
    // Several messages are copied whole.
    let messages = drag(&mut state, &mut view, "example.org/x", "last");
    assert!(matches!(messages[..], [Message::SelectMessage { id: 2 }, Message::SelectMessage { id: 3 }, Message::CopySelection]));
    // A double click takes the message.
    click(&mut state, &mut view, "next line");
    assert!(view.clipboard.is_none());
    click(&mut state, &mut view, "next line");
    assert_eq!(view.clipboard.take().as_deref(), Some("one twö three\nnext line"));
}

#[test]
fn clicking_an_image_fills_the_window() {
    let url = "https://example.org/a.png";
    let (mut state, mut view) = connected(&[url]);
    let file = std::env::temp_dir().join(format!("snack-tui-{}.png", crate::uuid::Uuid::new_v4()));
    ::image::RgbImage::from_pixel(200, 100, ::image::Rgb([1, 2, 3])).save(&file).unwrap();
    state.previews.insert(url.into(), crate::media::Preview::Ready { path: file.clone().into(), thumb: file.clone().into(), width: 200, height: 100, frames: None });
    state.images = true;
    click(&mut state, &mut view, "▀");
    assert!(view.viewing == Some(0) && !shows(&view, &state, "ROOMS"));
    click(&mut state, &mut view, "▀");
    assert!(view.viewing.is_none() && view.mark.is_none() && shows(&view, &state, "ROOMS"));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_wrong_password_is_cleared_and_asked_for_again() {
    use crate::xmpp::XmppEvent;
    for wrong in [true, false] {
        let mut state = Snack::test_state();
        state.terminal = true;
        let mut view = View::new(&state, (80, 24));
        (state.jid_input, state.password_input) = ("me@example.org".into(), "secret".into());
        // Connected from another field, e.g. with a click.
        view.login_field = 2;
        state.state = AppState::Connecting;
        view.follow(&state);
        if wrong { let _ = state.update(Message::XmppEvent(XmppEvent::PasswordRejected)); }
        let _ = state.update(Message::XmppEvent(XmppEvent::Disconnected("the reason".into())));
        view.follow(&state);
        assert!(state.state == AppState::Login && shows(&view, &state, "the reason"));
        assert_eq!(state.jid_input, "me@example.org");
        if wrong {
            type_text(&mut state, &mut view, "again");
            assert_eq!(state.password_input, "again");
        } else {
            // A network problem says nothing about the password.
            assert_eq!((state.password_input.as_str(), view.login_field), ("secret", 2));
        }
    }
}

#[test]
fn direct_conversations_close_by_click_or_from_the_top_of_the_list() {
    let (mut state, mut view) = in_room();
    assert!(!shows(&view, &state, "[x]"), "a room is not left by a click");
    click(&mut state, &mut view, " bob");
    let chats = state.chats.len();
    // The button stays in view beside a long name.
    let title = std::mem::replace(&mut state.chats[1].title, "b".repeat(200));
    assert!(shows(&view, &state, "b [x]"));
    state.chats[1].title = title;
    let (column, row) = place(&mut view, &state, "[x]");
    for _ in 0..2 {
        // A second click before the screen is drawn again closes nothing more.
        send(&mut state, &mut view, Event::Press { column, row });
        send(&mut state, &mut view, Event::Release { column, row });
    }
    assert_eq!(state.chats.len(), chats - 1);
    assert!(state.chats.iter().all(|chat| chat.title != "bob"));
    let Some(Selection::Chat(index)) = state.active else { panic!("no chat") };
    let title = state.chats[index].title.clone();
    assert_eq!(Palette::actions(&state).matches()[0].label, format!("Close {title}"));
    control(&mut state, &mut view, 'k');
    key(&mut state, &mut view, KeyCode::Enter);
    assert_eq!(state.chats.len(), chats - 2);
}
