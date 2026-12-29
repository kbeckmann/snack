use super::*;
use crate::room::{ backlog::Backlog, chat::Chat, message::{ ChatStatus, EventKind, Message as Row }, Room, user::User };

const DAY: i64 = 24 * 60 * 60 * 1000;
// Noon UTC, so that no time zone puts a few minutes on another day.
const NOON: i64 = 1_700_000_000_000 / DAY * DAY + DAY / 2;

fn chat(id: i64, from: &str, body: &str, time: i64) -> Row {
    Row::Chat { id, from: from.into(), body: body.into(), received: chrono::DateTime::from_timestamp_millis(time).unwrap(), status: ChatStatus::Confirmed }
}

fn room(jid: &str, messages: Vec<Row>) -> Room {
    Room {
        jid: jid.into(), title: jid.split('@').next().unwrap().into(), topic: "Everything about tea".into(), privacy: Default::default(),
        own_nick: "me".into(), users: vec![
            User { jid: Some("alice@example.org/phone".into()), name: "alice".into(), show: Some("away".into()), status: None },
            User { jid: Some("me@example.org/x".into()), name: "me".into(), show: None, status: None },
            User { jid: None, name: "bob".into(), show: Some("dnd".into()), status: Some("in a meeting".into()) },
        ],
        messages, parked_messages: Vec::new(), unread: false, read_marker: None, read_boundary: None, history_markers: Vec::new(),
        oldest_loaded_id: None, local_cursor: None, has_older: false, at_live_tail: true, anchored_bottom: true,
        mam_in_flight: false, mam_exhausted: true, mam_cursor: None,
    }
}

fn state(messages: Vec<Row>) -> Snack {
    let mut state = Snack::test_state();
    state.state = AppState::Connected;
    state.connected_jid = Some("me@example.org".into());
    state.rooms.push(room("tea@rooms.example.org", messages));
    state.active = Some(Selection::Room(0));
    state
}

fn rows(state: &Snack) -> Vec<Value> { model::transcript(state).iter().map(|row| Value::parse(row).unwrap()).collect() }

fn kinds(rows: &[Value]) -> Vec<String> {
    rows.iter().map(|row| match row.text("t").unwrap() {
        "message" if row.bool("head").unwrap() => format!("head {}", row.int("id").unwrap()),
        "message" => format!("more {}", row.int("id").unwrap()),
        other => other.to_owned(),
    }).collect()
}

fn ranges(value: &Value, name: &str) -> Vec<(i64, i64)> {
    let Some(Value::List(ranges)) = value.get(name) else { panic!("{name}") };
    ranges.iter().map(|range| match range {
        Value::List(range) => match range[..] { [Value::Int(start), Value::Int(length)] => (start, length), _ => panic!() },
        _ => panic!(),
    }).collect()
}

#[test]
fn messages_are_grouped_by_sender_time_day_and_dividers() {
    let minute = 60_000;
    let mut state = state(vec![
        chat(1, "alice", "a", NOON - DAY), chat(2, "alice", "b", NOON), chat(3, "alice", "c", NOON + 6 * minute),
        chat(4, "alice", "d", NOON + 13 * minute), chat(5, "bob", "e", NOON + 14 * minute), chat(6, "bob", "f", NOON + 15 * minute),
        Row::Event { kind: EventKind::Joined, nick: "carol".into(), received: chrono::DateTime::from_timestamp_millis(NOON + 15 * minute).unwrap() },
        chat(7, "bob", "g", NOON + 16 * minute),
    ]);
    assert_eq!(kinds(&rows(&state)), ["day", "head 1", "day", "head 2", "more 3", "head 4", "head 5", "more 6", "event", "head 7"]);
    state.rooms[0].set_read_marker(Some(2));
    state.rooms[0].history_markers = vec![5];
    state.rooms[0].set_has_older(true);
    let rows = rows(&state);
    assert_eq!(kinds(&rows), ["older", "day", "head 1", "day", "head 2", "new", "head 3", "head 4", "head 5", "history", "head 6", "event", "head 7"]);
    assert_eq!(rows[11].text("text"), Some("carol has joined the room"));
    let keys: std::collections::HashSet<_> = rows.iter().map(|row| row.text("k").unwrap().to_owned()).collect();
    assert_eq!(keys.len(), rows.len());
}

