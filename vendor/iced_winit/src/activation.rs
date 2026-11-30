//! Window activation timeline (Snack local change), to find why the window
//! sometimes appears late after Cmd-Tab.
//!
//! Logged under the `snack::activation` target:
//!
//! - debug: focus and occlusion changes, the first redraw request and the
//!   first presented frame after gaining focus, with timings.
//! - warn: any main-thread call into the event loop that took 50 ms or more
//!   (macOS cannot finish activating the window meanwhile), and any frame
//!   that waited 50 ms or more for a free drawable.
//!
//! Run with `RUST_LOG=snack::activation=debug` to see all of it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const STALL: Duration = Duration::from_millis(50);

struct State {
    focused: bool,
    occluded: bool,
    focused_at: Option<Instant>,
    redraw_logged: bool,
    frame_logged: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    focused: false,
    occluded: false,
    focused_at: None,
    redraw_logged: true,
    frame_logged: true,
});

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A raw window event, as winit delivers it on the main thread.
pub fn window_event(event: &winit::event::WindowEvent) {
    use winit::event::WindowEvent;
    let mut s = state();
    match event {
        WindowEvent::Focused(focused) => {
            s.focused = *focused;
            if *focused {
                s.focused_at = Some(Instant::now());
                s.redraw_logged = false;
                s.frame_logged = false;
            }
            log::debug!(target: "snack::activation", "focused={focused} occluded={}", s.occluded);
        }
        WindowEvent::Occluded(occluded) => {
            s.occluded = *occluded;
            let since = s.focused_at.map(|at| format!(" ({:.1} ms after focus)", ms(at.elapsed()))).unwrap_or_default();
            log::debug!(target: "snack::activation", "occluded={occluded} focused={}{since}", s.focused);
        }
        WindowEvent::RedrawRequested if !s.redraw_logged => {
            s.redraw_logged = true;
            if let Some(at) = s.focused_at {
                log::debug!(target: "snack::activation", "first redraw request {:.1} ms after focus (occluded={})", ms(at.elapsed()), s.occluded);
            }
        }
        _ => {}
    }
}

/// A short name for what the event loop is handling.
pub fn label(event: &winit::event::Event<impl Sized>) -> &'static str {
    use winit::event::{Event, WindowEvent};
    match event {
        Event::NewEvents(_) => "new events",
        Event::AboutToWait => "about to wait",
        Event::UserEvent(_) => "action",
        Event::WindowEvent { event, .. } => match event {
            WindowEvent::RedrawRequested => "redraw",
            WindowEvent::Focused(_) => "focus change",
            WindowEvent::Occluded(_) => "occlusion change",
            WindowEvent::Resized(_) => "resize",
            WindowEvent::ScaleFactorChanged { .. } => "scale factor change",
            WindowEvent::KeyboardInput { .. } => "key",
            WindowEvent::ModifiersChanged(_) => "modifiers",
            WindowEvent::CursorMoved { .. } => "cursor move",
            WindowEvent::MouseInput { .. } => "click",
            WindowEvent::MouseWheel { .. } => "scroll",
            _ => "window event",
        },
        _ => "event",
    }
}

/// Warns when a call into the event loop blocked the main thread.
pub struct Timer {
    label: &'static str,
    start: Instant,
}

impl Timer {
    pub fn start(label: &'static str) -> Self {
        Self { label, start: Instant::now() }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let took = self.start.elapsed();
        if took >= STALL {
            let s = state();
            log::warn!(
                target: "snack::activation",
                "main thread blocked {:.0} ms handling {} (focused={}, occluded={})",
                ms(took), self.label, s.focused, s.occluded
            );
        }
    }
}

/// A frame was presented (or failed to present).
pub fn presented(present_start: Instant, acquired: Option<Instant>, ok: bool) {
    let mut s = state();
    let wait = acquired.map(|at| at.saturating_duration_since(present_start));
    let total = present_start.elapsed();
    if let Some(wait) = wait.filter(|wait| *wait >= STALL) {
        log::warn!(
            target: "snack::activation",
            "waited {:.0} ms for a drawable (focused={}, occluded={})",
            ms(wait), s.focused, s.occluded
        );
    }
    if !s.frame_logged {
        s.frame_logged = true;
        if let Some(at) = s.focused_at {
            log::debug!(
                target: "snack::activation",
                "first frame after focus: done {:.1} ms after focus; drawable wait {}; present {:.1} ms; ok={ok} occluded={}",
                ms(at.elapsed()),
                wait.map(|wait| format!("{:.1} ms", ms(wait))).unwrap_or_else(|| "n/a".into()),
                ms(total),
                s.occluded
            );
        }
    }
}
