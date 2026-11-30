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
    pub context: crate::uuid::Uuid,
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

/// A vertical stack whose children keep their widget state by key.
///
/// iced's keyed column only handles a single contiguous insertion or removal
/// and otherwise pairs states by position. A moving window adds rows at one
/// edge and drops them at the other in the same frame (every frame of a live
/// resize), which handed each row another row's state: text was re-shaped
/// from scratch and in-progress interactions were lost.
pub(crate) fn rows<'a>(children: Vec<(u64, Element<'a, Message>)>, spacing: f32) -> Element<'a, Message> {
    let (keys, children) = children.into_iter().unzip();
    Element::new(Rows { keys, children, spacing })
}

struct Rows<'a> {
    keys: Vec<u64>,
    children: Vec<Element<'a, Message>>,
    spacing: f32,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Rows<'_> {
    fn tag(&self) -> iced::advanced::widget::tree::Tag { iced::advanced::widget::tree::Tag::of::<Vec<u64>>() }
    fn state(&self) -> iced::advanced::widget::tree::State { iced::advanced::widget::tree::State::new(self.keys.clone()) }
    fn children(&self) -> Vec<Tree> { self.children.iter().map(Tree::new).collect() }
    fn diff(&self, tree: &mut Tree) {
        let old_keys = std::mem::replace(tree.state.downcast_mut::<Vec<u64>>(), self.keys.clone());
        let mut old: HashMap<u64, Tree> = old_keys.into_iter().zip(std::mem::take(&mut tree.children)).collect();
        tree.children = self.keys.iter().zip(&self.children).map(|(key, child)| match old.remove(key) {
            Some(mut state) => { state.diff(child.as_widget()); state }
            None => Tree::new(child.as_widget()),
        }).collect();
    }
    fn size(&self) -> Size<Length> { Size::new(Length::Fill, Length::Shrink) }
    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::flex::resolve(layout::flex::Axis::Vertical, renderer, limits, Length::Fill, Length::Shrink,
            iced::Padding::ZERO, self.spacing, iced::Alignment::Start, &mut self.children, &mut tree.children)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((child, state), layout) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                child.as_widget_mut().operate(state, layout, renderer, operation);
            }
        });
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor,
        renderer: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        for ((child, state), layout) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            child.as_widget_mut().update(state, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor,
        viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        self.children.iter().zip(&tree.children).zip(layout.children())
            .map(|((child, state), layout)| child.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer))
            .max().unwrap_or_default()
    }
    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme,
        style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        // The overscan rows are laid out but need not be drawn.
        for ((child, state), layout) in self.children.iter().zip(&tree.children).zip(layout.children()) {
            if layout.bounds().intersects(viewport) {
                child.as_widget().draw(state, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &iced::Renderer,
        viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_their_own_state_when_the_window_moves_at_both_ends() {
        // A leaf whose tree state records the key it was created for.
        struct Leaf(u64);
        impl Widget<Message, iced::Theme, iced::Renderer> for Leaf {
            fn tag(&self) -> iced::advanced::widget::tree::Tag { iced::advanced::widget::tree::Tag::of::<u64>() }
            fn state(&self) -> iced::advanced::widget::tree::State { iced::advanced::widget::tree::State::new(self.0) }
            fn size(&self) -> Size<Length> { Size::new(Length::Fill, Length::Shrink) }
            fn layout(&mut self, _: &mut Tree, _: &iced::Renderer, _: &layout::Limits) -> layout::Node { layout::Node::new(Size::new(10.0, 10.0)) }
            fn draw(&self, _: &Tree, _: &mut iced::Renderer, _: &iced::Theme, _: &renderer::Style, _: Layout<'_>, _: mouse::Cursor, _: &Rectangle) {}
        }
        let build = |keys: &[u64]| rows(keys.iter().map(|&key| (key, Element::new(Leaf(key)))).collect(), 2.0);
        let mut tree = Tree::new(&build(&[1, 2, 3, 4, 5]));
        // Drop two at the top and add two at the bottom, as a resize does.
        for keys in [&[3, 4, 5, 6, 7][..], &[2, 3, 4, 5, 6, 7, 8], &[9, 5]] {
            tree.diff(&build(keys));
            let states: Vec<u64> = tree.children.iter().map(|child| *child.state.downcast_ref::<u64>()).collect();
            assert_eq!(states, keys, "each row must keep the state created for its own key");
        }
    }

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