#[test]
fn links_and_mentions_count_in_utf16() {
    let state = state(vec![
        chat(1, "alice", "👋 me: see https://example.org/ä now, ME", NOON), chat(2, "alice", "some meat", NOON), chat(3, "me", "me", NOON),
    ]);
    let rows = rows(&state);
    assert_eq!(ranges(&rows[1], "links"), [(11, 21)]);
    assert_eq!(ranges(&rows[1], "mentions"), [(3, 2), (38, 2)]);
    assert_eq!([1, 2, 3].map(|row| rows[row].bool("mention").unwrap()), [true, false, false]);
    assert_eq!([1, 3].map(|row| rows[row].bool("me").unwrap()), [false, true]);
}

#[test]
fn images_and_delivery_marks_follow_the_state() {
    let url = "https://example.org/a.png";
    let mut state = state(vec![chat(1, "alice", url, NOON), chat(-2, "me", "hi", NOON)]);
    let before = model::transcript_stamp(&state);
    state.previews.insert(url.into(), crate::media::Preview::Pending);
    assert_eq!(model::transcript_stamp(&state), before);
    let path: Arc<std::path::Path> = std::path::Path::new("/cache/a.png").into();
    state.previews.insert(url.into(), crate::media::Preview::Ready { path: path.clone(), thumb: path, width: 30, height: 20, frames: None });
    assert_ne!(model::transcript_stamp(&state), before);
    let Row::Chat { status, .. } = &mut state.rooms[0].messages[1] else { panic!() };
    *status = ChatStatus::Failed(3);
    let rows = rows(&state);
    let Some(Value::List(images)) = rows[1].get("images") else { panic!() };
    assert_eq!((images[0].text("path"), images[0].int("width")), (Some("/cache/a.png"), Some(30)));
    assert_eq!((rows[2].text("badge"), rows[2].bool("failed")), (Some("not sent"), Some(true)));
}

#[test]
fn the_sidebar_and_members_describe_rooms_chats_and_people() {
    let mut state = state(Vec::new());
    state.rooms.push(room("coffee@other.example.org", Vec::new()));
    state.rooms[1].unread = true;
    state.saved_config.rooms = vec!["later@rooms.example.org".into()];
    state.room_connections.insert("later@rooms.example.org".into(), RoomConnectionFailed());
    let sidebar = model::sidebar(&state);
    let Some(Value::List(groups)) = sidebar.get("groups") else { panic!() };
    let titles: Vec<_> = groups.iter().map(|group| group.text("title").unwrap()).collect();
    assert_eq!(titles, ["Rooms · rooms.example.org", "Rooms · other.example.org", "Direct messages"]);
    let Some(Value::List(first)) = groups[0].get("rows") else { panic!() };
    assert_eq!((first[1].text("detail"), first[1].bool("failed")), (Some("Could not join"), Some(true)));
    assert_eq!(sidebar.int("unread"), Some(1));
    let session = model::session(&state);
    let Some(Value::List(notices)) = session.get("notices") else { panic!() };
    let Some(Value::List(buttons)) = notices[0].get("buttons") else { panic!() };
    // Every button must hold an action the engine understands.
    assert!(matches!(Action::parse(buttons[0].get("action").unwrap()), Some(Action::RetryJoin { .. })));
    assert!(matches!(Action::parse(buttons[1].get("action").unwrap()), Some(Action::Close { jid }) if jid == "later@rooms.example.org"));

    let members = model::members(&state, 4);
    let Some(Value::List(members)) = members.get("members") else { panic!() };
    let seen: Vec<_> = members.iter().map(|member| (member.text("presence").unwrap(), member.text("detail"), member.text("jid"))).collect();
    assert_eq!(seen, [("away", Some("away"), Some("alice@example.org/phone")), ("online", None, None), ("busy", Some("in a meeting"), None)]);
}

#[allow(non_snake_case)]
fn RoomConnectionFailed() -> crate::app::RoomConnection { crate::app::RoomConnection::Failed("Not allowed.".into()) }

#[test]
fn secrets_never_appear_in_events() {
    let mut state = Snack::test_state();
    state.jid_input = "me@example.org".into();
    state.password_input = "correct horse".into();
    state.pending_save_password = Some("correct horse".into());
    let text = [model::session(&state), model::sidebar(&state), model::conversation(&state, 1)].map(|value| value.encode()).concat();
    assert!(text.contains("me@example.org") && !text.contains("correct horse"));
}

