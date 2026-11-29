//! Draw and edit text.
use crate::core::text::editor::{
    self, Action, Cursor, Direction, Edit, Motion, Position, Selection,
};
use crate::core::text::highlighter::{self, Highlighter};
use crate::core::text::{LineHeight, Wrapping};
use crate::core::{Font, Pixels, Point, Rectangle, Size};
use crate::text;

use cosmic_text::Edit as _;

use std::borrow::Cow;
use std::fmt;
use std::sync::{self, Arc, RwLock};

/// A multi-line text editor.
#[derive(Debug, PartialEq)]
pub struct Editor(Option<Arc<Internal>>);

struct Internal {
    editor: cosmic_text::Editor<'static>,
    selection: RwLock<Option<Selection>>,
    font: Font,
    bounds: Size,
    topmost_line_changed: Option<usize>,
    version: text::Version,
    /// Snack local change: the caret's x to aim for while moving up and
    /// down, kept across rows that are too short to reach it.
    goal_x: Option<f32>,
}

impl Editor {
    /// Creates a new empty [`Editor`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the buffer of the [`Editor`].
    pub fn buffer(&self) -> &cosmic_text::Buffer {
        buffer_from_editor(&self.internal().editor)
    }

    /// Creates a [`Weak`] reference to the [`Editor`].
    ///
    /// This is useful to avoid cloning the [`Editor`] when
    /// referential guarantees are unnecessary. For instance,
    /// when creating a rendering tree.
    pub fn downgrade(&self) -> Weak {
        let editor = self.internal();

        Weak {
            raw: Arc::downgrade(editor),
            bounds: editor.bounds,
        }
    }

    fn internal(&self) -> &Arc<Internal> {
        self.0
            .as_ref()
            .expect("Editor should always be initialized")
    }

    fn with_internal_mut<T>(
        &mut self,
        f: impl FnOnce(&mut Internal) -> T,
    ) -> T {
        let editor =
            self.0.take().expect("Editor should always be initialized");

        // TODO: Handle multiple strong references somehow
        let mut internal = Arc::try_unwrap(editor)
            .expect("Editor cannot have multiple strong references");

        // Clear cursor cache
        let _ = internal
            .selection
            .write()
            .expect("Write to cursor cache")
            .take();

        let result = f(&mut internal);

        self.0 = Some(Arc::new(internal));

        result
    }
}

impl editor::Editor for Editor {
    type Font = Font;

    fn with_text(text: &str) -> Self {
        let mut buffer = cosmic_text::Buffer::new_empty(cosmic_text::Metrics {
            font_size: 1.0,
            line_height: 1.0,
        });

        let mut font_system =
            text::font_system().write().expect("Write font system");

        buffer.set_text(
            font_system.raw(),
            text,
            &cosmic_text::Attrs::new(),
            cosmic_text::Shaping::Advanced,
            None,
        );

        Editor(Some(Arc::new(Internal {
            editor: cosmic_text::Editor::new(buffer),
            version: font_system.version(),
            ..Default::default()
        })))
    }

    fn is_empty(&self) -> bool {
        let buffer = self.buffer();

        buffer.lines.is_empty()
            || (buffer.lines.len() == 1 && buffer.lines[0].text().is_empty())
    }

