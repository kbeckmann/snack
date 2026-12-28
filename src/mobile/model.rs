//! What the app shows, worked out from the engine's state. Both phone systems
//! need the same answers, so grouping, dividers, marks, colors and texts are
//! decided here and the app only draws them.
use crate::app::{ AppState, RoomConnection, Selection, Snack };
use crate::labels;
use crate::media::Preview;
use crate::room::backlog::MAX_LOADED;
use crate::room::message::{ mentions_cached, sender_label, Message };
use crate::storage::history::DirectChat;

use super::json::{ object, Value };

/// Messages of one sender closer together than this share a header.
const GROUP: i64 = 7 * 60 * 1000;

fn bare(jid: &str) -> &str { jid.split('/').next().unwrap_or(jid) }
fn local(jid: &str) -> &str { jid.split('@').next().unwrap_or(jid) }

/// A button: its title and the action to send back, unchanged, when pressed.
fn button(title: &str, action: Value) -> Value { object! { "title": title, "action": action } }

fn act(name: &str) -> Value { object! { "a": name } }

fn notice(id: String, text: &str, danger: bool, buttons: Vec<Value>) -> Value {
    object! { "id": id, "text": text, "danger": danger, "buttons": buttons }
}

/// The login state, the connection, and everything that needs attention.
pub fn session(state: &Snack) -> Value {
    let phase = if state.session_is_draining() { "closing" } else {
        match state.state { AppState::Login => "login", AppState::Connecting => "connecting", AppState::Connected => "connected" }
    };
    let jid = state.own_jid().map(bare).unwrap_or_default();
    object! {
        "phase": phase,
        "jid": jid,
        "name": local(jid),
        "initials": labels::initials(local(jid)),
        "color": labels::avatar_color(jid),
        "reconnecting": state.reconnecting,
        "login": login(state),
        "join": object! { "joining": state.joining_room.is_some(), "error": state.join_error.as_ref() },
        "notices": notices(state),
    }
}

fn login(state: &Snack) -> Value {
    let config = &state.saved_config;
    let cleanup = !config.pending_credential_removals.is_empty();
    let saved = config.jid.as_deref().filter(|jid| !config.pending_credential_removals.iter().any(|pending| pending == jid));
    let mut messages = Vec::new();
    let mut buttons = Vec::new();
    if let Some(error) = &config.load_error {
        messages.push(error.clone());
        messages.push("Your existing settings have been kept. Try to load them again, or back them up and start with new settings.".into());
        buttons.push(button("Retry loading settings", act("retry_config")));
        buttons.push(button("Back up settings and start fresh", act("recover_config")));
    }
    messages.extend(state.config_notice.clone());
    if state.credential_error.is_some() || cleanup {
        messages.push(state.credential_error.clone().unwrap_or_else(|| "Saved password cleanup is pending.".into()));
        if cleanup { buttons.push(button("Retry password cleanup", act("retry_cleanup"))); }
    }
    messages.extend(state.saved_login_error.clone());
    if saved.is_some() && state.state == AppState::Login && state.saved_login_unlock.is_none() && config.load_error.is_none() {
        buttons.push(button(if state.saved_login_error.is_some() { "Retry saved login" } else { "Use saved login" }, act("saved_login")));
    }
    object! {
        "jid": &state.jid_input,
        "remember": state.remember_me,
        "blocked": config.load_error.is_some(),
        "unlocking": state.saved_login_unlock.is_some(),
        "saved": saved.is_some(),
        "error": state.connect_error.as_ref(),
        // The engine forgets a password that the server refused.
        "retype": state.connect_error.is_some() && state.password_input.is_empty(),
        "messages": messages.into_iter().map(Value::from).collect::<Vec<_>>(),
        "buttons": buttons,
    }
}

