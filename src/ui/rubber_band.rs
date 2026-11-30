//! Rubber-band overscroll for the transcript, as in iOS: past an edge the
//! content follows the fingers with growing resistance and springs back
//! when they lift; a flick that hits an edge bounces and settles.
//!
//! iced's scrollable stops at its edges, so this widget wraps it and draws
//! the messages shifted while stretched, clipped to the transcript; the
//! scrollbar column is drawn in place. Trackpad phases (fingers down,
//! lifted, momentum) come from the vendored iced_winit, since iced's scroll
//! events do not carry them.
use std::time::Instant;

use iced::advanced::widget::operation::{ Operation, Scrollable };
use iced::advanced::widget::{ tree, Id, Tree };
use iced::advanced::{ layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget };
use iced::{ Element, Event, Length, Rectangle, Size, Vector };
use iced_winit::gestures::{ scale_factor, wheel_phase, WheelPhase };

/// Spring stiffness (1/s): settles in about half a second, like UIScrollView.
const OMEGA: f32 = 14.0;

#[derive(Clone, Copy)]
struct Spring { start: Instant, x0: f32, v0: f32 }

impl Spring {
    fn at(&self) -> f32 {
        let t = self.start.elapsed().as_secs_f32();
        (self.x0 + (self.v0 + OMEGA * self.x0) * t) * (-OMEGA * t).exp()
    }
    fn done(&self) -> bool { self.start.elapsed().as_secs_f32() > 0.2 && self.at().abs() < 0.5 }
    /// A bounce (from a flick) is softened like a pull, so a hard flick
    /// stays modest; a release is drawn as is.
    fn offset(&self, limit: f32) -> f32 {
        if self.x0 == 0. { offset(self.at() / 0.55, limit) } else { self.at() }
    }
}

// Resistance grows with distance; the offset never exceeds `limit`.
fn offset(pull: f32, limit: f32) -> f32 {
    if limit <= 0. { return 0.; }
    pull.signum() * limit * (1. - 1. / (pull.abs() * 0.55 / limit + 1.))
}

fn pull_for(offset: f32, limit: f32) -> f32 {
    if limit <= 0. { return 0.; }
    let ratio = (offset.abs() / limit).min(0.99);
    offset.signum() * (1. / (1. - ratio) - 1.) * limit / 0.55
}

#[derive(Default)]
struct State {
    /// Fingers are on the trackpad (between Started and Ended).
    touching: bool,
    /// Scroll distance past the edge while touching (before resistance).
    pull: f32,
    spring: Option<Spring>,
    /// After a release or a bounce, the rest of that gesture's momentum is
    /// ignored, so it cannot start another bounce once the spring settles.
    absorb: bool,
    /// Fingers went down on this transcript. Without it, momentum belongs
    /// to a flick made before a room switch and must not bounce here.
    seen_start: bool,
    last: Option<Instant>,
}

impl State {
    fn offset(&mut self, limit: f32) -> f32 {
        if let Some(spring) = self.spring {
            if spring.done() { self.spring = None; return 0.; }
            return spring.offset(limit);
        }
        offset(self.pull, limit)
    }

    fn moving(&self) -> bool { self.spring.is_some() }