    fn line(&self, index: usize) -> Option<editor::Line<'_>> {
        self.buffer().lines.get(index).map(|line| editor::Line {
            text: Cow::Borrowed(line.text()),
            ending: match line.ending() {
                cosmic_text::LineEnding::Lf => editor::LineEnding::Lf,
                cosmic_text::LineEnding::CrLf => editor::LineEnding::CrLf,
                cosmic_text::LineEnding::Cr => editor::LineEnding::Cr,
                cosmic_text::LineEnding::LfCr => editor::LineEnding::LfCr,
                cosmic_text::LineEnding::None => editor::LineEnding::None,
            },
        })
    }

    fn line_count(&self) -> usize {
        self.buffer().lines.len()
    }

    fn copy(&self) -> Option<String> {
        self.internal().editor.copy_selection()
    }

    fn selection(&self) -> editor::Selection {
        let internal = self.internal();

        if let Ok(Some(cursor)) = internal.selection.read().as_deref() {
            return cursor.clone();
        }

        let cursor = internal.editor.cursor();
        let buffer = buffer_from_editor(&internal.editor);

        let cursor = match internal.editor.selection_bounds() {
            Some((start, end)) => {
                let line_height = buffer.metrics().line_height;
                let selected_lines = end.line - start.line + 1;

                let visual_lines_offset =
                    visual_lines_offset(start.line, buffer);

                let regions = buffer
                    .lines
                    .iter()
                    .skip(start.line)
                    .take(selected_lines)
                    .enumerate()
                    .flat_map(|(i, line)| {
                        highlight_line(
                            line,
                            if i == 0 { start.index } else { 0 },
                            if i == selected_lines - 1 {
                                end.index
                            } else {
                                line.text().len()
                            },
                        )
                    })
                    .enumerate()
                    .filter_map(|(visual_line, (x, width))| {
                        if width > 0.0 {
                            Some(Rectangle {
                                x,
                                width,
                                y: (visual_line as i32 + visual_lines_offset)
                                    as f32
                                    * line_height
                                    - buffer.scroll().vertical,
                                height: line_height,
                            })
                        } else {
                            None
                        }
                    })
                    .collect();

                Selection::Range(regions)
            }
            _ => {
                let line_height = buffer.metrics().line_height;

                let visual_lines_offset =
                    visual_lines_offset(cursor.line, buffer);

                // Backport of iced-rs/iced#3491: a caret line without a
                // layout (e.g. outside the viewport after a resize) no longer
                // panics. 0.14's Editor trait cannot return no selection, so
                // the caret is reported at the origin and not cached.
                let Some(layout) = buffer
                    .lines
                    .get(cursor.line)
                    .and_then(|line| line.layout_opt())
                else {
                    return Selection::Caret(Point::ORIGIN);
                };

                let mut lines = layout.iter().enumerate();

                let (visual_line, offset) = lines
                    .find_map(|(i, line)| {
                        let start = line
                            .glyphs
                            .first()
                            .map(|glyph| glyph.start)
                            .unwrap_or(0);
                        let end = line
                            .glyphs
                            .last()
                            .map(|glyph| glyph.end)
                            .unwrap_or(0);

                        let is_cursor_before_start = start > cursor.index;

                        let is_cursor_before_end = match cursor.affinity {
                            cosmic_text::Affinity::Before => {
                                cursor.index <= end
                            }
                            cosmic_text::Affinity::After => cursor.index < end,
                        };

                        if is_cursor_before_start {
                            // Sometimes, the glyph we are looking for is right
                            // between lines. This can happen when a line wraps
                            // on a space.
                            // In that case, we can assume the cursor is at the
                            // end of the previous line.
                            // i is guaranteed to be > 0 because `start` is always
                            // 0 for the first line, so there is no way for the
                            // cursor to be before it.
                            Some((i - 1, layout[i - 1].w))
                        } else if is_cursor_before_end {
                            let offset = line
                                .glyphs
                                .iter()
                                .take_while(|glyph| cursor.index > glyph.start)
                                .map(|glyph| glyph.w)
                                .sum();

                            Some((i, offset))
                        } else {
                            None
                        }
                    })
                    .unwrap_or((
                        layout.len().saturating_sub(1),
                        layout.last().map(|line| line.w).unwrap_or(0.0),
                    ));

                Selection::Caret(Point::new(
                    offset,
                    (visual_lines_offset + visual_line as i32) as f32
                        * line_height
                        - buffer.scroll().vertical,
                ))
            }
        };

        *internal.selection.write().expect("Write to cursor cache") =
            Some(cursor.clone());

        cursor
    }

    fn cursor(&self) -> Cursor {
        let editor = &self.internal().editor;

        let position = {
            let cursor = editor.cursor();

            Position {
                line: cursor.line,
                column: cursor.index,
            }
        };

        let selection = match editor.selection() {
            cosmic_text::Selection::None => None,
            cosmic_text::Selection::Normal(cursor)
            | cosmic_text::Selection::Line(cursor)
            | cosmic_text::Selection::Word(cursor) => Some(Position {
                line: cursor.line,
                column: cursor.index,
            }),
        };

        Cursor {
            position,
            selection,
        }
    }

    fn perform(&mut self, action: Action) {
        let mut font_system =
            text::font_system().write().expect("Write font system");

        self.with_internal_mut(|internal| {
            let editor = &mut internal.editor;

            // Snack local change: typing leaves the caret at the end of a
            // line with `Affinity::After`, which matches no glyph, so
            // cosmic-text placed it on the first visual row and Up went to
            // the start. At a line end the caret is always before its side.
            let vertical = match action {
                Action::Move(Motion::Up) | Action::Select(Motion::Up) => Some(false),
                Action::Move(Motion::Down) | Action::Select(Motion::Down) => Some(true),
                _ => None,
            };
            if vertical.is_none() { internal.goal_x = None; }

            if let Action::Move(_) | Action::Select(_) = action {
                let cursor = editor.cursor();
                let at_end = buffer_from_editor(editor).lines.get(cursor.line)
                    .is_some_and(|line| cursor.index > 0 && cursor.index == line.text().len());
                if at_end && cursor.affinity == cosmic_text::Affinity::After {
                    editor.set_cursor(cosmic_text::Cursor { affinity: cosmic_text::Affinity::Before, ..cursor });
                }
            }

            match action {
                // Snack local change: Up and Down keep the caret's x on screen.
                // cosmic-text keeps a glyph count instead, so the caret drifts
                // sideways, and loses a caret at the end of a wrapped row.
                Action::Move(_) | Action::Select(_) if vertical.is_some() => {
                    let down = vertical == Some(true);
                    let select = matches!(action, Action::Select(_));
                    let bounds = editor.selection_bounds();
                    if select {
                        if bounds.is_none() {
                            let cursor = editor.cursor();
                            editor.set_selection(cosmic_text::Selection::Normal(cursor));
                        }
                    } else if let Some((start, end)) = bounds {
                        // As on macOS: leave from the selection's edge.
                        editor.set_selection(cosmic_text::Selection::None);
                        editor.set_cursor(if down { end } else { start });
                        internal.goal_x = None;
                    }
                    let cursor = editor.cursor();
                    let buffer = buffer_mut_from_editor(editor);
                    if let Some((target, x)) = vertical_motion(buffer, font_system.raw(), cursor, down, internal.goal_x) {
                        internal.goal_x = Some(x);
                        editor.set_cursor(target);
                    }
                    if select && let Some((start, end)) = editor.selection_bounds()
                        && start.line == end.line && start.index == end.index
                    {
                        editor.set_selection(cosmic_text::Selection::None);
                    }
                }
                // Motion events
                Action::Move(motion) => {
                    if let Some((start, end)) = editor.selection_bounds() {
                        editor.set_selection(cosmic_text::Selection::None);

                        match motion {
                            // These motions are performed as-is even when a selection
                            // is present
                            Motion::Home
                            | Motion::End
                            | Motion::DocumentStart
                            | Motion::DocumentEnd => {
                                editor.action(
                                    font_system.raw(),
                                    cosmic_text::Action::Motion(to_motion(
                                        motion,
                                    )),
                                );
                            }
                            // Other motions simply move the cursor to one end of the selection
                            _ => editor.set_cursor(match motion.direction() {
                                Direction::Left => start,
                                Direction::Right => end,
                            }),
                        }
                    } else {
                        editor.action(
                            font_system.raw(),
                            cosmic_text::Action::Motion(to_motion(motion)),
                        );
                    }
                }

                // Selection events
                Action::Select(motion) => {
                    let cursor = editor.cursor();

                    if editor.selection_bounds().is_none() {
                        editor.set_selection(cosmic_text::Selection::Normal(
                            cursor,
                        ));
                    }

                    editor.action(
                        font_system.raw(),
                        cosmic_text::Action::Motion(to_motion(motion)),
                    );

                    // Deselect if selection matches cursor position
                    if let Some((start, end)) = editor.selection_bounds()
                        && start.line == end.line
                        && start.index == end.index
                    {
                        editor.set_selection(cosmic_text::Selection::None);
                    }
                }
                Action::SelectWord => {
                    let cursor = editor.cursor();

                    editor.set_selection(cosmic_text::Selection::Word(cursor));
                }
                Action::SelectLine => {
                    let cursor = editor.cursor();

                    editor.set_selection(cosmic_text::Selection::Line(cursor));
                }
                Action::SelectAll => {
                    let buffer = buffer_from_editor(editor);

                    if buffer.lines.len() > 1
                        || buffer
                            .lines
                            .first()
                            .is_some_and(|line| !line.text().is_empty())
                    {
                        let cursor = editor.cursor();

                        editor.set_selection(cosmic_text::Selection::Normal(
                            cosmic_text::Cursor {
                                line: 0,
                                index: 0,
                                ..cursor
                            },
                        ));

                        editor.action(
                            font_system.raw(),
                            cosmic_text::Action::Motion(
                                cosmic_text::Motion::BufferEnd,
                            ),
                        );
                    }
                }

                // Editing events
                Action::Edit(edit) => {
                    let topmost_line_before_edit = editor
                        .selection_bounds()
                        .map(|(start, _)| start)
                        .unwrap_or_else(|| editor.cursor())
                        .line;

                    match edit {
                        Edit::Insert(c) => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Insert(c),
                            );
                        }
                        Edit::Paste(text) => {
                            editor.insert_string(&text, None);
                        }
                        Edit::Indent => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Indent,
                            );
                        }
                        Edit::Unindent => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Unindent,
                            );
                        }
                        Edit::Enter => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Enter,
                            );
                        }
                        Edit::Backspace => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Backspace,
                            );
                        }
                        Edit::Delete => {
                            editor.action(
                                font_system.raw(),
                                cosmic_text::Action::Delete,
                            );
                        }
                    }

                    let cursor = editor.cursor();
                    let selection_start = editor
                        .selection_bounds()
                        .map(|(start, _)| start)
                        .unwrap_or(cursor);

                    internal.topmost_line_changed = Some(
                        selection_start.line.min(topmost_line_before_edit),
                    );
                }

                // Mouse events
                Action::Click(position) => {
                    editor.action(
                        font_system.raw(),
                        cosmic_text::Action::Click {
                            x: position.x as i32,
                            y: position.y as i32,
                        },
                    );
                }
                Action::Drag(position) => {
                    editor.action(
                        font_system.raw(),
                        cosmic_text::Action::Drag {
                            x: position.x as i32,
                            y: position.y as i32,
                        },
                    );

                    // Deselect if selection matches cursor position
                    if let Some((start, end)) = editor.selection_bounds()
                        && start.line == end.line
                        && start.index == end.index
                    {
                        editor.set_selection(cosmic_text::Selection::None);
                    }
                }
                Action::Scroll { lines } => {
                    // Snack local change: cosmic-text scrolls past the end,
                    // until the last line is at the top. Stop when the last
                    // line reaches the bottom, as native text views do.
                    let buffer = buffer_mut_from_editor(editor);
                    lay_out_all(buffer, font_system.raw());
                    let heights = line_heights(buffer);
                    let viewport = buffer.size().1.unwrap_or(f32::INFINITY);
                    let max = (heights.iter().sum::<f32>() - viewport).max(0.0);
                    let scroll = buffer.scroll();
                    let now = heights.iter().take(scroll.line).sum::<f32>() + scroll.vertical;
                    let mut target = (now + lines as f32 * buffer.metrics().line_height).clamp(0.0, max);
                    let mut line = 0;
                    while line + 1 < heights.len() && target >= heights[line] {
                        target -= heights[line];
                        line += 1;
                    }
                    buffer.set_scroll(cosmic_text::Scroll { line, vertical: target, ..scroll });
                }
            }
        });
    }

    fn move_to(&mut self, cursor: Cursor) {
        self.with_internal_mut(|internal| {
            internal.goal_x = None;
            // TODO: Expose `Affinity`
            internal.editor.set_cursor(cosmic_text::Cursor {
                line: cursor.position.line,
                index: cursor.position.column,
                affinity: cosmic_text::Affinity::Before,
            });

            if let Some(selection) = cursor.selection {
                internal
                    .editor
                    .set_selection(cosmic_text::Selection::Normal(
                        cosmic_text::Cursor {
                            line: selection.line,
                            index: selection.column,
                            affinity: cosmic_text::Affinity::Before,
                        },
                    ));
            }
        });
    }

    fn bounds(&self) -> Size {
        self.internal().bounds
    }

    fn min_bounds(&self) -> Size {
        let internal = self.internal();

        // Snack local change: measure every line, not only the runs from the
        // scroll position down. Otherwise a shrink-sized editor gets smaller
        // as it scrolls, which changes its scroll range, and so on.
        let buffer = buffer_from_editor(&internal.editor);
        let width = buffer.lines.iter().filter_map(|line| line.layout_opt())
            .flatten().fold(0.0f32, |width, run| width.max(run.w));

        Size::new(width, line_heights(buffer).iter().sum())
    }

    fn update(
        &mut self,
        new_bounds: Size,
        new_font: Font,
        new_size: Pixels,
        new_line_height: LineHeight,
        new_wrapping: Wrapping,
        new_highlighter: &mut impl Highlighter,
    ) {
        self.with_internal_mut(|internal| {
            let mut font_system =
                text::font_system().write().expect("Write font system");

            let buffer = buffer_mut_from_editor(&mut internal.editor);

            if font_system.version() != internal.version {
                log::trace!("Updating `FontSystem` of `Editor`...");

                for line in buffer.lines.iter_mut() {
                    line.reset();
                }

                internal.version = font_system.version();
                internal.topmost_line_changed = Some(0);
            }

            if new_font != internal.font {
                log::trace!("Updating font of `Editor`...");

                for line in buffer.lines.iter_mut() {
                    let _ = line.set_attrs_list(cosmic_text::AttrsList::new(
                        &text::to_attributes(new_font),
                    ));
                }

                internal.font = new_font;
                internal.topmost_line_changed = Some(0);
            }

            let metrics = buffer.metrics();
            let new_line_height = new_line_height.to_absolute(new_size);

            if new_size.0 != metrics.font_size
                || new_line_height.0 != metrics.line_height
            {
                log::trace!("Updating `Metrics` of `Editor`...");

                buffer.set_metrics(
                    font_system.raw(),
                    cosmic_text::Metrics::new(new_size.0, new_line_height.0),
                );
            }

            let new_wrap = text::to_wrap(new_wrapping);

            if new_wrap != buffer.wrap() {
                log::trace!("Updating `Wrap` strategy of `Editor`...");

                buffer.set_wrap(font_system.raw(), new_wrap);
            }

            if new_bounds != internal.bounds {
                log::trace!("Updating size of `Editor`...");

                buffer.set_size(
                    font_system.raw(),
                    Some(new_bounds.width),
                    Some(new_bounds.height),
                );

                internal.bounds = new_bounds;
            }

            if let Some(topmost_line_changed) =
                internal.topmost_line_changed.take()
            {
                log::trace!(
                    "Notifying highlighter of line \
                    change: {topmost_line_changed}"
                );

                new_highlighter.change_line(topmost_line_changed);
            }

            internal.editor.shape_as_needed(font_system.raw(), false);

            // Snack local change: lay out every line, not only the visible
            // ones, so the height and scroll range count all rows.
            lay_out_all(buffer_mut_from_editor(&mut internal.editor), font_system.raw());
        });
    }

    fn highlight<H: Highlighter>(
        &mut self,
        font: Self::Font,
        highlighter: &mut H,
        format_highlight: impl Fn(&H::Highlight) -> highlighter::Format<Self::Font>,
    ) {
        let internal = self.internal();
        let buffer = buffer_from_editor(&internal.editor);

        let scroll = buffer.scroll();
        let mut window = (internal.bounds.height / buffer.metrics().line_height)
            .ceil() as i32;

        let last_visible_line = buffer.lines[scroll.line..]
            .iter()
            .enumerate()
            .find_map(|(i, line)| {
                let visible_lines = line.layout_opt()?.len() as i32;

                if window > visible_lines {
                    window -= visible_lines;
                    None
                } else {
                    Some(scroll.line + i)
                }
            })
            .unwrap_or(buffer.lines.len().saturating_sub(1));

        let current_line = highlighter.current_line();

        if current_line > last_visible_line {
            return;
        }

        let editor =
            self.0.take().expect("Editor should always be initialized");

        let mut internal = Arc::try_unwrap(editor)
            .expect("Editor cannot have multiple strong references");

        let mut font_system =
            text::font_system().write().expect("Write font system");

        let attributes = text::to_attributes(font);

        for line in &mut buffer_mut_from_editor(&mut internal.editor).lines
            [current_line..=last_visible_line]
        {
            let mut list = cosmic_text::AttrsList::new(&attributes);

            for (range, highlight) in highlighter.highlight_line(line.text()) {
                let format = format_highlight(&highlight);

                if format.color.is_some() || format.font.is_some() {
                    list.add_span(
                        range,
                        &cosmic_text::Attrs {
                            color_opt: format.color.map(text::to_color),
                            ..if let Some(font) = format.font {
                                text::to_attributes(font)
                            } else {
                                attributes.clone()
                            }
                        },
                    );
                }
            }

            let _ = line.set_attrs_list(list);
        }

        internal.editor.shape_as_needed(font_system.raw(), false);

        self.0 = Some(Arc::new(internal));
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self(Some(Arc::new(Internal::default())))
    }
}

