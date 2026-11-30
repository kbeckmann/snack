//! Trackpad gesture details that iced's events do not carry (Snack local
//! change): pinch-to-zoom steps, and the phase of the latest scroll event
//! (fingers down, moving, lifted, or momentum after the lift).
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::futures::futures::channel::mpsc;

/// One step of a pinch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pinch {
    /// Fingers started pinching.
    Begin,
    /// Relative change, e.g. 0.02 = 2% larger.
    Change(f32),
    /// Fingers lifted.
    End,
}

/// The phase of a scroll event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelPhase {
    /// Fingers touched the trackpad.
    Started,
    /// Scrolling with fingers down (and mouse wheels).
    Moved,
    /// Fingers lifted.
    Ended,
    /// Momentum scrolling after the fingers lifted.
    Momentum,
    /// Momentum scrolling stopped.
    MomentumEnded,
}

struct Wheel { at: Instant, x: f32, y: f32, phase: WheelPhase }

#[derive(Default)]
struct Wheels {
    queue: VecDeque<Wheel>,
    /// Inside momentum scrolling.
    momentum: bool,
    /// When the fingers last lifted.
    lifted: Option<Instant>,
}

static WHEELS: Mutex<Option<Wheels>> = Mutex::new(None);
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

static PINCH: Mutex<Option<mpsc::UnboundedSender<Pinch>>> = Mutex::new(None);

/// Record a scroll event as it arrives, before iced batches events.
pub(crate) fn wheel(x: f32, y: f32, phase: winit::event::TouchPhase, scale_factor: f32) {
    use winit::event::TouchPhase;
    SCALE.store(scale_factor.to_bits(), Ordering::Relaxed);
    let Ok(mut wheels) = WHEELS.lock() else { return; };
    let wheels = wheels.get_or_insert_with(Wheels::default);
    let now = Instant::now();
    // winit reports momentum with the same Started/Ended phases as touches.
    // macOS starts momentum right after the fingers lift.
    let phase = match phase {
        TouchPhase::Started if wheels.lifted.is_some_and(|lifted| now.duration_since(lifted) < Duration::from_millis(80)) => {
            wheels.momentum = true;
            WheelPhase::Momentum
        }
        TouchPhase::Started => { wheels.momentum = false; WheelPhase::Started }
        TouchPhase::Moved if wheels.momentum => WheelPhase::Momentum,
        TouchPhase::Moved => WheelPhase::Moved,
        TouchPhase::Ended | TouchPhase::Cancelled if wheels.momentum => { wheels.momentum = false; WheelPhase::MomentumEnded }
        TouchPhase::Ended | TouchPhase::Cancelled => { wheels.lifted = Some(now); WheelPhase::Ended }
    };
    wheels.queue.retain(|wheel| now.duration_since(wheel.at) < Duration::from_millis(500));
    if wheels.queue.len() >= 256 { let _ = wheels.queue.pop_front(); }
    wheels.queue.push_back(Wheel { at: now, x, y, phase });
}

/// The phase of the scroll event with this delta, as it arrived. Call it
/// once for each `WheelScrolled` event with pixel deltas, in order.
pub fn wheel_phase(x: f32, y: f32) -> WheelPhase {
    let Ok(mut wheels) = WHEELS.lock() else { return WheelPhase::Moved; };
    let Some(wheels) = wheels.as_mut() else { return WheelPhase::Moved; };
    let Some(index) = wheels.queue.iter().position(|wheel| wheel.x == x && wheel.y == y) else { return WheelPhase::Moved; };
    let phase = wheels.queue[index].phase;
    let _ = wheels.queue.drain(..=index);
    phase
}

/// The window's scale factor: scroll deltas are in physical pixels.
pub fn scale_factor() -> f32 { f32::from_bits(SCALE.load(Ordering::Relaxed)) }

pub(crate) fn pinch(delta: f64, phase: winit::event::TouchPhase) {
    let step = match phase {
        winit::event::TouchPhase::Started => Pinch::Begin,
        winit::event::TouchPhase::Moved => Pinch::Change(delta as f32),
        winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => Pinch::End,
    };
    if let Ok(mut sender) = PINCH.lock() {
        if let Some(tx) = sender.as_ref() {
            if tx.unbounded_send(step).is_err() { *sender = None; }
        }
    }
}

/// Receive pinch steps. A new receiver replaces the previous one.
pub fn pinches() -> mpsc::UnboundedReceiver<Pinch> {
    let (tx, rx) = mpsc::unbounded();
    if let Ok(mut sender) = PINCH.lock() { *sender = Some(tx); }
    rx
}
