//! What the state remembers about the transcript's layout; see `ui::virtual_rows`.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Last laid-out height of each row, keyed by row and by the transcript width
/// it was laid out at (wrapping depends on it).
#[derive(Clone, Default)]
pub(crate) struct HeightCache(Arc<Mutex<HashMap<u64, (f32, f32)>>>);

impl HeightCache {
    pub(crate) fn get(&self, key: u64, width: f32) -> Option<f32> {
        let cache = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        cache.get(&key).filter(|(w, _)| (*w - width).abs() < 0.5).map(|(_, h)| *h)
    }

    pub(crate) fn put(&self, key: u64, width: f32, height: f32) {
        let mut cache = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        // Bounded: rows of conversations no longer loaded are re-estimated.
        if cache.len() >= 20_000 { cache.clear(); }
        cache.insert(key, (width, height));
    }
}

/// Where the transcript viewport is, as last reported by its scrollable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Viewport {
    /// The transcript this belongs to (the conversation's composer id).
    pub context: crate::uuid::Uuid,
    /// Distance from the end of the content to the bottom of the viewport.
    pub offset_from_bottom: f32,
    pub height: f32,
}