impl PartialEq for Internal {
    fn eq(&self, other: &Self) -> bool {
        self.font == other.font
            && self.bounds == other.bounds
            && buffer_from_editor(&self.editor).metrics()
                == buffer_from_editor(&other.editor).metrics()
    }
}

impl Default for Internal {
    fn default() -> Self {
        Self {
            editor: cosmic_text::Editor::new(cosmic_text::Buffer::new_empty(
                cosmic_text::Metrics {
                    font_size: 1.0,
                    line_height: 1.0,
                },
            )),
            selection: RwLock::new(None),
            font: Font::default(),
            bounds: Size::ZERO,
            topmost_line_changed: None,
            version: text::Version::default(),
            goal_x: None,
        }
    }
}

impl fmt::Debug for Internal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Internal")
            .field("font", &self.font)
            .field("bounds", &self.bounds)
            .finish()
    }
}

/// A weak reference to an [`Editor`].
#[derive(Debug, Clone)]
pub struct Weak {
    raw: sync::Weak<Internal>,
    /// The bounds of the [`Editor`].
    pub bounds: Size,
}

impl Weak {
    /// Tries to update the reference into an [`Editor`].
    pub fn upgrade(&self) -> Option<Editor> {
        self.raw.upgrade().map(Some).map(Editor)
    }
}

