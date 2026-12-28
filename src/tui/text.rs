//! Styled terminal text: cleaning, measuring, wrapping and clipping.
use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use super::input::Target;
use super::term::{Color, Style, true_color};

/// What a character looks like on screen. Everything shown can come from
/// other people, so nothing that a terminal would act on may pass: control
/// characters (including C1, where U+009B starts an escape sequence) become a
/// visible mark, and characters that reorder text are dropped.
fn shown(c: char) -> Option<char> {
    match c {
        '\t' => Some(' '),
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            | '\u{2028}' | '\u{2029}' | '\u{feff}' => None,
        // Stands for a cell of an image; see `kitty`.
        '\u{10eeee}' => Some('\u{fffd}'),
        c if c.is_control() => Some('\u{fffd}'),
        c => Some(c),
    }
}

fn char_width(c: char) -> usize { shown(c).and_then(UnicodeWidthChar::width).unwrap_or(0) }

pub fn width(text: &str) -> usize { text.chars().map(char_width).sum() }

/// Splits one line of text into rows of at most `limit` columns, breaking at
/// spaces where possible. The ranges cover all of `text`, so a caret position
/// always falls in one of them.
pub fn wrap(text: &str, limit: usize) -> Vec<Range<usize>> {
    let limit = limit.max(2);
    let (mut rows, mut start, mut used) = (Vec::new(), 0, 0);
    // The last place this row can break, and the width up to it.
    let mut space: Option<(usize, usize)> = None;
    for (index, c) in text.char_indices() {
        let wide = char_width(c);
        // A space may hang past the edge; it is invisible there.
        if used + wide > limit && wide > 0 && c != ' ' {
            let (at, before) = space.take().unwrap_or((index, used));
            rows.push(start..at);
            start = at;
            used -= before;
            // What follows the break can itself fill the row.
            if used + wide > limit {
                rows.push(start..index);
                start = index;
                used = 0;
            }
        }
        used += wide;
        if c == ' ' { space = Some((index + 1, used)); }
    }
    rows.push(start..text.len());
    rows
}

/// The byte offset in `text` nearest to a column.
pub fn offset_at(text: &str, column: usize) -> usize {
    let mut used = 0;
    for (index, c) in text.char_indices() {
        let wide = char_width(c);
        if used + wide > column { return index; }
        used += wide;
    }
    text.len()
}

/// One screen line of styled text.
#[derive(Debug, Clone, Default)]
pub struct Line {
    parts: Vec<(Style, String)>,
    /// For the rest of the row, where the whole row stands out.
    fill: Style,
    /// What a click does, by column. The first that fits counts.
    pub targets: Vec<(Range<usize>, Target)>,
}

impl Line {
    pub fn new(text: &str, style: Style) -> Self { Self::default().then(text, style) }

    pub fn then(mut self, text: &str, style: Style) -> Self {
        self.push(text, style);
        self
    }

    /// Adds cells of an image, which must not come from anyone else.
    pub fn image(mut self, style: Style, cells: String) -> Self {
        self.parts.push((style, cells));
        self
    }

    /// The only way in for text, so all of it is cleaned.
    pub fn push(&mut self, text: &str, style: Style) {
        self.parts.push((style, text.chars().filter_map(shown).collect()));
    }

    /// Adds text that can be clicked.
    pub fn push_target(&mut self, text: &str, style: Style, target: Target) {
        let start = self.width();
        self.push(text, style);
        self.targets.push((start..self.width(), target));
    }

    /// Makes the rest of the line clickable.
    pub fn to(mut self, target: Target) -> Self {
        self.targets.push((0..usize::MAX, target));
        self
    }

    pub fn with_targets(self, targets: Vec<(Range<usize>, Target)>) -> Self { Self { targets, ..self } }

    /// Clips or pads to `columns`, so that something can follow.
    pub fn fit(mut self, columns: usize) -> Self {
        let mut left = columns;
        for (_, text) in &mut self.parts {
            text.truncate(offset_at(text, left));
            left -= width(text);
        }
        for (range, _) in &mut self.targets { range.end = range.end.min(columns); }
        self.then(&" ".repeat(left), plain())
    }

    pub fn width(&self) -> usize { self.parts.iter().map(|(_, text)| width(text)).sum() }

    /// Applies a change to every part, e.g. to highlight the line.
    pub fn restyle(mut self, change: impl Fn(Style) -> Style) -> Self {
        for (style, _) in &mut self.parts { *style = change(*style); }
        self.fill = change(self.fill);
        self
    }