fn notices(state: &Snack) -> Vec<Value> {
    let mut notices = Vec::new();
    if state.state != AppState::Connected { return notices; }
    if state.reconnecting {
        notices.push(notice("reconnecting".into(), "Reconnecting… Messages you send now are delivered later.", false,
            vec![button("Reconnect now", act("reconnect"))]));
    }
    if let Some(error) = &state.settings_save_error {
        notices.push(notice("settings".into(), error, true, vec![button("Retry saving", act("save"))]));
    }
    if let Some(error) = &state.credential_error {
        notices.push(notice("cleanup".into(), error, true, vec![button("Retry password cleanup", act("retry_cleanup"))]));
    }
    let active = match state.active { Some(Selection::Room(index)) => state.rooms.get(index), _ => None };
    if let Some(room) = active && !state.reconnecting && matches!(state.room_connections.get(&room.jid), Some(RoomConnection::Joining)) {
        notices.push(notice(format!("joining {}", room.jid),
            &format!("Joining {}… Messages will remain queued until entry is confirmed.", room.title), false, Vec::new()));
    }
    let mut failures: Vec<_> = state.room_connections.iter()
        .filter_map(|(jid, connection)| match connection { RoomConnection::Failed(reason) => Some((jid, reason)), _ => None }).collect();
    // The room on screen matters most; the sidebar shows the others too.
    failures.sort_by_key(|(jid, _)| active.is_none_or(|room| room.jid != **jid));
    if let Some((jid, reason)) = failures.first() {
        let others = match failures.len() - 1 {
            0 => String::new(),
            1 => " 1 other room also failed.".into(),
            others => format!(" {others} other rooms also failed."),
        };
        let mut buttons = if state.reconnecting { Vec::new() } else { vec![button("Retry join", object! { "a": "retry_join", "jid": *jid })] };
        if state.unopened_room_jids().contains(&jid.as_str()) { buttons.push(button("Remove room", object! { "a": "close", "jid": *jid })); }
        notices.push(notice(format!("room {jid}"), &format!("Could not join {jid}: {reason} Messages will remain queued.{others}"), true, buttons));
    }
    if let Some(error) = &state.send_error {
        let buttons = if ::xmpp::validate_message_text(&state.message_input.text()).is_ok() { Vec::new() }
            else { vec![button("Remove control characters", act("clean"))] };
        notices.push(notice("draft".into(), error, true, buttons));
    }
    let account = state.connected_jid.as_deref().map(bare);
    if let Some(send) = state.rejected_sends.iter().find(|send| send.account.as_deref() == account) {
        let token = send.token.to_string();
        notices.push(notice(format!("rejected {token}"), &format!("Could not send to {}: {}", send.conversation, send.reason), true, vec![
            button("Copy message", object! { "a": "copy_rejected", "token": &token }),
            button("Discard", object! { "a": "discard_rejected", "token": &token }),
        ]));
    }
    if state.has_unsaved_message_updates() {
        notices.push(notice("unsaved".into(), "Some message updates have not been saved. Keep Snack open while it retries.", true, Vec::new()));
    } else if !state.outbox_replay_pending.is_empty() && !state.reconnecting
        && !state.room_connections.values().any(|connection| matches!(connection, RoomConnection::Joining)) {
        notices.push(notice("queue".into(), "Queued messages cannot be loaded yet. Snack will retry automatically.", true, Vec::new()));
    }
    notices
}

