//! Build only the transcript rows near the viewport.
//!
//! iced rebuilds, lays out, routes events through and drops the whole view on
//! every update, so a 300-message backlog cost ~40% of the main thread's busy
//! time while typing, although only a few dozen rows are ever visible. Rows
//! outside the viewport (plus overscan) are replaced by two spacers whose
//! heights come from each row's last measured layout, or an estimate.
//!
//! The transcript is bottom-anchored and its scroll offset is measured from
//! the end, so everything here works in "distance from the bottom". A wrong
//! estimate above the viewport therefore cannot move the visible rows.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::Message;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer, widget::{Operation, Tree}};
use iced::{Element, Event, Length, Rectangle, Size, Vector, mouse};

/// Last laid-out height of each row, keyed by row and by the transcript width
/// it was laid out at (wrapping depends on it).
#[derive(Clone, Default)]
pub(crate) struct HeightCache(Arc<Mutex<HashMap<u64, (f32, f32)>>>);

impl HeightCache {
    pub(crate) fn get(&self, key: u64, width: f32) -> Option<f32> {
        let cache = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        cache.get(&key).filter(|(w, _)| (*w - width).abs() < 0.5).map(|(_, h)| *h)
    }

    fn put(&self, key: u64, width: f32, height: f32) {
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
    pub context: uuid::Uuid,
    /// Distance from the end of the content to the bottom of the viewport.
    pub offset_from_bottom: f32,
    pub height: f32,
}

/// Height assumed for the viewport before the first scroll report.
pub(crate) const DEFAULT_VIEWPORT: f32 = 1600.0;

/// The rows to build, as a half-open range `[start, end)` over `heights`
/// (top to bottom), for a viewport `offset_from_bottom` above the end of the
/// content. Rows within `overscan` of the viewport are included.
pub(crate) fn window(heights: &[f32], spacing: f32, offset_from_bottom: f32, viewport: f32, overscan: f32) -> (usize, usize) {
    let low = (offset_from_bottom - overscan).max(0.0);
    let high = offset_from_bottom + viewport + overscan;
    let (mut start, mut end) = (heights.len(), 0);
    let mut below = 0.0; // distance from the content's end to this row's bottom
    for index in (0..heights.len()).rev() {
        let above = below + heights[index];
        if above >= low && below <= high {
            start = start.min(index);
            end = end.max(index + 1);
        }
        if below > high { break; }
        below = above + spacing;
    }
    if start >= end { return (heights.len().saturating_sub(1), heights.len()); }
    (start, end)
}

/// Total height `heights[range]` occupies in a column with `spacing`.
pub(crate) fn span(heights: &[f32], spacing: f32) -> f32 {
    if heights.is_empty() { return 0.0; }
    heights.iter().sum::<f32>() + spacing * (heights.len() - 1) as f32
}

/// Record `content`'s laid-out height under `key` at transcript `width`.
pub(crate) fn measured<'a>(content: Element<'a, Message>, key: u64, width: f32, cache: &HeightCache) -> Element<'a, Message> {
    Element::new(Measured { content, key, width, cache: cache.clone() })
}

struct Measured<'a> {
    content: Element<'a, Message>,
    key: u64,
    width: f32,
    cache: HeightCache,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Measured<'_> {
    fn children(&self) -> Vec<Tree> { vec![Tree::new(&self.content)] }
    fn diff(&self, tree: &mut Tree) { tree.diff_children(std::slice::from_ref(&self.content)); }
    fn size(&self) -> Size<Length> { self.content.as_widget().size() }
    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        self.cache.put(self.key, self.width, node.size().height);
        node
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor,
        renderer: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor,
        viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme,
        style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &iced::Renderer,
        viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_covers_the_viewport_from_the_bottom_plus_overscan() {
        // Ten 100 px rows, no spacing: row 9 is the bottom one.
        let heights = [100.0; 10];
        assert_eq!(window(&heights, 0.0, 0.0, 250.0, 0.0), (7, 10));
        assert_eq!(window(&heights, 0.0, 0.0, 250.0, 100.0), (6, 10));
        // Scrolled up 420 px: the viewport spans 420..670 from the bottom.
        assert_eq!(window(&heights, 0.0, 420.0, 250.0, 0.0), (3, 6));
        // Past the top: clamps to the first rows.
        let (start, end) = window(&heights, 0.0, 5000.0, 250.0, 0.0);
        assert!(start < end && end <= heights.len());
    }

    #[test]
    fn spacing_counts_toward_distance_and_spans_reassemble_the_column() {
        let heights = [10.0, 20.0, 30.0, 40.0];
        let (start, end) = window(&heights, 2.0, 0.0, 45.0, 0.0);
        assert_eq!((start, end), (2, 4));
        // Spacers replace the rows outside the window without changing the
        // total content height: span(all) == span(above) + gap + span(window) ...
        let total = span(&heights, 2.0);
        let rebuilt = span(&heights[..start], 2.0) + 2.0 + span(&heights[start..end], 2.0);
        assert_eq!(total, rebuilt);
        assert_eq!(span(&[], 2.0), 0.0);
    }

    #[test]
    fn an_empty_or_tiny_transcript_builds_every_row() {
        assert_eq!(window(&[], 2.0, 0.0, 500.0, 500.0), (0, 0));
        assert_eq!(window(&[30.0, 30.0], 2.0, 0.0, 500.0, 500.0), (0, 2));
    }

    #[test]
    fn heights_are_reused_only_at_the_width_they_were_measured() {
        let cache = HeightCache::default();
        cache.put(7, 800.0, 42.0);
        assert_eq!(cache.get(7, 800.2), Some(42.0));
        assert_eq!(cache.get(7, 640.0), None);
        assert_eq!(cache.get(8, 800.0), None);
    }
}