impl PartialEq for Weak {
    fn eq(&self, other: &Self) -> bool {
        match (self.raw.upgrade(), other.raw.upgrade()) {
            (Some(p1), Some(p2)) => p1 == p2,
            _ => false,
        }
    }
}

fn highlight_line(
    line: &cosmic_text::BufferLine,
    from: usize,
    to: usize,
) -> impl Iterator<Item = (f32, f32)> + '_ {
    let layout = line.layout_opt().map(Vec::as_slice).unwrap_or_default();

    layout.iter().map(move |visual_line| {
        let start = visual_line
            .glyphs
            .first()
            .map(|glyph| glyph.start)
            .unwrap_or(0);
        let end = visual_line
            .glyphs
            .last()
            .map(|glyph| glyph.end)
            .unwrap_or(0);

        let range = start.max(from)..end.min(to);

        if range.is_empty() {
            (0.0, 0.0)
        } else if range.start == start && range.end == end {
            (0.0, visual_line.w)
        } else {
            let first_glyph = visual_line
                .glyphs
                .iter()
                .position(|glyph| range.start <= glyph.start)
                .unwrap_or(0);

            let mut glyphs = visual_line.glyphs.iter();

            let x =
                glyphs.by_ref().take(first_glyph).map(|glyph| glyph.w).sum();

            let width: f32 = glyphs
                .take_while(|glyph| range.end > glyph.start)
                .map(|glyph| glyph.w)
                .sum();

            (x, width)
        }
    })
}

