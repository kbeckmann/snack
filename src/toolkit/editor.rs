//! The text of an editor without one on screen: what the engine needs to keep
//! drafts, complete nicknames and quote. Columns are byte offsets in a line,
//! as in iced's editor. Motions that depend on a layout use whole lines.
use std::borrow::Cow;

use iced_core::text::editor::{ Action, Cursor, Edit, Line, LineEnding, Motion, Position };

#[derive(Debug, Clone, Default)]
pub struct Content { text: String, caret: usize, anchor: Option<usize> }

impl Content {
    pub fn new() -> Self { Self::default() }

    pub fn with_text(text: &str) -> Self {
        // One kind of line break keeps positions simple. The app's text views
        // use it too.
        let text = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.to_owned() };
        Self { text, caret: 0, anchor: None }
    }

    pub fn text(&self) -> String { self.text.clone() }

    pub fn is_empty(&self) -> bool { self.text.is_empty() }

    pub fn line_count(&self) -> usize { self.text.split('\n').count() }

    pub fn line(&self, index: usize) -> Option<Line<'_>> {
        let last = index + 1 == self.line_count();
        self.text.split('\n').nth(index).map(|text| Line {
            text: Cow::Borrowed(text), ending: if last { LineEnding::None } else { LineEnding::Lf },
        })
    }

    pub fn cursor(&self) -> Cursor {
        Cursor { position: self.position(self.caret), selection: self.anchor.map(|anchor| self.position(anchor)) }
    }

    pub fn selection(&self) -> Option<String> {
        let (start, end) = self.selected()?;
        Some(self.text[start..end].to_owned())
    }

    pub fn move_to(&mut self, cursor: Cursor) {
        self.caret = self.offset(cursor.position);
        // As in iced, a cursor without a selection keeps the old one.
        if let Some(selection) = cursor.selection { self.anchor = Some(self.offset(selection)); }
    }

    pub fn perform(&mut self, action: Action) {
        match action {
            Action::Move(motion) => { self.anchor = None; self.caret = self.target(motion); }
            Action::Select(motion) => {
                if self.anchor.is_none() { self.anchor = Some(self.caret); }
                self.caret = self.target(motion);
            }
            Action::SelectAll => { self.anchor = Some(0); self.caret = self.text.len(); }
            Action::SelectWord => {
                let start = self.target(Motion::WordLeft);
                self.caret = self.target(Motion::WordRight);
                self.anchor = Some(start);
            }
            Action::SelectLine => {
                let start = self.target(Motion::Home);
                self.caret = self.target(Motion::End);
                self.anchor = Some(start);
            }
            Action::Edit(edit) => self.edit(edit),
            // These need a layout, which only the app has.
            Action::Click(_) | Action::Drag(_) | Action::Scroll { .. } => {}
        }
    }

    fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Insert(character) => self.replace(character.encode_utf8(&mut [0; 4])),
            Edit::Paste(text) => { let text = Self::with_text(&text).text; self.replace(&text); }
            Edit::Enter => self.replace("\n"),
            Edit::Indent => self.replace("\t"),
            Edit::Unindent => {}
            Edit::Backspace | Edit::Delete => {
                if self.selected().is_none() {
                    self.anchor = Some(self.target(if edit == Edit::Backspace { Motion::Left } else { Motion::Right }));
                }
                self.replace("");
            }
        }
    }

    fn replace(&mut self, with: &str) {
        let (start, end) = self.selected().unwrap_or((self.caret, self.caret));
        self.text.replace_range(start..end, with);
        self.caret = start + with.len();
        self.anchor = None;
    }

    fn selected(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor.filter(|anchor| *anchor != self.caret)?;
        Some((anchor.min(self.caret), anchor.max(self.caret)))
    }

    fn position(&self, offset: usize) -> Position {
        let before = &self.text[..offset];
        Position { line: before.matches('\n').count(), column: before.len() - before.rfind('\n').map_or(0, |at| at + 1) }
    }

    // Positions outside the text, or inside a character, move back into it.
    fn offset(&self, position: Position) -> usize {
        let mut start = 0;
        for (index, line) in self.text.split('\n').enumerate() {
            if index == position.line {
                let mut column = position.column.min(line.len());
                while !line.is_char_boundary(column) { column -= 1; }
                return start + column;
            }
            start += line.len() + 1;
        }
        self.text.len()
    }

    fn target(&self, motion: Motion) -> usize {
        let (before, after) = self.text.split_at(self.caret);
        let position = self.position(self.caret);
        match motion {
            Motion::Left => before.char_indices().next_back().map_or(0, |(at, _)| at),
            Motion::Right => after.chars().next().map_or(self.caret, |next| self.caret + next.len_utf8()),
            Motion::WordLeft => {
                let word = before.trim_end();
                word.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(at, c)| at + c.len_utf8())
            }
            Motion::WordRight => {
                let blank = after.len() - after.trim_start().len();
                let word = &after[blank..];
                self.caret + blank + word.find(char::is_whitespace).unwrap_or(word.len())
            }
            Motion::Home => self.offset(Position { column: 0, ..position }),
            Motion::End => self.offset(Position { column: usize::MAX, ..position }),
            Motion::Up if position.line == 0 => self.caret,
            Motion::Up => self.offset(Position { line: position.line - 1, ..position }),
            Motion::Down if position.line + 1 == self.line_count() => self.caret,
            Motion::Down => self.offset(Position { line: position.line + 1, ..position }),
            Motion::PageUp | Motion::DocumentStart => 0,
            Motion::PageDown | Motion::DocumentEnd => self.text.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> Position { Position { line, column } }

    #[test]
    fn edits_replace_the_selection_and_move_the_caret() {
        let mut content = Content::with_text("one\r\ntwö three");
        assert_eq!((content.text().as_str(), content.line_count()), ("one\ntwö three", 2));
        content.move_to(Cursor { position: at(1, 4), selection: Some(at(1, 0)) });
        assert_eq!(content.selection().as_deref(), Some("twö"));
        content.perform(Action::Edit(Edit::Paste(std::sync::Arc::new("a\nb".into()))));
        assert_eq!(content.text(), "one\na\nb three");
        assert_eq!(content.cursor(), Cursor { position: at(2, 1), selection: None });
        content.perform(Action::Edit(Edit::Backspace));
        content.perform(Action::Edit(Edit::Backspace));
        assert_eq!(content.text(), "one\na three");
        content.perform(Action::Move(Motion::DocumentEnd));
        content.perform(Action::Select(Motion::WordLeft));
        assert_eq!(content.selection().as_deref(), Some("three"));
    }

    #[test]
    fn positions_outside_the_text_are_moved_into_it() {
        let mut content = Content::with_text("é\nb");
        content.move_to(Cursor { position: at(0, 1), selection: None });
        assert_eq!(content.cursor().position, at(0, 0));
        content.move_to(Cursor { position: at(9, 9), selection: None });
        assert_eq!(content.cursor().position, at(1, 1));
        assert_eq!(content.line(1).unwrap().text, "b");
        assert!(content.line(2).is_none());
    }
}
