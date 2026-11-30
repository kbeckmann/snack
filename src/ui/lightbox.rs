//! The full-window image viewer, drawn over the whole window. Any click or
//! Esc closes it; pinch, Cmd-scroll or a mouse wheel zooms at the pointer;
//! two-finger scrolling or dragging pans a zoomed image.
use iced::advanced::widget::operation::{ Operation, Outcome, Scrollable };
use iced::advanced::{ layout, renderer, widget::Tree, Layout, Widget };
use iced::widget::{ button, container, image, mouse_area, opaque, row, sensor, stack, text, Id, Space };
use iced::{ Color, Element, Fill, Rectangle, Vector };

use crate::lightbox::{ lerp_rect, Lightbox };
use crate::media::Preview;
use crate::message::{ LightboxAction, Message };
use crate::ui::style::palette;

/// The id of a thumbnail's container, so its bounds can be found. The
/// same image can be posted many times, so it names the message and the
/// thumbnail's place in it, not just the URL.
pub(crate) fn thumb_id(message: i64, index: usize, url: &str) -> Id { Id::from(format!("thumb:{message}:{index}:{url}")) }

/// Finds where a thumbnail is on screen, for the opening animation.
pub(crate) struct ThumbBounds { id: Id, translation: Vector, pending: Vector, found: Option<Rectangle> }

impl ThumbBounds {
    pub(crate) fn new(id: Id) -> Self {
        Self { id, translation: Vector::ZERO, pending: Vector::ZERO, found: None }
    }
}

impl Operation<Message> for ThumbBounds {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        // A scrollable's offset applies to its own children only, not to
        // the widgets after it.
        let saved = self.translation;
        self.translation += std::mem::replace(&mut self.pending, Vector::ZERO);
        operate(self);
        self.translation = saved;
    }

    fn scrollable(&mut self, _id: Option<&Id>, _bounds: Rectangle, _content: Rectangle, translation: Vector, _state: &mut dyn Scrollable) {
        // Content inside a scrollable is laid out unscrolled.
        self.pending = translation;
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if self.found.is_none() && id == Some(&self.id) { self.found = Some(bounds - self.translation); }
    }

    fn finish(&self) -> Outcome<Message> { Outcome::Some(Message::Lightbox(LightboxAction::From(self.found))) }
}

fn event(action: LightboxAction) -> Message { Message::Lightbox(action) }