/// The conversation list, in groups with titles.
pub fn sidebar(state: &Snack) -> Value {
    let row = |jid: &str, title: &str, kind: &str, unread: bool, active: bool| -> Vec<(std::borrow::Cow<'static, str>, Value)> {
        match object! {
            "jid": jid, "title": title, "kind": kind, "unread": unread, "active": active,
            "initials": labels::initials(title), "color": labels::avatar_color(jid),
        } { Value::Object(fields) => fields, _ => unreachable!() }
    };
    let mut groups = Vec::new();
    // Rooms by server when there is more than one.
    let mut servers: Vec<(&str, Vec<Value>)> = Vec::new();
    for (index, room) in state.rooms.iter().enumerate() {
        let server = room.jid.split('@').nth(1).unwrap_or(&room.jid);
        let item = Value::Object(row(&room.jid, &room.title, "room", room.unread, state.active == Some(Selection::Room(index))));
        match servers.iter_mut().find(|(name, _)| *name == server) {
            Some((_, items)) => items.push(item),
            None => servers.push((server, vec![item])),
        }
    }
    let many = servers.len() > 1;
    if servers.is_empty() { servers.push(("", Vec::new())); }
    for (index, (server, mut items)) in servers.into_iter().enumerate() {
        if index == 0 {
            for jid in state.unopened_room_jids() {
                let connection = state.room_connections.get(jid);
                let failed = matches!(connection, Some(RoomConnection::Failed(_)));
                let detail = match connection {
                    Some(RoomConnection::Failed(_)) => "Could not join",
                    _ if state.reconnecting => "Reconnecting…",
                    Some(RoomConnection::Joining) => "Joining…",
                    _ => "Waiting for connection…",
                };
                let mut fields = row(jid, local(jid), "pending", false, false);
                fields.push(("detail".into(), detail.into()));
                fields.push(("failed".into(), failed.into()));
                items.push(Value::Object(fields));
            }
        }
        let title = if many { format!("Rooms · {server}") } else { "Rooms".into() };
        groups.push(object! { "id": format!("rooms {server}"), "title": title, "kind": "rooms", "rows": items });
    }
    let chats: Vec<Value> = state.chats.iter().enumerate().map(|(index, chat)|
        Value::Object(row(&chat.jid, &chat.title, "chat", chat.unread, state.active == Some(Selection::Chat(index))))).collect();
    groups.push(object! { "id": "chats", "title": "Direct messages", "kind": "chats", "rows": chats });
    if !state.earlier_chats.is_empty() {
        let earlier: Vec<Value> = state.earlier_chats.iter().map(|DirectChat { conversation, title, last_activity, .. }| {
            let mut fields = row(conversation, title, "earlier", false, false);
            fields.push(("time".into(), last_activity.map(|at| at.timestamp_millis()).into()));
            Value::Object(fields)
        }).collect();
        groups.push(object! { "id": "earlier", "title": format!("Earlier ({})", earlier.len()), "kind": "earlier", "rows": earlier });
    }
    let unread = state.rooms.iter().filter(|room| room.unread).count() + state.chats.iter().filter(|chat| chat.unread).count();
    let server = state.own_jid().and_then(|jid| bare(jid).split('@').nth(1)).unwrap_or("Snack");
    object! { "server": server, "groups": groups, "unread": unread }
}

/// The open conversation's header, or what to say when none is open.
pub fn conversation(state: &Snack, view: u64) -> Value {
    match state.active {
        Some(Selection::Room(index)) => {
            let room = &state.rooms[index];
            object! {
                "view": view, "jid": &room.jid, "kind": "room", "title": &room.title, "detail": room.topic.trim(),
                "notices": labels::privacy_notices(room.privacy).into_iter().map(Value::from).collect::<Vec<_>>(),
                "initials": labels::initials(&room.title), "color": labels::avatar_color(&room.jid),
                "placeholder": format!("Message #{}", room.title), "members": room.users.len(),
            }
        }
        Some(Selection::Chat(index)) => {
            let chat = &state.chats[index];
            object! {
                "view": view, "jid": &chat.jid, "kind": "chat", "title": &chat.title, "detail": &chat.jid, "notices": Vec::<Value>::new(),
                "initials": labels::initials(&chat.title), "color": labels::avatar_color(&chat.jid),
                "placeholder": format!("Message {}", chat.title), "members": 0usize,
            }
        }
        None => {
            let connections = || state.room_connections.values();
            let joining = connections().any(|connection| matches!(connection, RoomConnection::Joining));
            let (title, detail) = if state.unopened_room_jids().is_empty() {
                ("No conversation open", "Join a room to start talking.")
            } else if state.reconnecting { ("Reconnecting to your rooms…", "Your rooms will open when entry is confirmed.") }
            else if joining { ("Joining your rooms…", "Your rooms will open when entry is confirmed.") }
            else if connections().any(|connection| matches!(connection, RoomConnection::Failed(_))) {
                ("Your rooms are in the sidebar", "Use Retry join to reconnect to a room.")
            } else { ("Your rooms are in the sidebar", "Your rooms will open when the connection is ready.") };
            object! { "view": view, "kind": "none", "title": title, "detail": detail }
        }
    }
}

