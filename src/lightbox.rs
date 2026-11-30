//! The full-window image viewer ("lightbox"): opening and closing
//! animation, zoom towards the pointer, pinch with spring-back, and panning.
//! Pure geometry; `ui::lightbox` draws it.
use std::time::{ Duration, Instant };

use iced::{ Point, Rectangle, Size, Vector };

const OPEN: Duration = Duration::from_millis(220);
const CLOSE: Duration = Duration::from_millis(170);
const SETTLE: Duration = Duration::from_millis(240);
/// Space around the fitted image, and below it for the link line.
const MARGIN: f32 = 40.;
const BOTTOM: f32 = 44.;

/// A step of a trackpad pinch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pinch { Begin, Change(f32), End }

/// A zoom level and image position.
type View = (f32, Point);

/// Fast start, soft landing.
pub fn ease_out_cubic(t: f32) -> f32 { 1. - (1. - t.clamp(0., 1.)).powi(3) }

fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

pub fn lerp_rect(a: Rectangle, b: Rectangle, t: f32) -> Rectangle {
    Rectangle { x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t), width: lerp(a.width, b.width, t), height: lerp(a.height, b.height, t) }
}

/// Where the image ends up: as large as fits, centered, never enlarged.
pub fn fitted(window: Size, width: u32, height: u32) -> Rectangle {
    let avail = Size::new((window.width - MARGIN * 2.).max(1.), (window.height - MARGIN - BOTTOM).max(1.));
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (avail.width / w).min(avail.height / h).min(1.);
    let size = Size::new(w * scale, h * scale);
    Rectangle::new(Point::new(MARGIN + (avail.width - size.width) / 2., MARGIN + (avail.height - size.height) / 2.), size)
}

#[derive(Debug, Clone)]
pub struct Lightbox {
    pub url: String,
    /// The thumbnail's bounds when clicked; the image grows out of them.
    pub from: Option<Rectangle>,
    /// When opening started: once the thumbnail was looked up.
    opened: Option<Instant>,
    /// When closing started and how far open the box was then.
    closing: Option<(Instant, f32)>,
    /// Zoom relative to the fitted size. A pinch may briefly go past the
    /// limits with resistance and springs back when it ends.
    scale: f32,
    max_scale: f32,
    /// Top-left of the image.
    origin: Point,
    fit: Option<Rectangle>,
    window: Size,
    /// A press: where, the image origin then, and whether it became a drag.
    press: Option<(Point, Point, bool)>,
    settle: Option<(Instant, View, View)>,
    /// The pointer, for zooming and pinching towards it.
    pub pointer: Point,
    /// Where a two-finger pan would put the image without edge resistance.
    pan: Option<Point>,
    /// Momentum after a lift past an edge is ignored, so the image eases
    /// back instead of being pushed out again.
    absorb: bool,
}

impl Lightbox {
    pub fn new(url: String) -> Self {
        Self { url, from: None, opened: None, closing: None, scale: 1., max_scale: 4., origin: Point::ORIGIN,
            fit: None, window: Size::ZERO, press: None, settle: None, pointer: Point::ORIGIN, pan: None, absorb: false }
    }

    /// Lay out for the window and the image's natural size.
    pub fn layout(&mut self, window: Size, width: u32, height: u32) {
        let fit = fitted(window, width, height);
        self.window = window;
        // Zoom up to 4× the fitted size, or further for large originals.
        self.max_scale = (width as f32 / fit.width.max(1.) * 2.).clamp(4., 16.);
        if self.fit != Some(fit) {
            if self.fit.is_none() { self.origin = fit.position(); }
            self.fit = Some(fit);
            self.clamp(fit);
        }
    }

    /// The image rectangle at the current zoom (the fit until laid out).
    pub fn rect(&self) -> Option<Rectangle> {
        let fit = self.fit?;
        Some(Rectangle::new(self.origin, Size::new(fit.width * self.scale, fit.height * self.scale)))
    }

