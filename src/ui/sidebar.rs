use iced::{ Element, Fill, Length, Padding };
use iced::widget::{ button, column, container, responsive, row, scrollable, text, Space };
use iced::widget::text::Wrapping;

use crate::{ Message, Selection, Snack };
use crate::ui::style::{ self, palette };

// One grid for the whole column. The pill lives in the left gutter; rows are
// inset by it and the right margin; icons and avatars sit in a fixed slot so
// every name starts at the same x (GUTTER + INSET + ICON + GAP = 50).
pub(crate) const WIDTH: f32 = 240.0;
const GUTTER: f32 = 8.0;
const INSET: f32 = 8.0;
const RIGHT: f32 = 8.0;
const ICON: f32 = 24.0;
const GAP: f32 = 10.0;
const ROW: f32 = 32.0;
/// A section header's height, with its padding.
const HEADER: f32 = 12. + 28. + 2.;
const NAME_X: f32 = GUTTER + INSET + ICON + GAP;
const FOOTER_AVATAR: f32 = 28.0;
const FOOTER_X: f32 = NAME_X - GAP - FOOTER_AVATAR;

const BOLD: iced::Font = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };
const SEMIBOLD: iced::Font = iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT };

/// A section header: small uppercase label, an optional "+" at the right edge.
fn header<'a>(label: &str, add: bool) -> Element<'a, Message> {
    let mut header = row![
        text(label.to_uppercase()).size(11).font(SEMIBOLD).color(palette::faint()),
        Space::new().width(Fill),
    ].align_y(iced::Alignment::Center).height(28);
    if add {
        header = header.push(button(container(text("+").size(16).line_height(1.)).center(20))
            .on_press(Message::ShowJoinPanel).padding(0).style(style::sidebar_action));
    }
    container(header).padding(Padding { top: 12., right: RIGHT, bottom: 2., left: GUTTER + INSET }).into()
}

/// A round avatar with the name's first letter, colored by the address.
fn avatar<'a>(name: &str, key: &str, size: f32) -> Element<'a, Message> {
    let initial = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let hash = key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let color = palette::AVATARS[hash as usize % palette::AVATARS.len()];
    container(text(initial).size((size * 0.5).round()).font(SEMIBOLD).line_height(1.).color(iced::Color::WHITE))
        .center(size)
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: iced::Border { radius: (size / 2.).into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// The left-edge pill: tall for the open conversation, short for unread.
fn pill<'a>(active: bool, unread: bool) -> Element<'a, Message> {
    let height = if active { 20.0 } else if unread { 8.0 } else { 0.0 };
    let bar = container(Space::new().width(4).height(height)).style(|_| container::Style {
        background: Some(palette::text().into()),
        border: iced::Border { radius: iced::border::Radius::default().top_right(2.).bottom_right(2.), ..Default::default() },
        ..Default::default()
    });
    container(bar).width(GUTTER).center_y(ROW).into()
}

/// The fixed slot icons and avatars sit in.
fn slot<'a>(icon: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(icon).center(ICON).into()
}

fn hash_icon<'a>(bright: bool) -> Element<'a, Message> {
    slot(text("#").size(17).line_height(1.).color(if bright { palette::muted() } else { palette::faint() }))
}

/// A sidebar row: gutter (with pill), then a full-width button whose
/// content is centered vertically.
fn entry<'a>(pill: Element<'a, Message>, label: impl Into<Element<'a, Message>>, active: bool, unread: bool,
    on_press: Message) -> iced::widget::Row<'a, Message> {
    let item = button(container(label).center_y(Fill).width(Fill))
        .on_press(on_press).width(Fill).height(ROW).padding([0., INSET])
        .style(style::sidebar_entry(active, unread));
    row![pill, item]
}

/// The name in a row, clipped at the right edge.
fn name<'a>(title: &'a str, unread: bool) -> Element<'a, Message> {
    let mut name = text(title).size(14).wrapping(Wrapping::None);
    if unread { name = name.font(BOLD); }
    container(name).width(Fill).clip(true).into()
}

/// A section's scrolling list; an empty one takes no room.
fn list<'a>(items: Vec<Element<'a, Message>>, id: &'static str) -> iced::widget::Scrollable<'a, Message> {
    scrollable(column(items).spacing(2).width(Fill).padding(Padding { top: 0., right: RIGHT, bottom: 0., left: 0. }))
        .id(id).style(style::scrollbars).height(Length::Shrink)
}