pub(crate) fn view<'a>(lightbox: &'a Lightbox, preview: Option<&'a Preview>, animation: Option<&crate::ui::animation::Animation>) -> Element<'a, Message> {
    let (t, _) = lightbox.progress();
    let backdrop = container(Space::new().width(Fill).height(Fill)).width(Fill).height(Fill)
        .style(move |_| container::Style { background: Some(Color { a: 0.88 * t, ..Color::BLACK }.into()), ..Default::default() });

    let mut layers = stack![backdrop].width(Fill).height(Fill);
    if let (Some(Preview::Ready { path, thumb, .. }), Some(to)) = (preview, lightbox.rect().filter(|_| lightbox.located())) {
        // Grow out of the thumbnail, or a smaller centered box if unknown.
        let from = lightbox.from.unwrap_or(Rectangle {
            x: to.x + to.width * 0.1, y: to.y + to.height * 0.1, width: to.width * 0.8, height: to.height * 0.8,
        });
        let rect = lerp_rect(from, to, t);
        // The thumbnail is drawn under the original, so the box is never
        // empty while the full image decodes.
        let images = match animation {
            // Animated GIFs show their current frame.
            Some(animation) => { let frame = animation.current(); [frame.clone(), frame] }
            None => [image::Handle::from_path(thumb.to_path_buf()), image::Handle::from_path(path.to_path_buf())],
        };
        layers = layers.push(Placed { images, rect, radius: 6. * (1. - t) });
    }

    let faded = move |color: Color| Color { a: color.a * t, ..color };
    let link = button(text(lightbox.url.as_str()).size(12).color(faded(palette::link())))
        .on_press(Message::OpenUrl(lightbox.url.clone())).padding(0).style(button::text);
    let bottom = container(row![link, text("Pinch to zoom · scroll to pan · click or Esc to close").size(12).color(faded(palette::muted()))]
        .spacing(12).align_y(iced::Alignment::Center))
        .width(Fill).height(Fill).center_x(Fill).align_bottom(Fill).padding(12);
    let close = container(button(text("✕").size(16).color(faded(palette::text()))).on_press(event(LightboxAction::Close))
        .padding([4, 10]).style(move |theme, status| {
            let mut style = crate::ui::style::rounded_button(theme, status);
            if let Some(iced::Background::Color(color)) = style.background.as_mut() { color.a *= t; }
            style
        }))
        .width(Fill).align_right(Fill).padding([12, 16]);
    layers = layers.push(bottom).push(close);

    let input = mouse_area(layers)
        .on_press(event(LightboxAction::Press))
        .on_release(event(LightboxAction::Release))
        .on_move(|at| event(LightboxAction::Moved(at)))
        .on_scroll(|delta| event(LightboxAction::Scroll(delta)))
        .interaction(if lightbox.zoomed() { iced::mouse::Interaction::Grab } else { iced::mouse::Interaction::Idle });
    let sized = sensor(input)
        .on_show(|size| event(LightboxAction::Resized(size)))
        .on_resize(|size| event(LightboxAction::Resized(size)));
    // Nothing under the lightbox reacts to the pointer.
    opaque(sized)
}

/// Images drawn at an exact rectangle, which may be larger than the window
/// when zoomed in. Layout widgets would shrink it to fit instead.
struct Placed { images: [image::Handle; 2], rect: Rectangle, radius: f32 }

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Placed {
    fn size(&self) -> iced::Size<iced::Length> { iced::Size::new(Fill, Fill) }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>,
        _cursor: iced::mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::image::Renderer as _;
        for handle in &self.images {
            let mut picture = iced::advanced::image::Image::new(handle.clone());
            picture.border_radius = self.radius.into();
            renderer.draw_image(picture, self.rect, layout.bounds());
        }
    }
}

impl<'a, Message: 'a> From<Placed> for Element<'a, Message> {
    fn from(placed: Placed) -> Self { Element::new(placed) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::widget::operation::scrollable::{ AbsoluteOffset, RelativeOffset };

    struct Still;
    impl Scrollable for Still {
        fn snap_to(&mut self, _: RelativeOffset<Option<f32>>) {}
        fn scroll_to(&mut self, _: AbsoluteOffset<Option<f32>>) {}
        fn scroll_by(&mut self, _: AbsoluteOffset, _: Rectangle, _: Rectangle) {}
    }

    #[test]
    fn thumb_bounds_use_only_the_enclosing_scroll_offsets() {
        let url = "https://example.org/a.png";
        let thumb = Rectangle::new(iced::Point::new(300., 900.), iced::Size::new(200., 150.));
        let area = Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800., 600.));
        let mut op = ThumbBounds::new(thumb_id(7, 0, url));
        op.traverse(&mut |op| {
            // A scrolled room list before the transcript.
            op.scrollable(None, area, area, Vector::new(0., 250.), &mut Still);
            op.traverse(&mut |op| op.container(None, area));
            // The transcript, scrolled by 600, holds the thumbnail.
            op.scrollable(None, area, area, Vector::new(0., 600.), &mut Still);
            op.traverse(&mut |op| {
                op.container(None, area);
                // The same image posted earlier must not be matched.
                op.container(Some(&thumb_id(3, 0, url)), area);
                op.container(Some(&thumb_id(7, 0, url)), thumb);
            });
        });
        assert_eq!(op.found, Some(thumb - Vector::new(0., 600.)));
    }
}