    /// Continues the last part's style to the end of the row.
    pub fn filled(mut self) -> Self {
        self.fill = self.parts.last().map(|(style, _)| *style).unwrap_or_default();
        self
    }

    /// Exactly `columns` wide: clipped or padded.
    pub fn write(&self, columns: usize, out: &mut String) {
        let mut left = columns;
        for (style, text) in &self.parts {
            let end = offset_at(text, left);
            if end > 0 { style.write(&text[..end], out); }
            left -= width(&text[..end]);
            if end < text.len() { break; }
        }
        self.fill.write(&" ".repeat(left), out);
    }

    #[cfg(test)]
    pub fn text(&self) -> String { self.parts.iter().map(|(_, text)| text.as_str()).collect() }
}

/// Wraps text with line breaks into styled lines.
pub fn paragraph(text: &str, columns: usize, style: Style) -> Vec<Line> {
    text.split('\n').flat_map(|line| wrap(line, columns).into_iter().map(|row| Line::new(line[row].trim_end(), style)).collect::<Vec<_>>()).collect()
}

// The terminal's own sixteen colors, so Snack follows its theme.
pub fn plain() -> Style { Style::default() }
pub fn color(color: Color) -> Style { Style::default().with(color) }
pub fn faint() -> Style { color(Color::DarkGrey) }
pub fn bold() -> Style { Style::default().bold() }
pub fn danger() -> Style { color(Color::Red) }
pub fn warning() -> Style { color(Color::Yellow) }
/// The row the keyboard is on, and the open conversation.
pub fn current() -> Style {
    // A theme's blue can be too light for white text.
    if true_color() { Style::pixels([255, 255, 255], Some([45, 85, 140])).bold() } else { color(Color::White).on(Color::DarkBlue).bold() }
}
/// The bar at the bottom.
pub fn bar() -> Style {
    if true_color() { Style::pixels([190, 220, 200], Some([28, 62, 46])) } else { color(Color::Black).on(Color::DarkGreen) }
}
/// Messages selected for copying.
pub fn selected() -> Style { color(Color::White).on(Color::DarkGrey) }
/// Words that were searched for, and one's own name.
pub fn found() -> Style { color(Color::Black).on(Color::Yellow).bold() }
/// The search hit one is at.
pub fn found_here() -> Style { color(Color::Black).on(Color::Green).bold() }

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, limit: usize) -> Vec<&str> { wrap(text, limit).into_iter().map(|row| &text[row]).collect() }

    #[test]
    fn text_from_others_cannot_control_the_terminal() {
        let line = Line::new("a\u{1b}[2J\u{9b}31m\u{7}\r\tb\u{202e}c", plain());
        assert_eq!(line.text(), "a\u{fffd}[2J\u{fffd}31m\u{fffd}\u{fffd} bc");
        let mut out = String::new();
        Line::new("\u{1b}]52;c;AAAA\u{7}", plain()).write(30, &mut out);
        assert!(!out.contains("\u{1b}]") && !out.contains('\u{7}'), "{out:?}");
    }

    #[test]
    fn wrapping_prefers_spaces_and_keeps_every_byte() {
        assert_eq!(rows("one two three", 7), ["one two ", "three"]);
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("a abcdefgh", 4), ["a ", "abcd", "efgh"]);
        assert_eq!(rows("", 4), [""]);
        assert_eq!(rows("日本語テキスト", 5), ["日本", "語テ", "キス", "ト"]);
        for text in ["å ä ö e\u{301}e\u{301} 👩‍👩‍👧 long-word-without-spaces  double", "   ", "日 本"] {
            for limit in 1..12 {
                let rows = wrap(text, limit);
                assert_eq!(rows.iter().map(|row| &text[row.clone()]).collect::<String>(), text);
                assert!(rows.iter().all(|row| width(text[row.clone()].trim_end()) <= limit.max(2)), "{text:?} {limit}");
            }
        }
    }

    #[test]
    fn lines_are_written_at_exactly_the_requested_width() {
        for (text, shown) in [("hello", "hel"), ("a", "a  "), ("日本", "日 ")] {
            let mut out = String::new();
            Line::new(text, plain()).write(3, &mut out);
            // Drop the styling around the text.
            let mut bare = String::new();
            let mut escape = false;
            for c in out.chars() {
                if c == '\u{1b}' { escape = true; } else if escape { escape = c != 'm'; } else { bare.push(c); }
            }
            assert_eq!(bare, shown);
        }
    }
}