/// The first and last byte of a visual row.
fn row_span(row: &cosmic_text::LayoutLine) -> (usize, usize) {
    (row.glyphs.first().map_or(0, |glyph| glyph.start), row.glyphs.last().map_or(0, |glyph| glyph.end))
}

/// The visual row and x of a caret, placed exactly as `selection` draws it
/// (Snack local change).
fn caret_row(layout: &[cosmic_text::LayoutLine], cursor: cosmic_text::Cursor) -> (usize, f32) {
    for (i, row) in layout.iter().enumerate() {
        let (start, end) = row_span(row);
        if start > cursor.index && i > 0 {
            return (i - 1, layout[i - 1].w);
        }
        let before_end = match cursor.affinity {
            cosmic_text::Affinity::Before => cursor.index <= end,
            cosmic_text::Affinity::After => cursor.index < end,
        };
        if before_end {
            let x = row.glyphs.iter().take_while(|glyph| cursor.index > glyph.start).map(|glyph| glyph.w).sum();
            return (i, x);
        }
    }
    (layout.len().saturating_sub(1), layout.last().map_or(0.0, |row| row.w))
}

/// The caret one visual row up or down, nearest to `goal_x` (or the caret's
/// own x), and the x aimed for. `None` on the first or last row.
fn vertical_motion(buffer: &mut cosmic_text::Buffer, font_system: &mut cosmic_text::FontSystem,
    cursor: cosmic_text::Cursor, down: bool, goal_x: Option<f32>) -> Option<(cosmic_text::Cursor, f32)> {
    let layout = buffer.line_layout(font_system, cursor.line)?;
    let (row, x) = caret_row(layout, cursor);
    let goal = goal_x.unwrap_or(x);
    let rows = layout.len();
    let (line, row) = if down {
        if row + 1 < rows { (cursor.line, row + 1) }
        else if cursor.line + 1 < buffer.lines.len() { (cursor.line + 1, 0) }
        else { return None; }
    } else if row > 0 { (cursor.line, row - 1) }
    else if cursor.line > 0 {
        let rows = buffer.line_layout(font_system, cursor.line - 1)?.len();
        (cursor.line - 1, rows.saturating_sub(1))
    } else { return None; };

    let _ = buffer.line_layout(font_system, line)?;
    let text = buffer.lines[line].text();
    let layout = buffer.lines[line].layout_opt()?;
    let last_row = row + 1 == layout.len();
    let target = &layout[row];
    let (start, end) = row_span(target);
    // A wrapped row ends with the space it wrapped at, or mid-word. The
    // caret goes before that space, or stays on this row (Before).
    let wraps_at_space = !last_row && target.glyphs.last().is_some_and(|glyph| {
        text[glyph.start..glyph.end].chars().all(char::is_whitespace)
    });
    let row_end = if wraps_at_space { target.glyphs.last().map_or(end, |glyph| glyph.start) } else { end };
    let mut index = row_end;
    let mut left = 0.0;
    for glyph in &target.glyphs {
        if glyph.start >= row_end { break; }
        if goal < left + glyph.w / 2.0 { index = glyph.start; break; }
        left += glyph.w;
    }
    // A row's start belongs to it, not to the end of the row above.
    let affinity = if index == start && row > 0 { cosmic_text::Affinity::After } else { cosmic_text::Affinity::Before };
    Some((cosmic_text::Cursor::new_with_affinity(line, index, affinity), goal))
}

