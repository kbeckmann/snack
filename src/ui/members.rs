use iced::{ Color, Element, Fill, Length, Padding };
use iced::widget::{ button, column, container, row, scrollable, text, tooltip, Space };
use iced::widget::text::Wrapping;

use crate::{ Message, Selection, Snack };
use crate::room::user::User;
use crate::ui::parts::{ self, avatar, Side, SEMIBOLD, TOP_BAR };
use crate::ui::style::{ self, palette };

// The same grid as the conversation list: 8 px edges, avatars in a 24 px
// slot, names 10 px after them.
pub(crate) const WIDTH: f32 = 200.0;
/// Collapsed: the avatar column alone.
const RAIL: f32 = EDGE + INSET + ICON + 2. + INSET + EDGE;
const EDGE: f32 = 8.0;
const INSET: f32 = 8.0;
const ICON: f32 = 24.0;
const GAP: f32 = 10.0;
const ROW: f32 = 32.0;

/// A member's presence color and whether they are away.
fn presence(user: &User) -> (Color, bool) {
    match user.show.as_deref() {
        Some("away") | Some("xa") => (parts::away(), true),
        Some("dnd") => (palette::danger(), false),
        _ => (parts::online(), false),
    }
}

/// What a member opens and what their tooltip says.
fn target(state: &Snack, user: &User) -> (String, Option<Message>) {
    match user.jid.as_deref() {
        Some(jid) => (jid.to_string(), Some(Message::OpenMemberChat { context: state.composer_id, nick: user.name.clone(), jid: jid.to_string() })),
        None => ("Address not available in this room".to_string(), None),
    }
}

fn status_label(user: &User) -> Option<&'static str> {
    match user.show.as_deref() {
        Some("away") | Some("xa") => Some("away"),
        Some("dnd") => Some("busy"),
        _ => None,
    }
}

pub fn view(state: &Snack) -> Element<'_, Message>
{
    let Some(Selection::Room(index)) = state.active else {
        return container(Space::new()).width(Length::Fixed(WIDTH)).height(Fill).into();
    };
    let room = &state.rooms[index];
    let collapsed = state.saved_config.members_collapsed;
    let ring = palette::sidebar();

    // Collapsed rows are the same rows with the name moved to the tooltip,
    // so avatars stay exactly where they were.
    let members: Vec<Element<'_, Message>> = room.users.iter().map(|user| {
        let (dot, away) = presence(user);
        let (address, on_press) = target(state, user);
        let key = user.jid.as_deref().map(|jid| jid.split('/').next().unwrap_or(jid)).unwrap_or(&user.name);
        let face = container(parts::with_dot(avatar(&user.name, key, ICON), ICON, dot, ring)).center(ICON + 2.);
        let label: Element<'_, Message> = if collapsed { face.into() } else {
            let mut name = text(&user.name).size(14).wrapping(Wrapping::None);
            if away { name = name.color(palette::faint()); }
            row![face, container(name).width(Fill).clip(true)].spacing(GAP - 2.).align_y(iced::Alignment::Center).into()
        };
        let mut btn = button(container(label).center_y(Fill).width(Fill))
            .width(Fill).height(ROW).padding([0., INSET]).style(style::sidebar_entry(false, false));
        if let Some(message) = on_press { btn = btn.on_press(message); }
        let tip = if collapsed {
            match status_label(user) { Some(status) => format!("{} · {status}", user.name), None => user.name.clone() }
        } else { address };
        crate::ui::identity::instance(parts::tip(btn.into(), tip, tooltip::Position::Left), ("member", user.name.clone(), user.jid.clone()))
    }).collect();

    let bar: Element<'_, Message> = if collapsed {
        // The toggle over the avatar column.
        container(parts::panel_toggle(Side::Right, true, Message::ToggleMembers)).center_x(ICON + 2. + INSET * 2.).into()
    } else {
        // The label lines up with the avatars; the toggle sits at the outer edge.
        row![
            text(format!("MEMBERS — {}", room.users.len())).size(11).font(SEMIBOLD).color(palette::faint()),
            Space::new().width(Fill),
            parts::panel_toggle(Side::Right, false, Message::ToggleMembers),
        ].align_y(iced::Alignment::Center).into()
    };
    let top = container(bar).height(TOP_BAR).center_y(TOP_BAR).width(Fill)
        .padding(Padding { top: 0., right: EDGE, bottom: 0., left: if collapsed { EDGE } else { EDGE + INSET } }).style(style::top_bar);
    let list = scrollable(column(members).spacing(2).width(Fill).padding(Padding { top: 8., right: EDGE, bottom: 8., left: EDGE }))
        .style(style::scrollbars).height(Fill);
    let panel: Element<'_, Message> = container(column![top, list].width(Fill))
        .width(Length::Fixed(if collapsed { RAIL } else { WIDTH })).height(Fill).style(style::sidebar).into();
    crate::ui::identity::instance(panel, ("members", state.composer_id))
}