    /// How open the box is, 0 (thumbnail) to 1 (full), and whether it is done closing.
    pub fn progress(&self) -> (f32, bool) {
        match self.closing {
            Some((started, from)) => {
                let t = started.elapsed().as_secs_f32() / CLOSE.as_secs_f32();
                (from * (1. - ease_out_cubic(t)), t >= 1.)
            }
            None => (self.opened.map_or(0., |opened| ease_out_cubic(opened.elapsed().as_secs_f32() / OPEN.as_secs_f32())), false),
        }
    }

    /// Whether frames are needed for an animation.
    pub fn animating(&self) -> bool {
        self.closing.is_some() || self.opened.is_none_or(|opened| opened.elapsed() < OPEN) || self.settle.is_some()
    }

    /// The thumbnail was looked up on screen: grow out of it from now on.
    /// Until then nothing is drawn, so no frame shows another box.
    pub fn set_from(&mut self, from: Option<Rectangle>) {
        self.from = from;
        if self.closing.is_none() { self.opened = Some(Instant::now()); }
    }

    /// Whether the thumbnail was looked up, so the image can be drawn.
    pub fn located(&self) -> bool { self.opened.is_some() }

    pub fn close(&mut self) {
        if self.closing.is_none() { self.closing = Some((Instant::now(), self.progress().0)); }
    }

    pub fn closing(&self) -> bool { self.closing.is_some() }

    /// Advance a spring-back.
    pub fn tick(&mut self) {
        let Some((start, from, to)) = self.settle else { return; };
        let t = start.elapsed().as_secs_f32() / SETTLE.as_secs_f32();
        if t >= 1. { (self.scale, self.origin) = to; self.settle = None; return; }
        let e = ease_out_cubic(t);
        self.scale = lerp(from.0, to.0, e);
        self.origin = Point::new(lerp(from.1.x, to.1.x, e), lerp(from.1.y, to.1.y, e));
    }

    fn scale_about(&mut self, scale: f32, at: Point) {
        let ratio = scale / self.scale;
        self.origin = Point::new(at.x - (at.x - self.origin.x) * ratio, at.y - (at.y - self.origin.y) * ratio);
        self.scale = scale;
    }

    /// Zoom by `factor` towards `at`, within the limits (wheel and Cmd-scroll).
    pub fn zoom(&mut self, factor: f32, at: Point) {
        let Some(fit) = self.fit else { return; };
        if self.closing.is_some() || !factor.is_finite() || factor <= 0. { return; }
        self.settle = None;
        let scale = (self.scale * factor).clamp(1., self.max_scale);
        if scale == self.scale { return; }
        self.scale_about(scale, at);
        self.clamp(fit);
    }

    /// A trackpad pinch. Past the limits it resists, and springs back at the end.
    pub fn pinch(&mut self, step: Pinch, at: Point) {
        let Some(fit) = self.fit else { return; };
        if self.closing.is_some() { return; }
        match step {
            Pinch::Begin => self.settle = None,
            Pinch::Change(magnification) => {
                self.settle = None;
                let beyond = self.scale < 1. || self.scale > self.max_scale;
                let factor = 1. + magnification * if beyond { 0.3 } else { 1. };
                if !factor.is_finite() || factor <= 0. { return; }
                let scale = (self.scale * factor).clamp(0.5, self.max_scale * 1.5);
                self.scale_about(scale, at);
                self.clamp(fit);
            }
            Pinch::End => {
                let from = (self.scale, self.origin);
                let mut target = self.clone();
                let scale = self.scale.clamp(1., self.max_scale);
                if scale != self.scale { target.scale_about(scale, at); }
                target.clamp(fit);
                let to = (target.scale, target.origin);
                if to != from { self.settle = Some((Instant::now(), from, to)); }
            }
        }
    }