    /// Take a trackpad scroll; returns whether it was used.
    fn wheel(&mut self, dy: f32, phase: WheelPhase, at_top: bool, at_bottom: bool, limit: f32) -> bool {
        let into_edge = (at_top && dy > 0.) || (at_bottom && dy < 0.);
        let now = Instant::now();
        let dt = self.last.map_or(1. / 120., |last| now.duration_since(last).as_secs_f32()).clamp(1. / 240., 1. / 30.);
        self.last = Some(now);
        match phase {
            WheelPhase::Started => {
                self.touching = true;
                self.absorb = false;
                self.seen_start = true;
                // Catch a moving band where it is.
                if let Some(spring) = self.spring.take() { self.pull = pull_for(spring.offset(limit), limit); }
                false
            }
            WheelPhase::Ended => {
                self.touching = false;
                if self.pull != 0. {
                    self.spring = Some(Spring { start: now, x0: offset(self.pull, limit), v0: 0. });
                    self.pull = 0.;
                    self.absorb = true;
                }
                true
            }
            WheelPhase::Moved if self.touching => {
                if self.pull != 0. {
                    // Moving back first undoes the pull, then scrolls.
                    let pull = self.pull + dy;
                    self.pull = if pull.signum() == self.pull.signum() { pull } else { 0. };
                    true
                } else if into_edge {
                    self.pull = dy;
                    true
                } else { false }
            }
            // Momentum after the fingers lifted: hitting an edge bounces with
            // the flick's speed, and the rest of the momentum is absorbed.
            WheelPhase::MomentumEnded => self.absorb || self.spring.is_some() || !self.seen_start,
            // Leftover momentum from a flick in another room: swallow it.
            WheelPhase::Momentum if !self.seen_start => true,
            WheelPhase::Moved | WheelPhase::Momentum => {
                if self.absorb || self.spring.is_some() { true }
                else if into_edge {
                    self.spring = Some(Spring { start: now, x0: 0., v0: dy / dt });
                    self.absorb = true;
                    true
                } else { false }
            }
        }
    }
}

/// Where the wrapped scrollable is: (at the top, at the bottom).
struct Edges { id: Id, edges: Option<(bool, bool)> }

impl<M> Operation<M> for Edges {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<M>)) { operate(self); }
    fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, content: Rectangle, translation: Vector, _state: &mut dyn Scrollable) {
        if id != Some(&self.id) || self.edges.is_some() { return; }
        let overflow = (content.height - bounds.height).max(0.);
        self.edges = Some((translation.y <= 0.5, translation.y >= overflow - 0.5));
    }
}

pub struct RubberBand<'a, Message> {
    content: Element<'a, Message>,
    scrollable: Id,
    /// Width of the scrollbar column at the right, which does not move.
    bar: f32,
    /// Whether the top edge stretches (not while older history can load).
    top: bool,
}

/// Wrap the scrollable with the given id in rubber-band overscroll.
pub fn rubber_band<'a, Message>(content: impl Into<Element<'a, Message>>, scrollable: Id, bar: f32, top: bool) -> RubberBand<'a, Message> {
    RubberBand { content: content.into(), scrollable, bar, top }
}

impl State {
    /// The offset to draw, without advancing the spring.
    fn drawn(&self, limit: f32) -> f32 {
        match self.spring { Some(spring) => spring.offset(limit), None => offset(self.pull, limit) }
    }
}

