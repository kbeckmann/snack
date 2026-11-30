//! Animated GIFs: iced draws only an image's first frame, so frames are
//! decoded once (see `media::Frames`) and the current one is picked by time.
use std::time::{ Duration, Instant };

use iced::widget::image::Handle;

pub struct Animation {
    handles: Vec<Handle>,
    /// When each frame ends, from the start of a loop.
    ends: Vec<Duration>,
    start: Instant,
    /// The shortest frame, which sets how often to redraw.
    pub shortest: Duration,
}

impl Animation {
    pub fn new(frames: &crate::media::Frames) -> Self {
        let mut total = Duration::ZERO;
        let mut ends = Vec::with_capacity(frames.frames.len());
        let mut handles = Vec::with_capacity(frames.frames.len());
        for (pixels, delay) in &frames.frames {
            handles.push(Handle::from_rgba(frames.width, frames.height, pixels.as_ref().clone()));
            total += *delay;
            ends.push(total);
        }
        let shortest = frames.frames.iter().map(|(_, delay)| *delay).min().unwrap_or(Duration::from_millis(100));
        Self { handles, ends, start: Instant::now(), shortest }
    }

    /// The frame to show now.
    pub fn current(&self) -> Handle {
        let total = self.ends.last().copied().unwrap_or_default();
        if total.is_zero() { return self.handles[0].clone(); }
        let at = Duration::from_nanos((self.start.elapsed().as_nanos() % total.as_nanos()) as u64);
        let index = self.ends.iter().position(|end| at < *end).unwrap_or(0);
        self.handles[index].clone()
    }
}