    /// The range the image's top-left may take on each axis: covering the
    /// window where the image is larger, centered on the fit where smaller.
    fn range(&self, fit: Rectangle) -> ((f32, f32), (f32, f32)) {
        let (width, height) = (fit.width * self.scale, fit.height * self.scale);
        let axis = |length: f32, window: f32, center: f32| {
            if length <= window { (center - length / 2., center - length / 2.) } else { (window - length, 0.) }
        };
        let center = fit.center();
        (axis(width, self.window.width, center.x), axis(height, self.window.height, center.y))
    }

    fn clamp(&mut self, fit: Rectangle) {
        let ((x0, x1), (y0, y1)) = self.range(fit);
        self.origin = Point::new(self.origin.x.clamp(x0, x1), self.origin.y.clamp(y0, y1));
    }

    pub fn zoomed(&self) -> bool { self.scale > 1.001 }

    /// Move to an unclamped position: past the edges the image follows with
    /// growing resistance, as in iOS.
    fn pan_to(&mut self, raw: Point, fit: Rectangle) {
        let ((x0, x1), (y0, y1)) = self.range(fit);
        let band = |value: f32, low: f32, high: f32, limit: f32| {
            let resist = |over: f32| limit * (1. - 1. / (over * 0.55 / limit + 1.));
            if value < low { low - resist(low - value) } else if value > high { high + resist(value - high) } else { value }
        };
        self.origin = Point::new(band(raw.x, x0, x1, self.window.width * 0.25), band(raw.y, y0, y1, self.window.height * 0.25));
    }

    /// Fingers touched the trackpad: a new pan may start.
    pub fn touch(&mut self) { self.absorb = false; }

    /// Ease back inside the edges after a pan.
    pub fn end_pan(&mut self) {
        let Some(fit) = self.fit else { return; };
        self.pan = None;
        let from = (self.scale, self.origin);
        let mut target = self.clone();
        target.clamp(fit);
        if target.origin != self.origin {
            self.settle = Some((Instant::now(), from, (self.scale, target.origin)));
            self.absorb = true;
        }
    }

    /// Momentum after the fingers lifted. Reaching an edge bounces back
    /// right away and drops the rest, as in iOS, instead of holding the image
    /// stretched until the momentum dies out.
    pub fn momentum(&mut self, delta: Vector) {
        if self.absorb { return; }
        self.pan(delta);
        let Some(fit) = self.fit else { return; };
        let mut inside = self.clone();
        inside.clamp(fit);
        if inside.origin != self.origin { self.end_pan(); }
    }

    /// Two-finger scrolling pans, past the edges with resistance.
    pub fn pan(&mut self, delta: Vector) {
        let Some(fit) = self.fit else { return; };
        if self.closing.is_some() { return; }
        self.settle = None;
        let raw = self.pan.unwrap_or(self.origin) + delta;
        self.pan = Some(raw);
        self.pan_to(raw, fit);
    }

    pub fn press(&mut self, at: Point) { self.press = Some((at, self.origin, false)); }

    /// Drag to pan, past the edges with resistance.
    pub fn drag(&mut self, at: Point) {
        self.pointer = at;
        let Some((start, origin, moved)) = self.press.as_mut() else { return; };
        let delta = at - *start;
        if !*moved && delta.x.abs() + delta.y.abs() < 4. { return; }
        *moved = true;
        let origin = *origin;
        if let Some(fit) = self.fit && self.closing.is_none() {
            self.settle = None;
            self.pan_to(origin + delta, fit);
        }
    }

