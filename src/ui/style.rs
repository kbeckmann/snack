use iced::{ Color, Theme };
use iced::widget::{ container, text_editor };
use iced::widget::button as buttons;

pub fn mention_highlight(_theme: &Theme) -> container::Style
{
    return container::Style
    {
        background: Some(iced::Background::Color(
            palette::mention()
        )),
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    };
}

// A message that matches the current find query.
pub fn find_match_highlight(_theme: &Theme) -> container::Style
{
    return container::Style
    {
        background: Some(iced::Background::Color(
            palette::find_match()
        )),
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    };
}

// The single find hit currently focused (Enter/Shift+Enter target).
pub fn find_current_highlight(_theme: &Theme) -> container::Style
{
    return container::Style
    {
        background: Some(iced::Background::Color(
            palette::find_current()
        )),
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    };
}

// A chat message currently selected for copy-to-clipboard. A clearly visible
// blue wash so a multi-message selection reads as a contiguous block.
pub fn selected_message(_theme: &Theme) -> container::Style
{
    return container::Style
    {
        background: Some(iced::Background::Color(
            palette::selected_row()
        )),
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    };
}

// A per-message read-only body editor. It must read as plain inline text, so
// the box chrome (background/border) is stripped and the value colour matches
// the theme's body text; only the drag-selection wash is kept visible.
pub fn body_editor(theme: &Theme, _status: text_editor::Status) -> text_editor::Style
{
    let palette = theme.extended_palette();

    return text_editor::Style
    {
        background: iced::Background::Color(Color::TRANSPARENT),
        border: iced::Border::default(),
        placeholder: palette.secondary.base.color,
        value: palette.background.base.text,
        selection: self::palette::selection(),
    };
}

/// The same Nord-based colors as the GPUI build.
pub mod palette {
    use iced::Color;
    const fn rgb(hex: u32) -> Color { Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8) }
    const fn rgba(hex: u32, a: f32) -> Color { Color { a, ..rgb(hex) } }
    pub fn window() -> Color { rgb(0x2E3440) }
    pub fn panel() -> Color { rgb(0x303744) }
    pub fn surface() -> Color { rgb(0x3B4252) }
    pub fn surface_hover() -> Color { rgb(0x434C5E) }
    pub fn border() -> Color { rgb(0x4C566A) }
    pub fn text() -> Color { rgb(0xECEFF4) }
    pub fn text_dim() -> Color { rgb(0xD8DEE9) }
    pub fn muted() -> Color { rgb(0x8F99AB) }
    pub fn faint() -> Color { rgb(0x667085) }
    pub fn accent() -> Color { rgb(0x88C0D0) }
    pub fn accent_strong() -> Color { rgb(0x5E81AC) }
    pub fn link() -> Color { rgb(0x88C0D0) }
    pub fn danger() -> Color { rgb(0xBF616A) }
    pub fn warning() -> Color { rgb(0xD08770) }
    pub fn selection() -> Color { rgba(0x5E81AC, 0.53) }
    pub fn selected_row() -> Color { rgba(0x5E81AC, 0.25) }
    pub fn find_match() -> Color { rgba(0xEBCB8B, 0.13) }
    pub fn find_current() -> Color { rgba(0xEBCB8B, 0.33) }
    pub fn mention() -> Color { rgba(0xD08770, 0.19) }
    /// The conversation list, a step darker than the chat, and its footer.
    pub fn sidebar() -> Color { rgb(0x292E39) }
    pub fn sidebar_footer() -> Color { rgb(0x242933) }
    pub fn sidebar_hover() -> Color { rgba(0x434C5E, 0.55) }
    pub fn sidebar_active() -> Color { rgba(0x4C566A, 0.75) }
    /// Avatar colors (Nord frost and aurora).
    pub const AVATARS: [Color; 8] = [rgb(0xBF616A), rgb(0xD08770), rgb(0xC9A55A), rgb(0x8FAE76),
        rgb(0xB48EAD), rgb(0x5E81AC), rgb(0x6FA8B8), rgb(0x81A1C1)];
}

/// Snack's theme: Nord colors with the GPUI build's accents.
pub fn theme() -> Theme {
    Theme::custom("Snack".to_string(), iced::theme::Palette {
        background: palette::window(),
        text: palette::text(),
        primary: palette::accent_strong(),
        success: Color::from_rgb8(0xA3, 0xBE, 0x8C),
        warning: palette::warning(),
        danger: palette::danger(),
    })
}

fn border(color: Color, radius: f32) -> iced::Border {
    iced::Border { color, width: 1.0, radius: radius.into() }
}

/// A bordered push button with rounded corners.
pub fn rounded_button(_theme: &Theme, status: buttons::Status) -> buttons::Style {
    let background = match status {
        buttons::Status::Hovered | buttons::Status::Pressed => palette::surface_hover(),
        _ => palette::surface(),
    };
    buttons::Style {
        background: Some(background.into()),
        text_color: if status == buttons::Status::Disabled { palette::faint() } else { palette::text() },
        border: border(palette::border(), 6.0),
        ..Default::default()
    }
}

/// A borderless button for secondary actions, in the accent color.
pub fn text_button(_theme: &Theme, status: buttons::Status) -> buttons::Style {
    buttons::Style {
        background: matches!(status, buttons::Status::Hovered | buttons::Status::Pressed).then(|| palette::surface_hover().into()),
        text_color: if status == buttons::Status::Disabled { palette::faint() } else { palette::accent() },
        border: iced::Border { radius: 5.0.into(), ..Default::default() },
        ..Default::default()
    }
}