fn visual_lines_offset(line: usize, buffer: &cosmic_text::Buffer) -> i32 {
    let scroll = buffer.scroll();

    let start = scroll.line.min(line);
    let end = scroll.line.max(line);

    let visual_lines_offset: usize = buffer.lines[start..]
        .iter()
        .take(end - start)
        .map(|line| line.layout_opt().map(Vec::len).unwrap_or_default())
        .sum();

    visual_lines_offset as i32 * if scroll.line < line { 1 } else { -1 }
}

fn to_motion(motion: Motion) -> cosmic_text::Motion {
    match motion {
        Motion::Left => cosmic_text::Motion::Left,
        Motion::Right => cosmic_text::Motion::Right,
        Motion::Up => cosmic_text::Motion::Up,
        Motion::Down => cosmic_text::Motion::Down,
        Motion::WordLeft => cosmic_text::Motion::LeftWord,
        Motion::WordRight => cosmic_text::Motion::RightWord,
        Motion::Home => cosmic_text::Motion::Home,
        Motion::End => cosmic_text::Motion::End,
        Motion::PageUp => cosmic_text::Motion::PageUp,
        Motion::PageDown => cosmic_text::Motion::PageDown,
        Motion::DocumentStart => cosmic_text::Motion::BufferStart,
        Motion::DocumentEnd => cosmic_text::Motion::BufferEnd,
    }
}

/// Lay out every line; cosmic-text does only the visible ones (Snack local
/// change). Laid out lines are cached until they change.
fn lay_out_all(buffer: &mut cosmic_text::Buffer, font_system: &mut cosmic_text::FontSystem) {
    for line in 0..buffer.lines.len() {
        let _ = buffer.line_layout(font_system, line);
    }
}

/// The height of each line, wrapped lines included (Snack local change).
/// A line not laid out yet counts as one row.
fn line_heights(buffer: &cosmic_text::Buffer) -> Vec<f32> {
    let row = buffer.metrics().line_height;
    buffer.lines.iter().map(|line| match line.layout_opt() {
        Some(layout) => layout.iter().map(|run| run.line_height_opt.unwrap_or(row)).sum(),
        None => row,
    }).collect()
}

fn buffer_from_editor<'a, 'b>(
    editor: &'a impl cosmic_text::Edit<'b>,
) -> &'a cosmic_text::Buffer
where
    'b: 'a,
{
    match editor.buffer_ref() {
        cosmic_text::BufferRef::Owned(buffer) => buffer,
        cosmic_text::BufferRef::Borrowed(buffer) => buffer,
        cosmic_text::BufferRef::Arc(buffer) => buffer,
    }
}