impl<Message> RubberBand<'_, Message> {
    #[allow(clippy::too_many_arguments)]
    fn forward(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        // The messages are drawn shifted; so is the pointer over them.
        let limit = layout.bounds().height * 0.4;
        let offset = tree.state.downcast_ref::<State>().drawn(limit);
        let cursor = cursor - Vector::new(0., offset);
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, renderer, clipboard, shell, viewport);
    }

    // Advance the spring, and keep frames coming while it moves.
    fn follow(tree: &mut Tree, limit: f32, shell: &mut Shell<'_, Message>) {
        let state = tree.state.downcast_mut::<State>();
        let _ = state.offset(limit);
        if state.moving() || state.pull != 0. { shell.request_redraw(); }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for RubberBand<'_, Message> {
    fn tag(&self) -> tree::Tag { tree::Tag::of::<State>() }
    fn state(&self) -> tree::State { tree::State::new(State::default()) }
    fn children(&self) -> Vec<Tree> { vec![Tree::new(&self.content)] }
    fn diff(&self, tree: &mut Tree) { tree.diff_children(std::slice::from_ref(&self.content)); }
    fn size(&self) -> Size<Length> { self.content.as_widget().size() }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        let bounds = layout.bounds();
        let limit = bounds.height * 0.4;
        if let Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x, y } }) = event {
            // Look up every scroll event's phase in order, even ones this
            // widget does not use, so the lookups stay matched.
            let phase = wheel_phase(*x, *y);
            if !cursor.is_over(bounds) { return self.forward(tree, event, layout, cursor, renderer, clipboard, shell, viewport); }
            // Deltas arrive in physical pixels.
            let dy = *y / scale_factor().max(1.);
            let mut edges = Edges { id: self.scrollable.clone(), edges: None };
            self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, &mut edges);
            let (at_top, at_bottom) = edges.edges.unwrap_or((false, false));
            let at_top = at_top && self.top;
            let state = tree.state.downcast_mut::<State>();
            if state.wheel(dy, phase, at_top, at_bottom, limit) {
                shell.capture_event();
                Self::follow(tree, limit, shell);
                return;
            }
        }
        // Follow the spring frame by frame.
        if let Event::Window(iced::window::Event::RedrawRequested(_)) = event { Self::follow(tree, limit, shell); }
        self.forward(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>,
        cursor: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let child = layout.children().next().unwrap();
        let offset = tree.state.downcast_ref::<State>().drawn(bounds.height * 0.4);
        if offset.abs() < 0.01 {
            return self.content.as_widget().draw(&tree.children[0], renderer, theme, style, child, cursor, viewport);
        }
        // The messages move, clipped to the transcript; the scrollbar
        // column is drawn again in place, so it does not jump.
        let bar = self.bar.min(bounds.width);
        let messages = Rectangle { width: bounds.width - bar, ..bounds };
        let column = Rectangle { x: bounds.x + bounds.width - bar, width: bar, ..bounds };
        renderer.with_layer(messages, |renderer| {
            renderer.with_translation(Vector::new(0., offset), |renderer| {
                self.content.as_widget().draw(&tree.children[0], renderer, theme, style, child, cursor - Vector::new(0., offset), viewport);
            });
        });
        renderer.with_layer(column, |renderer| {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, child, cursor, viewport);
        });
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, operation);
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, viewport, renderer)
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &iced::Renderer, viewport: &Rectangle, translation: Vector)
        -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<RubberBand<'a, Message>> for Element<'a, Message> {
    fn from(band: RubberBand<'a, Message>) -> Self { Element::new(band) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resistance_is_bounded_and_invertible() {
        let limit = 200.;
        assert!(offset(20., limit) > 0. && offset(20., limit) < 20.);
        assert!(offset(2000., limit) < limit);
        for pull in [-300., -10., 15., 400.] { assert!((pull_for(offset(pull, limit), limit) - pull).abs() < 0.01); }
    }

    #[test]
    fn a_pull_holds_while_touching_and_springs_back_on_lift() {
        let mut state = State::default();
        assert!(!state.wheel(0., WheelPhase::Started, false, true, 200.));
        assert!(state.wheel(-30., WheelPhase::Moved, false, true, 200.), "pulling up past the bottom");
        assert!(state.offset(200.) < 0.);
        assert!(!state.moving(), "held while the fingers are down");
        assert!(state.wheel(0., WheelPhase::Ended, false, true, 200.));
        assert!(state.moving());
        // Leftover momentum is absorbed and cannot start another bounce.
        state.spring = None;
        assert!(state.wheel(-5., WheelPhase::Momentum, false, true, 200.));
        assert!(state.wheel(0., WheelPhase::MomentumEnded, false, true, 200.));
        assert!(!state.moving());
        // A flick that reaches the edge bounces once.
        let mut flick = State { seen_start: true, ..State::default() };
        assert!(!flick.wheel(-40., WheelPhase::Momentum, false, false, 200.));
        assert!(flick.wheel(-40., WheelPhase::Momentum, false, true, 200.));
        assert!(flick.moving());
        assert!(flick.wheel(-20., WheelPhase::Momentum, false, true, 200.), "the rest is absorbed");
        // After a room switch, the old flick's momentum neither bounces nor
        // scrolls the new transcript.
        let mut switched = State::default();
        assert!(switched.wheel(-40., WheelPhase::Momentum, false, true, 200.));
        assert!(!switched.moving());
        assert!(switched.wheel(0., WheelPhase::MomentumEnded, false, true, 200.));
        // Away from the edges, scrolling passes through.
        let mut free = State::default();
        assert!(!free.wheel(-30., WheelPhase::Moved, false, false, 200.));
    }
}