    /// End a press; true when it was a click rather than a drag.
    pub fn release(&mut self) -> bool {
        let click = self.press.take().is_some_and(|(_, _, moved)| !moved);
        if !click { self.end_pan(); }
        click
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Lightbox {
        let mut lightbox = Lightbox::new("https://example.org/a.png".into());
        lightbox.set_from(None);
        lightbox.layout(Size::new(1000., 700.), 800, 600);
        lightbox
    }

    #[test]
    fn the_lightbox_fits_large_images_and_does_not_enlarge_small_ones() {
        let window = Size::new(1000., 800.);
        let big = fitted(window, 4000, 2000);
        assert_eq!(big.size(), Size::new(920., 460.));
        assert!(big.x >= 40. && big.y >= 40. && big.y + big.height <= 800. - 44.);
        assert_eq!(fitted(window, 200, 100).size(), Size::new(200., 100.));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer_and_never_shrinks_below_fit() {
        let mut lightbox = open();
        let fit = lightbox.rect().unwrap();
        let at = Point::new(300., 200.);
        let fraction = ((at.x - fit.x) / fit.width, (at.y - fit.y) / fit.height);
        lightbox.zoom(2., at);
        let after = lightbox.rect().unwrap();
        assert_eq!(after.size(), Size::new(fit.width * 2., fit.height * 2.));
        let moved = ((at.x - after.x) / after.width, (at.y - after.y) / after.height);
        assert!((fraction.0 - moved.0).abs() < 1e-3 && (fraction.1 - moved.1).abs() < 1e-3);
        lightbox.zoom(0.01, at);
        assert_eq!(lightbox.rect().unwrap(), fit);
        assert!(!lightbox.zoomed());
        // A pinch may go past the limit, then springs back to the fit.
        lightbox.pinch(Pinch::Begin, at);
        lightbox.pinch(Pinch::Change(-0.4), at);
        assert!(lightbox.scale < 1.);
        lightbox.pinch(Pinch::End, at);
        let (_, _, to) = lightbox.settle.expect("springs back");
        assert_eq!(to.0, 1.);
    }

    #[test]
    fn a_flick_into_an_edge_bounces_back_at_once() {
        let mut lightbox = open();
        lightbox.zoom(3., Point::new(500., 350.));
        lightbox.touch();
        lightbox.pan(Vector::new(10., 0.));
        lightbox.end_pan();
        assert!(lightbox.settle.is_none(), "lifted inside the edges");
        // Momentum carries it past the left edge: it bounces back at once.
        for _ in 0..200 { lightbox.momentum(Vector::new(40., 0.)); }
        let (_, _, to) = lightbox.settle.expect("bouncing back");
        assert_eq!(to.1.x, 0.);
        assert!(lightbox.rect().unwrap().x < 30., "only a small overshoot");
    }

    #[test]
    fn zoomed_images_pan_within_the_window_and_clicks_still_close() {
        let mut lightbox = open();
        lightbox.zoom(3., Point::new(500., 350.));
        lightbox.press(Point::new(500., 350.));
        lightbox.drag(Point::new(5000., 5000.));
        let pulled = lightbox.rect().unwrap().position();
        assert!(pulled.x > 0. && pulled.x < 250., "dragged past the edge, with resistance");
        assert!(!lightbox.release(), "a drag is not a click");
        let (_, _, to) = lightbox.settle.expect("eases back after the drag");
        assert_eq!(to.1, Point::ORIGIN, "back to the window edge");
        lightbox.settle = None;
        lightbox.origin = to.1;
        lightbox.pan(Vector::new(-10000., -10000.));
        let rect = lightbox.rect().unwrap();
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        assert!(right < 1000. && right > 1000. - 250., "past the edge, with resistance: {right}");
        assert!(bottom < 700. && bottom > 700. - 175.);
        lightbox.end_pan();
        let (_, _, to) = lightbox.settle.expect("eases back");
        lightbox.settle = None;
        lightbox.origin = to.1;
        let rect = lightbox.rect().unwrap();
        assert_eq!((rect.x + rect.width, rect.y + rect.height), (1000., 700.));
        lightbox.press(Point::new(10., 10.));
        lightbox.drag(Point::new(12., 11.));
        assert!(lightbox.release(), "a small wobble is still a click");
    }
}