pub fn view(state: &Snack) -> Element<'_, Message>
{
    // The rooms list takes what it needs, up to half the column when there
    // are chats too; the chats list follows right below it.
    let sections = responsive(move |size| {
        let has_chats = !state.chats.is_empty() || !state.earlier_chats.is_empty();
        // Both headers always stay in view.
        let free = (size.height - HEADER * 2.).max(0.);
        let rooms = container(rooms(state)).max_height(if has_chats { (free * 0.5).max(ROW * 3.).min(free) } else { free });
        column![header("Rooms", true), rooms, header("Direct messages", false), chats(state)].width(Fill).into()
    });

    let content: Element<'_, Message> = container(column![sections, footer(state)].width(Fill))
        .width(Length::Fixed(WIDTH))
        .height(Fill)
        .style(style::sidebar)
        .into();
    let channel = state.xmpp_cmd_rx.clone();
    let profile = state.connected_jid.clone();
    let identity = ("sidebar", channel.clone(), profile.clone());
    let content = content.map(move |message| {
        use crate::message::SidebarAction;
        let action = match message {
            Message::SelectRoom(jid) => SidebarAction::SelectRoom(jid),
            Message::SelectChat(jid) => SidebarAction::SelectChat(jid),
            Message::ReopenChat(jid) => SidebarAction::ReopenChat(jid),
            Message::ToggleEarlierChats => SidebarAction::ToggleEarlierChats,
            Message::Disconnect => SidebarAction::Disconnect,
            Message::ForgetAutoLogin => SidebarAction::ForgetAutoLogin,
            Message::ForceReconnect => SidebarAction::ForceReconnect,
            Message::ShowJoinPanel => SidebarAction::ShowJoinPanel,
            Message::RetryCredentialRemoval => SidebarAction::RetryCredentialRemoval,
            other => return other,
        };
        Message::ScopedSidebar { channel: channel.clone(), profile: profile.clone(), action }
    });
    super::identity::instance(content, identity)
}


fn rooms(state: &Snack) -> iced::widget::Scrollable<'_, Message>
{
    let mut items: Vec<Element<'_, Message>> = Vec::new();

    // Rooms, grouped by server when there is more than one.
    let mut grouped: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, r) in state.rooms.iter().enumerate()
    {
        let server = r.jid.split('@').nth(1).unwrap_or(&r.jid);
        match grouped.iter_mut().find(|(s, _)| *s == server) {
            Some((_, list)) => list.push(i),
            None => grouped.push((server, vec![i])),
        }
    }
    let many_servers = grouped.len() > 1;
    for (server, indices) in &grouped
    {
        if many_servers {
            items.push(container(text(*server).size(11).color(palette::faint()).wrapping(Wrapping::None))
                .padding(Padding { top: 8., right: RIGHT, bottom: 2., left: NAME_X }).clip(true).into());
        }
        for &i in indices
        {
            let r = &state.rooms[i];
            let active = state.active == Some(Selection::Room(i));
            let label = row![hash_icon(active || r.unread), name(&r.title, r.unread)].spacing(GAP).align_y(iced::Alignment::Center);
            let item = entry(pill(active, r.unread), label, active, r.unread, Message::SelectRoom(r.jid.clone()));
            items.push(super::identity::instance(item.into(), ("room-entry", r.jid.clone())));
        }
    }

    let unopened = state.unopened_room_jids();
    for jid in &unopened {
        let failed = matches!(state.room_connections.get(*jid), Some(crate::app::RoomConnection::Failed(_)));
        let status = match state.room_connections.get(*jid) {
            Some(crate::app::RoomConnection::Failed(_)) => "Could not join",
            _ if state.reconnecting => "Reconnecting…",
            Some(crate::app::RoomConnection::Joining) => "Joining…",
            _ => "Waiting for connection…",
        };
        let mut lines = column![
            text(*jid).size(14).color(palette::muted()).wrapping(Wrapping::Glyph),
            text(status).size(11).color(if failed { palette::danger() } else { palette::faint() }),
        ].spacing(2).width(Fill);
        if failed {
            let mut retry = button(text("Retry join").size(11)).padding(0).style(style::sidebar_link);
            if !state.reconnecting && state.xmpp_cmd_tx.is_some() {
                retry = retry.on_press(Message::ScopedRoomRetry(state.room_retry_context(jid)));
            }
            lines = lines.push(retry);
        }
        let entry = row![Space::new().width(GUTTER), container(row![hash_icon(false), lines].spacing(GAP)).padding([6., INSET])];
        items.push(super::identity::instance(entry.into(), ("pending-room-entry", state.room_retry_context(jid))));
    }
    list(items, "sidebar-rooms")
}