fn buffer_mut_from_editor<'a, 'b>(
    editor: &'a mut impl cosmic_text::Edit<'b>,
) -> &'a mut cosmic_text::Buffer
where
    'b: 'a,
{
    match editor.buffer_ref_mut() {
        cosmic_text::BufferRef::Owned(buffer) => buffer,
        cosmic_text::BufferRef::Borrowed(buffer) => buffer,
        cosmic_text::BufferRef::Arc(_buffer) => unreachable!(),
    }
}

/// Snack local tests: caret motion up and down across wrapped text.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::text::Editor as _;
    use crate::core::text::editor::{Action, Cursor, Edit, Motion, Position, Selection};

    const LINE: f32 = 20.0;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0
        }
        fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
    }

    fn random_text(rng: &mut Rng) -> String {
        let words = ["a", "I", "W", "mm", "foo", "bar", "baz", "1.foo", "2.bar", "3.baz", "WWWWW", "iiiii",
            "hello", "x", "supercalifragilistic", "https://example.com/a/very/long/path/without/spaces/at/all"];
        let mut text = String::new();
        for _ in 0..rng.below(60) + 1 {
            match rng.below(12) {
                0 => text.push('\n'),
                1 => text.push_str("  "),
                _ => { text.push_str(words[rng.below(words.len())]); text.push(' '); }
            }
        }
        if rng.below(2) == 0 { let _ = text.pop(); }
        text
    }

    fn editor(text: &str, width: f32) -> Editor {
        let mut editor = Editor::with_text(text);
        lay_out(&mut editor, width);
        editor
    }

    fn lay_out(editor: &mut Editor, width: f32) {
        editor.update(Size::new(width, 100_000.0), Font::DEFAULT, Pixels(14.0), LineHeight::Absolute(Pixels(LINE)),
            Wrapping::WordOrGlyph, &mut highlighter::PlainText::new(&()));
    }

    fn caret(editor: &Editor) -> Point {
        match editor.selection() { Selection::Caret(point) => point, Selection::Range(_) => panic!("unexpected selection") }
    }

    fn place(editor: &mut Editor, line: usize, column: usize) {
        editor.move_to(Cursor { position: Position { line, column }, selection: None });
    }

    fn rows(editor: &Editor) -> usize {
        editor.buffer().lines.iter().map(|line| line.layout_opt().map_or(1, Vec::len)).sum()
    }

    // Every valid caret position: (line, byte column).
    fn positions(text: &str) -> Vec<(usize, usize)> {
        text.split('\n').enumerate().flat_map(|(line, part)| {
            part.char_indices().map(|(i, _)| i).chain([part.len()]).map(move |column| (line, column))
        }).collect()
    }

    // The widest glyph, a bound on how far the caret may land from its goal.
    const SLACK: f32 = 16.0;

    #[test]
    fn vertical_motion_moves_one_row_and_keeps_x() {
        let mut rng = Rng(0x5eed_1234_abcd_0001);
        for case in 0..150 {
            let text = random_text(&mut rng);
            let width = 40.0 + rng.below(360) as f32;
            let mut editor = editor(&text, width);
            let total = rows(&editor);
            for (line, column) in positions(&text) {
                for down in [true, false] {
                    place(&mut editor, line, column);
                    let from = caret(&editor);
                    editor.perform(Action::Move(if down { Motion::Down } else { Motion::Up }));
                    let to = caret(&editor);
                    let row = (from.y / LINE).round() as i32;
                    let ctx = format!("case {case} width {width} text {text:?} at {line}:{column} down={down} {from:?} -> {to:?}");
                    let edge = if down { row as usize + 1 == total } else { row == 0 };
                    if edge {
                        assert_eq!(to, from, "edge row must not move: {ctx}");
                        continue;
                    }
                    assert_eq!(to.y - from.y, if down { LINE } else { -LINE }, "one row: {ctx}");
                    // Nearest position to x: never further than a glyph,
                    // unless the row is shorter (then at its end, left of x).
                    assert!((to.x - from.x).abs() <= SLACK || to.x < from.x, "keeps x: {ctx}");
                }
            }
        }
    }

    #[test]
    fn down_then_up_returns_to_the_same_spot() {
        let mut rng = Rng(0x5eed_1234_abcd_0002);
        for case in 0..150 {
            let text = random_text(&mut rng);
            let width = 40.0 + rng.below(360) as f32;
            let mut editor = editor(&text, width);
            for (line, column) in positions(&text) {
                for down in [true, false] {
                    place(&mut editor, line, column);
                    let from = caret(&editor);
                    let (there, back) = if down { (Motion::Down, Motion::Up) } else { (Motion::Up, Motion::Down) };
                    editor.perform(Action::Move(there));
                    if caret(&editor) == from { continue; }
                    editor.perform(Action::Move(back));
                    let to = caret(&editor);
                    let ctx = format!("case {case} width {width} text {text:?} at {line}:{column} down={down} {from:?} -> {to:?}");
                    assert_eq!(to.y, from.y, "same row: {ctx}");
                    // A caret after a wrapped row's trailing space comes back
                    // before it; otherwise exactly where it was.
                    assert!((to.x - from.x).abs() <= SLACK, "same x: {ctx}");
                }
            }
        }
    }

    #[test]
    fn a_column_survives_short_rows() {
        // Moving through a short line keeps aiming for the original x.
        let mut editor = editor("hello world again\nhi\nhello world again", 1000.0);
        place(&mut editor, 0, 11);
        let start = caret(&editor);
        editor.perform(Action::Move(Motion::Down));
        assert_eq!(editor.cursor().position, Position { line: 1, column: 2 });
        editor.perform(Action::Move(Motion::Down));
        assert_eq!(editor.cursor().position, Position { line: 2, column: 11 });
        assert_eq!(caret(&editor).x, start.x);
    }

    #[test]
    fn walking_down_visits_every_row_once() {
        let mut rng = Rng(0x5eed_1234_abcd_0003);
        for case in 0..100 {
            let text = random_text(&mut rng);
            let width = 40.0 + rng.below(360) as f32;
            let mut editor = editor(&text, width);
            let total = rows(&editor);
            for down in [true, false] {
                if down { place(&mut editor, 0, 0) } else {
                    let last = text.split('\n').count() - 1;
                    place(&mut editor, last, text.split('\n').last().unwrap().len());
                }
                let mut seen = vec![(caret(&editor).y / LINE).round() as i32];
                for _ in 0..total + 2 {
                    editor.perform(Action::Move(if down { Motion::Down } else { Motion::Up }));
                    let row = (caret(&editor).y / LINE).round() as i32;
                    if row == *seen.last().unwrap() { break; }
                    seen.push(row);
                }
                let expected: Vec<i32> = if down { (0..total as i32).collect() } else { (0..total as i32).rev().collect() };
                assert_eq!(seen, expected, "case {case} width {width} text {text:?} down={down}");
            }
        }
    }

    #[test]
    fn typing_then_up_moves_one_row() {
        let mut rng = Rng(0x5eed_1234_abcd_0004);
        for case in 0..60 {
            let text = random_text(&mut rng).replace('\n', " ");
            let width = 40.0 + rng.below(360) as f32;
            let mut editor = editor("", width);
            for c in text.chars() {
                editor.perform(Action::Edit(Edit::Insert(c)));
                lay_out(&mut editor, width);
            }
            let from = caret(&editor);
            editor.perform(Action::Move(Motion::Up));
            let to = caret(&editor);
            let ctx = format!("case {case} width {width} text {text:?} {from:?} -> {to:?}");
            if (from.y / LINE).round() == 0.0 { assert_eq!(to, from, "{ctx}"); continue; }
            assert_eq!(to.y, from.y - LINE, "{ctx}");
            assert!((to.x - from.x).abs() <= SLACK || to.x < from.x, "{ctx}");
        }
    }

    #[test]
    fn scrolling_stops_at_the_last_line_and_height_counts_every_row() {
        let mut rng = Rng(0x5eed_1234_abcd_0005);
        for case in 0..60 {
            let text = random_text(&mut rng);
            let width = 40.0 + rng.below(360) as f32;
            let view = LINE * (1 + rng.below(6)) as f32;
            let mut editor = Editor::with_text(&text);
            editor.update(Size::new(width, view), Font::DEFAULT, Pixels(14.0), LineHeight::Absolute(Pixels(LINE)),
                Wrapping::WordOrGlyph, &mut highlighter::PlainText::new(&()));
            let full = editor.min_bounds().height;
            let ctx = format!("case {case} width {width} view {view} text {text:?}");
            let offset = |editor: &Editor| {
                let buffer = editor.buffer();
                let scroll = buffer.scroll();
                buffer.lines.iter().take(scroll.line).map(|line| line.layout_opt().map_or(LINE, |l| l.len() as f32 * LINE)).sum::<f32>()
                    + scroll.vertical
            };
            for _ in 0..100 { editor.perform(Action::Scroll { lines: 5 }); }
            assert!((offset(&editor) - (full - view).max(0.0)).abs() < 0.5, "scrolled to the bottom only: {} vs {} scroll {:?} {ctx}", offset(&editor), full - view, editor.buffer().scroll());
            // Scrolling never changes the measured height.
            assert_eq!(editor.min_bounds().height, full, "{ctx}");
            for _ in 0..100 { editor.perform(Action::Scroll { lines: -5 }); }
            assert_eq!(offset(&editor), 0.0, "back at the top: {ctx}");
        }
    }

    #[test]
    fn shift_up_and_down_select_and_unselect() {
        let mut editor = editor("one two three\nfour five six\nseven", 1000.0);
        place(&mut editor, 1, 5);
        editor.perform(Action::Select(Motion::Up));
        assert_eq!(editor.copy().as_deref(), Some("two three\nfour "));
        editor.perform(Action::Select(Motion::Down));
        assert!(matches!(editor.selection(), Selection::Caret(_)), "back at the anchor: no selection");
        editor.perform(Action::Select(Motion::Down));
        assert_eq!(editor.copy().as_deref(), Some("five six\nseve"));
        // Plain Up leaves from the selection's start.
        editor.perform(Action::Move(Motion::Up));
        assert_eq!(editor.cursor().position.line, 0);
        assert!(matches!(editor.selection(), Selection::Caret(_)));
    }
}