#[test]
fn draft_positions_convert_both_ways() {
    let text = "a👋\nüb\n";
    for (cursor, line, column) in [(0, 0, 0), (1, 0, 1), (3, 0, 5), (4, 1, 0), (5, 1, 2), (6, 1, 3), (7, 2, 0)] {
        assert_eq!(position(text, cursor), text_editor::Position { line, column });
        assert_eq!(units_before(text, position(text, cursor)), cursor);
    }
    assert_eq!(position(text, 99), position(text, 7));
}

#[test]
fn the_jump_to_the_newest_message_is_recognized() {
    let operation = |task: iced_runtime::Task<Message>| {
        let effect = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(task::into_stream(task).unwrap().next());
        let Some(Effect::Widget(operation)) = effect else { panic!() };
        operation
    };
    assert!(scrolls_to_bottom(operation(crate::app::snap_to_bottom())));
    assert!(!scrolls_to_bottom(operation(crate::app::focus_input())));
}

// An engine without a thread or an app, to follow one action at a time.
unsafe extern "C" fn record(context: *mut std::ffi::c_void, kind: i32, data: *const u8, length: usize) {
    // SAFETY: `with_engine` passes a mutex that outlives the engine.
    let (events, text) = unsafe { (&*context.cast::<Events>(), std::slice::from_raw_parts(data, length)) };
    events.lock().unwrap().push((kind, std::str::from_utf8(text).unwrap().to_owned()));
}

type Events = std::sync::Mutex<Vec<(i32, String)>>;

fn with_engine(state: Snack, test: impl FnOnce(&mut Engine, &dyn Fn(Kind) -> Vec<Value>)) {
    // One engine per process, as in an app.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|poison| poison.into_inner());
    let events = Events::default();
    let host = Host::install(record, (&raw const events).cast_mut().cast(), "/nowhere".into(), "/nowhere".into()).unwrap();
    let (sender, _effects) = mpsc::unbounded();
    let mut engine = Engine::new(host.clone(), Runtime::new(<Executor as iced_futures::Executor>::new().unwrap(), sender), state);
    engine.state.images = false;
    engine.publish();
    test(&mut engine, &|kind| {
        let mut events = events.lock().unwrap();
        let found = events.iter().filter(|event| event.0 == kind as i32).map(|event| Value::parse(&event.1).unwrap()).collect();
        events.retain(|event| event.0 != kind as i32);
        found
    });
    drop(engine);
    host.uninstall();
}

fn draft(view: u64, seq: i64, text: &str) -> Draft { Draft { view, seq, text: text.into(), cursor: text.encode_utf16().count() } }

#[test]
fn a_room_that_could_not_be_joined_can_be_removed() {
    let mut state = state(Vec::new());
    state.room_connections.insert("typo@rooms.example.org".into(), RoomConnectionFailed());
    with_engine(state, |engine, _| {
        engine.act(Action::Close { jid: "typo@rooms.example.org".into() });
        assert!(engine.state.unopened_room_jids().is_empty());
        // The room on screen stays.
        assert_eq!((engine.state.rooms.len(), engine.state.active), (1, Some(Selection::Room(0))));
    });
}

#[test]
fn only_changes_are_published() {
    with_engine(state(vec![chat(1, "alice", "one", NOON)]), |engine, events| {
        assert_eq!(events(Kind::Transcript)[0].int("base"), Some(0));
        for kind in [Kind::Session, Kind::Sidebar, Kind::Conversation, Kind::Members, Kind::Composer, Kind::Find] { assert_eq!(events(kind).len(), 1, "{kind:?}"); }
        engine.publish();
        engine.state.rooms[0].messages.push(chat(2, "alice", "two", NOON));
        engine.publish();
        let changed = events(Kind::Transcript);
        assert_eq!((changed.len(), changed[0].int("base"), changed[0].int("revision"), changed[0].int("count")), (1, Some(1), Some(2), Some(3)));
        let Some(Value::List(segments)) = changed[0].get("segments") else { panic!() };
        assert_eq!(segments[0].encode(), "[0,2]");
        assert!(events(Kind::Sidebar).is_empty() && events(Kind::Members).is_empty());

        // Only the connection in the background, everything that changed afterwards.
        engine.act(Action::Background);
        engine.state.reconnecting = true;
        engine.state.rooms[0].messages.push(chat(3, "alice", "three", NOON));
        engine.publish();
        assert_eq!((events(Kind::Transcript).len(), events(Kind::Session).len()), (0, 1));
        engine.act(Action::Foreground { away_ms: 5 });
        engine.publish();
        assert_eq!(events(Kind::Transcript).len(), 1);
        engine.act(Action::Resync);
        engine.publish();
        let again = events(Kind::Transcript);
        assert_eq!((again[0].int("base"), again[0].int("revision")), (Some(0), Some(4)));
    });
}

