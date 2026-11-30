//! Small pieces shared by the side panels: avatars, presence dots, panel
//! toggles and tooltips.
use iced::widget::{ button, container, row, stack, text, tooltip, Space };
use iced::{ Color, Element, Fill };

use crate::Message;
use crate::ui::style::{ self, palette };

pub(crate) const SEMIBOLD: iced::Font = iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::DEFAULT };
pub(crate) const BOLD: iced::Font = iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::DEFAULT };

/// The height of a side panel's top bar, the same on both sides.
pub(crate) const TOP_BAR: f32 = 44.0;

/// Up to two initials: the first letters of the first two words, or the
/// first letter of a single word.
pub(crate) fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let letters: String = words.iter().take(2).filter_map(|word| word.chars().next()).collect();
    if letters.is_empty() { "?".into() } else { letters.to_uppercase() }
}

/// A stable color for an address or nickname.
pub(crate) fn color_for(key: &str) -> Color {
    let hash = key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    palette::AVATARS[hash as usize % palette::AVATARS.len()]
}

/// A round avatar with the name's first letter, colored by `key`.
pub(crate) fn avatar<'a>(name: &str, key: &str, size: f32) -> Element<'a, Message> {
    let initial = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let color = color_for(key);
    container(text(initial).size((size * 0.5).round()).font(SEMIBOLD).line_height(1.).color(Color::WHITE))
        .center(size)
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: iced::Border { radius: (size / 2.).into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// A presence dot, ringed in the color behind it.
pub(crate) fn dot<'a>(color: Color, ring: Color, size: f32) -> Element<'a, Message> {
    container(Space::new().width(size).height(size)).style(move |_| container::Style {
        background: Some(color.into()),
        border: iced::Border { color: ring, width: 2., radius: (size / 2.).into() },
        ..Default::default()
    }).into()
}

/// Content with a presence dot on its bottom-right corner.
pub(crate) fn with_dot<'a>(content: Element<'a, Message>, size: f32, color: Color, ring: Color) -> Element<'a, Message> {
    let outer = size + 2.;
    stack![
        content,
        container(dot(color, ring, (size * 0.32).round().max(8.))).width(outer).height(outer).align_right(outer).align_bottom(outer),
    ].into()
}

pub(crate) fn online() -> Color { Color::from_rgb8(0xA3, 0xBE, 0x8C) }
pub(crate) fn away() -> Color { Color::from_rgb8(0xEB, 0xCB, 0x8B) }

/// Which edge a panel sits on.
#[derive(Clone, Copy)]
pub(crate) enum Side { Left, Right }

/// A "sidebar" glyph: a rounded window with the panel's side filled in.
fn panel_glyph<'a>(side: Side) -> Element<'a, Message> {
    let color = palette::muted();
    let bar = container(Space::new().width(4).height(Fill)).style(move |_| container::Style {
        background: Some(color.into()), ..Default::default()
    });
    let inside = match side {
        Side::Left => row![bar, Space::new().width(Fill)],
        Side::Right => row![Space::new().width(Fill), bar],
    };
    container(inside.height(Fill)).width(18).height(14).padding(2).style(move |_| container::Style {
        border: iced::Border { color, width: 1.5, radius: 3.0.into() },
        ..Default::default()
    }).into()
}

/// The button that collapses or expands a side panel.
pub(crate) fn panel_toggle<'a>(side: Side, collapsed: bool, message: Message) -> Element<'a, Message> {
    let btn = button(container(panel_glyph(side)).center(28)).padding(0).on_press(message).style(style::sidebar_action);
    let label = match (side, collapsed) {
        (Side::Left, false) => "Collapse sidebar",
        (Side::Left, true) => "Expand sidebar",
        (Side::Right, false) => "Collapse members",
        (Side::Right, true) => "Expand members",
    };
    tip(btn.into(), label.to_string(), if matches!(side, Side::Left) { tooltip::Position::Right } else { tooltip::Position::Left })
}

/// A dark rounded tooltip.
pub(crate) fn tip<'a>(content: Element<'a, Message>, label: String, position: tooltip::Position) -> Element<'a, Message> {
    tooltip(content, container(text(label).size(13).color(palette::text())).padding([6, 10]).style(style::tooltip), position)
        .gap(8)
        .into()
}