fn chats(state: &Snack) -> iced::widget::Scrollable<'_, Message>
{
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    for (i, c) in state.chats.iter().enumerate()
    {
        let active = state.active == Some(Selection::Chat(i));
        let label = row![slot(avatar(&c.title, &c.jid, ICON)), name(&c.title, c.unread)].spacing(GAP).align_y(iced::Alignment::Center);
        let item = entry(pill(active, c.unread), label, active, c.unread, Message::SelectChat(c.jid.clone()));
        items.push(super::identity::instance(item.into(), ("chat-entry", c.jid.clone())));
    }

    // Closed direct conversations stay reachable under a collapsed Earlier
    // list, most recently active first, so closing never loses a contact.
    if !state.earlier_chats.is_empty()
    {
        let arrow = if state.show_earlier_chats { "\u{25BE}" } else { "\u{25B8}" };
        let label = row![
            slot(text(arrow).size(11).line_height(1.)),
            text(format!("Earlier ({})", state.earlier_chats.len())).size(12),
        ].spacing(GAP).align_y(iced::Alignment::Center);
        let toggle = button(container(label).center_y(Fill).width(Fill))
            .on_press(Message::ToggleEarlierChats).width(Fill).height(28).padding([0., INSET])
            .style(style::sidebar_action);
        let toggle = row![Space::new().width(GUTTER), toggle];
        items.push(super::identity::instance(toggle.into(), ("earlier-chats", String::new())));
        if state.show_earlier_chats
        {
            for chat in &state.earlier_chats
            {
                let when = chat.last_activity.map(|at| at.with_timezone(&chrono::Local).format("%b %-d").to_string())
                    .unwrap_or_default();
                let label = row![
                    slot(avatar(&chat.title, &chat.conversation, ICON)),
                    name(&chat.title, false),
                    text(when).size(11).color(palette::faint()),
                ].spacing(GAP).align_y(iced::Alignment::Center);
                let item = entry(Space::new().width(GUTTER).into(), label, false, false, Message::ReopenChat(chat.conversation.clone()));
                let item = iced::widget::tooltip(item, container(text(&chat.conversation).size(12)).padding([4, 8]).style(style::panel),
                    iced::widget::tooltip::Position::Right);
                items.push(super::identity::instance(item.into(), ("earlier-chat", chat.conversation.clone())));
            }
        }
    }

    list(items, "sidebar-chats")
}

/// Lines up footer content with the name above it.
fn under_name<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content).padding(Padding { left: NAME_X - FOOTER_X, ..Padding::ZERO }).into()
}

/// The account strip at the bottom: avatar with presence, name and
/// address, then the account actions aligned under the name.
fn footer(state: &Snack) -> Element<'_, Message>
{
    let jid = state.own_jid();
    let bare = jid.as_deref().map(|jid| jid.split('/').next().unwrap_or(jid).to_string());
    let name = match bare.as_deref() {
        Some(bare) => bare.split('@').next().unwrap_or(bare).to_string(),
        None => "Not connected".to_string(),
    };
    let dot = if state.reconnecting { palette::warning() }
        else if jid.is_some() { iced::Color::from_rgb8(0xA3, 0xBE, 0x8C) } else { palette::faint() };

    // The avatar with a presence dot on its corner, ringed in the footer color.
    let ring = palette::sidebar_footer();
    let presence = container(Space::new().width(10).height(10)).style(move |_| container::Style {
        background: Some(dot.into()),
        border: iced::Border { color: ring, width: 2., radius: 5.0.into() },
        ..Default::default()
    });
    let badge = iced::widget::stack![
        avatar(&name, bare.as_deref().unwrap_or(""), FOOTER_AVATAR),
        container(presence).width(FOOTER_AVATAR + 2.).height(FOOTER_AVATAR + 2.).align_right(FOOTER_AVATAR + 2.).align_bottom(FOOTER_AVATAR + 2.),
    ];
    let who = column![
        text(name).size(13).font(SEMIBOLD).color(palette::text()).wrapping(Wrapping::None),
        text(bare.clone().unwrap_or_default()).size(11).color(palette::muted()).wrapping(Wrapping::None),
    ].spacing(2);
    let card = row![
        container(badge).width(FOOTER_AVATAR + 2.).height(FOOTER_AVATAR + 2.),
        container(who).width(Fill).clip(true),
    ].spacing(GAP - 2.).align_y(iced::Alignment::Center);

    let link = |label: &'static str, message: Message, key: &'static str| -> Element<'_, Message> {
        let btn = button(text(label).size(11)).on_press(message).padding(0).style(style::sidebar_link);
        super::identity::instance(btn.into(), key)
    };
    // Actions line up with the name above them.
    let mut body = column![card].spacing(6).width(Fill);
    if state.reconnecting {
        body = body.push(under_name(row![
            text("Reconnecting…").size(11).color(palette::warning()),
            link("Reconnect now", Message::ForceReconnect, "account-reconnect"),
        ].spacing(10).into()));
    }
    let mut actions = row![link("Disconnect", Message::Disconnect, "account-disconnect")].spacing(14);
    if state.saved_config.jid.is_some() {
        actions = actions.push(link("Remove auto-login", Message::ForgetAutoLogin, "account-forget"));
    }
    body = body.push(under_name(actions.into()));
    if let Some(notice) = super::credential_notice(state) {
        body = body.push(container(scrollable(notice)
            .id("sidebar-credential-notice").height(Length::Shrink)).max_height(96.0).width(Fill));
    }
    container(body).width(Fill).padding(Padding { top: 10., right: RIGHT, bottom: 10., left: FOOTER_X }).style(style::sidebar_footer).into()
}