/// Who is in the open room.
pub fn members(state: &Snack, view: u64) -> Value {
    let Some(Selection::Room(index)) = state.active else { return object! { "view": view, "members": Vec::<Value>::new() }; };
    let room = &state.rooms[index];
    let own = state.own_jid().map(bare);
    let members: Vec<Value> = room.users.iter().map(|user| {
        let (presence, label) = match user.show.as_deref() {
            Some("away" | "xa") => ("away", Some("away")),
            Some("dnd") => ("busy", Some("busy")),
            _ => ("online", None),
        };
        let me = user.name == room.own_nick;
        let status = user.status.as_deref().map(str::trim).filter(|status| !status.is_empty()).or(label);
        object! {
            "name": &user.name, "initials": labels::initials(&user.name), "color": labels::avatar_color(&user.name),
            "presence": presence, "detail": status, "me": me,
            // Rooms can hide addresses; then no direct chat can be started.
            "jid": user.jid.as_deref().filter(|jid| !me && Some(bare(jid)) != own),
        }
    }).collect();
    object! { "view": view, "members": members }
}

/// The find bar, while it is open.
pub fn find(state: &Snack) -> Value {
    let Some(find) = &state.find else { return object! { "open": false }; };
    let count = find.matches.len();
    let result = if find.query.trim().is_empty() || find.error.is_some() { String::new() }
        else if count == 0 { "No results".into() } else { format!("{}/{count}", find.index + 1) };
    object! { "open": true, "query": &find.query, "all": find.all_scope, "result": result, "count": count, "error": find.error.as_ref() }
}

/// The transcript's rows, each encoded on its own (see `delta`).
pub fn transcript(state: &Snack) -> Vec<String> {
    let Some(backlog) = state.active_backlog() else { return Vec::new(); };
    let messages = backlog.messages();
    let (own, history_markers, room) = match state.active {
        Some(Selection::Room(index)) => (Some(state.rooms[index].own_nick.as_str()), state.rooms[index].history_markers.as_slice(), true),
        _ => (state.connected_jid.as_deref().map(local), [].as_slice(), false),
    };
    let peer = match state.active { Some(Selection::Chat(index)) => Some(state.chats[index].jid.as_str()), _ => None };
    let (hits, current) = match (&state.find, state.active_conv_jid()) {
        (Some(find), Some(jid)) => (
            find.matches.iter().filter(|hit| hit.conversation == jid).map(|hit| hit.id).collect(),
            find.matches.get(find.index).filter(|hit| hit.conversation == jid).map(|hit| hit.id),
        ),
        _ => (std::collections::HashSet::new(), None),
    };
    let mut rows = Vec::with_capacity(messages.len() + 16);
    let mut keys = std::collections::HashMap::<String, usize>::new();
    // Equal keys would confuse the app's list, so repeats get a number.
    let mut unique = |key: String| {
        let count = keys.entry(key.clone()).or_default();
        *count += 1;
        if *count == 1 { key } else { format!("{key}#{count}") }
    };
    // At the limit nothing more is loaded; older messages are found by search.
    if backlog.more_history() && messages.len() < MAX_LOADED { rows.push(object! { "k": "older", "t": "older" }.encode()); }
    let mut day = None;
    // The last message's sender and time, if the next one may join it.
    let mut group: Option<(&str, i64)> = None;
    for (index, message) in messages.iter().enumerate() {
        let (Message::Chat { received, .. } | Message::Event { received, .. }) = message;
        let time = received.timestamp_millis();
        let this_day = super::time::local_day(time);
        if day != Some(this_day) {
            day = Some(this_day);
            group = None;
            rows.push(object! { "k": unique(format!("day{}-{}", this_day.0, this_day.1)), "t": "day", "time": time }.encode());
        }
        let divider = if history_markers.contains(&index) { Some(("history", "reconnected — history below")) }
            else if backlog.read_marker() == Some(index) { Some(("new", "new messages")) } else { None };
        if let Some((kind, text)) = divider {
            group = None;
            rows.push(object! { "k": unique(kind.into()), "t": kind, "text": text }.encode());
        }
        match message {
            Message::Chat { id, from, body, status, .. } => {
                let me = own == Some(from.as_str()) && !from.is_empty();
                let head = !group.is_some_and(|(sender, last)| sender == from && (0..GROUP).contains(&(time - last)));
                group = Some((from, time));
                let mention = !me && own.is_some_and(|nick| mentions_cached(body, nick));
                let (links, images) = links(body, &state.previews);
                let badge = labels::send_badge(status);
                let name = sender_label(from);
                // In a direct chat the other side has the color of its address.
                let color = labels::avatar_color(if room || me { name } else { peer.unwrap_or(name) });
                rows.push(object! {
                    "k": unique(format!("m{id}")), "t": "message", "id": *id, "head": head, "from": name, "service": from.is_empty(), "me": me,
                    "initials": labels::initials(name), "color": color, "time": time, "body": body.as_str(),
                    "links": links, "images": images, "mention": mention,
                    "mentions": if mention { mention_ranges(body, own.unwrap_or_default()) } else { Vec::new() },
                    "badge": badge.map(|(label, _)| label), "failed": badge.is_some_and(|(_, failed)| failed),
                    "hit": if current == Some(*id) { 2usize } else if hits.contains(id) { 1 } else { 0 },
                }.encode());
            }
            Message::Event { kind, nick, .. } => {
                group = None;
                let text = labels::event(kind, nick);
                rows.push(object! {
                    "k": unique(format!("e{time}-{text}")), "t": "event", "time": time, "text": text.strip_prefix("* ").unwrap_or(&text),
                }.encode());
            }
        }
    }
    rows
}