/// A conversation in the sidebar: muted when read, bright when unread,
/// hovered or open.
pub fn sidebar_entry(active: bool, unread: bool) -> impl Fn(&Theme, buttons::Status) -> buttons::Style {
    move |_theme, status| {
        let hovered = matches!(status, buttons::Status::Hovered | buttons::Status::Pressed);
        buttons::Style {
            background: if active { Some(palette::sidebar_active().into()) }
                else if hovered { Some(palette::sidebar_hover().into()) } else { None },
            text_color: if active || unread { palette::text() } else if hovered { palette::text_dim() } else { palette::muted() },
            border: iced::Border { radius: 6.0.into(), ..Default::default() },
            ..Default::default()
        }
    }
}

/// A small muted button in the sidebar (section "+", account actions).
pub fn sidebar_action(_theme: &Theme, status: buttons::Status) -> buttons::Style {
    let hovered = matches!(status, buttons::Status::Hovered | buttons::Status::Pressed);
    buttons::Style {
        background: hovered.then(|| palette::sidebar_hover().into()),
        text_color: if status == buttons::Status::Disabled { palette::faint() } else if hovered { palette::text() } else { palette::muted() },
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    }
}

/// A text-only link in the sidebar: muted, brighter on hover.
pub fn sidebar_link(_theme: &Theme, status: buttons::Status) -> buttons::Style {
    buttons::Style {
        text_color: match status {
            buttons::Status::Disabled => palette::faint(),
            buttons::Status::Hovered | buttons::Status::Pressed => palette::text(),
            _ => palette::muted(),
        },
        ..Default::default()
    }
}

/// A side panel's top bar: a hairline under it.
pub fn top_bar(_theme: &Theme) -> container::Style {
    container::Style {
        border: iced::Border { color: palette::sidebar_footer(), width: 0., radius: 0.0.into() },
        shadow: iced::Shadow { color: Color { a: 0.35, ..Color::BLACK }, offset: iced::Vector::new(0., 1.), blur_radius: 0. },
        background: Some(palette::sidebar().into()),
        ..Default::default()
    }
}

/// A tooltip: the darkest surface, a hairline border.
pub fn tooltip(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(palette::sidebar_footer().into()),
        border: border(palette::border(), 6.0),
        ..Default::default()
    }
}

/// A plain button around an avatar: no background, no border.
pub fn bare(_theme: &Theme, _status: buttons::Status) -> buttons::Style {
    buttons::Style::default()
}

/// The sidebar column and its account footer.
pub fn sidebar(_theme: &Theme) -> container::Style {
    container::Style { background: Some(palette::sidebar().into()), ..Default::default() }
}
pub fn sidebar_footer(_theme: &Theme) -> container::Style {
    container::Style { background: Some(palette::sidebar_footer().into()), ..Default::default() }
}

/// A panel or bar with a subtle border.
pub fn panel(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(palette::panel().into()),
        border: border(palette::border(), 6.0),
        ..Default::default()
    }
}

/// Rounded single-line fields with an accent border when focused.
pub fn field(_theme: &Theme, status: iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    use iced::widget::text_input::Status;
    iced::widget::text_input::Style {
        background: palette::surface().into(),
        border: border(if matches!(status, Status::Focused { .. }) { palette::accent_strong() } else { palette::border() }, 6.0),
        icon: palette::muted(),
        placeholder: palette::faint(),
        value: palette::text(),
        selection: palette::selection(),
    }
}

/// The composer, styled like the single-line fields.
pub fn composer(_theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: palette::surface().into(),
        border: border(if matches!(status, text_editor::Status::Focused { .. }) { palette::accent_strong() } else { palette::border() }, 6.0),
        placeholder: palette::faint(),
        value: palette::text(),
        selection: palette::selection(),
    }
}

pub fn checkbox(_theme: &Theme, status: iced::widget::checkbox::Status) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let (checked, disabled) = match status {
        Status::Active { is_checked } | Status::Hovered { is_checked } => (is_checked, false),
        Status::Disabled { is_checked } => (is_checked, true),
    };
    iced::widget::checkbox::Style {
        background: if checked { palette::accent_strong() } else { palette::surface() }.into(),
        icon_color: palette::text(),
        border: border(if checked { palette::accent() } else { palette::border() }, 3.0),
        text_color: Some(if disabled { palette::faint() } else { palette::text_dim() }),
    }
}

/// Thin, rounded scrollbars.
pub fn scrollbars(theme: &Theme, status: iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
    let mut style = iced::widget::scrollable::default(theme, status);
    for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
        rail.background = None;
        rail.border = iced::Border::default();
        rail.scroller.border = iced::Border { radius: 4.0.into(), ..Default::default() };
        rail.scroller.background = palette::border().into();
    }
    if matches!(status, iced::widget::scrollable::Status::Dragged { .. } | iced::widget::scrollable::Status::Hovered { .. }) {
        style.vertical_rail.scroller.background = palette::muted().into();
    }
    style
}

/// A rounded image thumbnail frame.
pub fn thumbnail(_theme: &Theme) -> container::Style {
    container::Style { border: border(palette::border(), 6.0), ..Default::default() }
}

/// A button with Snack's rounded style. A later `.style(..)` overrides it.
pub fn button<'a, M>(content: impl Into<iced::Element<'a, M>>) -> iced::widget::Button<'a, M> {
    iced::widget::button(content).style(rounded_button).padding([5, 10])
}