#[test]
fn drafts_are_only_sent_back_when_the_engine_changed_them() {
    let mut state = state(vec![chat(1, "alice", "one\ntwo", NOON)]);
    state.chats.push(Chat {
        jid: "alice@example.org".into(), title: "alice".into(), messages: Vec::new(), parked_messages: Vec::new(), unread: false,
        read_marker: None, read_boundary: None, oldest_loaded_id: None, local_cursor: None, has_older: false, at_live_tail: true,
        anchored_bottom: true, mam_in_flight: false, mam_exhausted: true, mam_cursor: None,
    });
    with_engine(state, |engine, events| {
        let view = events(Kind::Composer)[0].int("view").unwrap() as u64;
        engine.act(Action::Compose(draft(view, 1, "al")));
        engine.publish();
        assert!(events(Kind::Composer).is_empty());
        engine.act(Action::Complete { draft: draft(view, 2, "al"), backward: false });
        engine.publish();
        let completed = events(Kind::Composer);
        assert_eq!((completed[0].text("text"), completed[0].int("seq"), completed[0].int("cursor")), (Some("alice: "), Some(2), Some(7)));
        engine.act(Action::Quote { draft: draft(view, 3, "x"), id: 1 });
        engine.publish();
        assert_eq!(events(Kind::Composer)[0].text("text"), Some("x\n> one\n> two\n"));

        // A draft stays with its conversation; late changes do not move along.
        engine.act(Action::Compose(draft(view, 4, "for the room")));
        engine.act(Action::Select { jid: "alice@example.org".into() });
        engine.act(Action::Compose(draft(view, 5, "too late")));
        engine.act(Action::Send(draft(view, 6, "too late")));
        engine.publish();
        let opened = events(Kind::Composer);
        assert_eq!((opened[0].text("text"), opened[0].int("view")), (Some(""), Some(view as i64 + 1)));
        assert!(engine.state.chats[0].messages.is_empty());
        assert_eq!(engine.state.saved_config.drafts.get("tea@rooms.example.org").map(String::as_str), Some("for the room"));
    });
}

#[test]
fn archive_pages_without_news_are_followed_by_the_next_one() {
    let mut state = state(vec![chat(1, "alice", "one", NOON)]);
    let (commands, _channel) = crate::xmpp::new_command_channel("me@chat.invalid".into(), "x".into(), false);
    state.xmpp_cmd_tx = Some(commands);
    state.history = Some(crate::storage::history::History::open_in_memory());
    state.rooms[0].mam_exhausted = false;
    with_engine(state, |engine, events| {
        let view = events(Kind::Conversation)[0].int("view").unwrap() as u64;
        engine.act(Action::Scrolled { view, bottom: true, top: true });
        assert!(engine.state.rooms[0].mam_in_flight);
        for page in 0..EMPTY_PAGES + 3 {
            engine.publish();
            engine.state.rooms[0].mam_in_flight = false;
            engine.publish();
            assert_eq!(engine.state.rooms[0].mam_in_flight, page < EMPTY_PAGES, "page {page}");
        }
    });
}

#[test]
fn a_covered_transcript_does_not_count_as_read() {
    with_engine(state(Vec::new()), |engine, _| {
        engine.act(Action::Covered { covered: true });
        assert!(!engine.state.window_focused);
        engine.act(Action::Background);
        engine.act(Action::Covered { covered: false });
        assert!(!engine.state.window_focused);
        engine.act(Action::Foreground { away_ms: 0 });
        assert!(engine.state.window_focused);
    });
}