/// The row of the search hit the app should show, with its search's token.
pub fn wanted_hit(state: &Snack) -> Option<(String, String)> {
    let find = state.find.as_ref()?;
    let token = find.pending_scroll?;
    Some((format!("m{}", find.matches.get(find.index)?.id), token.to_string()))
}

/// Changes whenever `transcript` may have changed, at a fraction of its cost.
pub fn transcript_stamp(state: &Snack) -> u64 {
    use std::hash::{ Hash, Hasher };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let Some(backlog) = state.active_backlog() else { return 0; };
    state.active_conv_jid().hash(&mut hasher);
    (backlog.more_history(), backlog.read_marker()).hash(&mut hasher);
    if let Some(Selection::Room(index)) = state.active {
        (&state.rooms[index].history_markers, &state.rooms[index].own_nick).hash(&mut hasher);
    }
    if let Some(find) = &state.find { (find.id, find.scroll_id, find.index, find.matches.len(), &find.query).hash(&mut hasher); }
    state.previews.values().filter(|preview| matches!(preview, Preview::Ready { .. })).count().hash(&mut hasher);
    for message in backlog.messages() {
        match message {
            Message::Chat { id, from, body, received, status } => {
                (id, from, body, received.timestamp_millis(), labels::send_badge(status)).hash(&mut hasher);
            }
            Message::Event { nick, received, kind } => (nick, received.timestamp_millis(), labels::event(kind, nick)).hash(&mut hasher),
        }
    }
    hasher.finish()
}

/// How long `text` is in UTF-16 units, which Swift and Java count in.
fn units(text: &str) -> usize { text.encode_utf16().count() }

/// Links in `body` as `[start, length]`, and the images some of them show.
fn links(body: &str, previews: &std::collections::HashMap<String, Preview>) -> (Vec<Value>, Vec<Value>) {
    let (mut links, mut images, mut at) = (Vec::new(), Vec::new(), 0);
    for (part, url) in crate::text::links::parse_urls(body) {
        let length = units(part);
        if url {
            links.push(Value::List(vec![at.into(), length.into()]));
            if let Some(Preview::Ready { path, width, height, .. }) = previews.get(part) {
                images.push(object! { "url": part, "path": path.to_string_lossy().into_owned(), "width": *width, "height": *height });
            }
        }
        at += length;
    }
    (links, images)
}

/// Where `body` names `nick`, as `[start, length]`. `mentions` decides whether
/// it does; this finds the plain spellings, to emphasize them.
fn mention_ranges(body: &str, nick: &str) -> Vec<Value> {
    let lower = |text: &str| text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect::<Vec<char>>();
    let (text, wanted) = (body.chars().collect::<Vec<char>>(), lower(nick));
    if wanted.is_empty() { return Vec::new(); }
    let word = |index: Option<usize>| index.and_then(|index| text.get(index)).is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let folded = lower(body);
    let (mut ranges, mut index, mut at) = (Vec::new(), 0, 0);
    while index < text.len() {
        if folded[index..].starts_with(&wanted) && !word(index.checked_sub(1)) && !word(Some(index + wanted.len())) {
            let length: usize = text[index..index + wanted.len()].iter().map(|c| c.len_utf16()).sum();
            ranges.push(Value::List(vec![at.into(), length.into()]));
            index += wanted.len();
            at += length;
        } else {
            at += text[index].len_utf16();
            index += 1;
        }
    }
    ranges
}
