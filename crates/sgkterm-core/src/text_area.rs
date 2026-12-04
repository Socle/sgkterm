// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A field of several lines, with a cursor and a selection.

use std::ops::Range;

use zeroize::Zeroizing;

use crate::{
    menu::MenuState,
    text_edit::{Edit, History, Step, word_at, word_left, word_right},
};

/// Where the cursor goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    /// To the previous character.
    Left,
    /// To the following character.
    Right,
    /// To the line above.
    Up,
    /// To the line below.
    Down,
    /// To the start of the line.
    LineStart,
    /// To the end of the line.
    LineEnd,
    /// To the start of the word before.
    WordLeft,
    /// To the end of the word after.
    WordRight,
}

/// The text of the field. Positions are in bytes.
#[derive(Debug, Clone, Default)]
pub struct TextArea {
    text: String,
    cursor: usize,
    /// Where the selection started, the cursor being its other end.
    anchor: Option<usize>,
    /// The column, in characters, kept while moving through shorter lines.
    column: Option<usize>,
    /// What a double or triple click took, which dragging extends from.
    pivot: Option<Range<usize>>,
    history: History,
}

/// Whether a character may be part of the text: lines and tabulations are, other
/// control characters and those reversing the reading order are not.
pub(crate) fn accepted(character: char) -> bool {
    let reorders = matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    matches!(character, '\n' | '\t') || (!character.is_control() && !reorders)
}

/// A text with its lines broken one way.
pub(crate) fn unbroken(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl TextArea {
    /// The content.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the cursor is.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What is selected, if anything.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor.filter(|&anchor| anchor != self.cursor)?;
        Some(anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    /// The selected text.
    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|range| &self.text[range])
    }

    /// The lines of the text, one more than it holds line breaks.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split('\n')
    }

    /// The line of the cursor, from 0, and its place in it.
    pub fn position(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        let line = before.matches('\n').count();
        (line, self.cursor - self.line_start(self.cursor))
    }

    fn erase_selection(&mut self) -> bool {
        let selection = self.selection();
        self.anchor = None;
        let Some(range) = selection else {
            return false;
        };
        self.cursor = range.start;
        self.text.replace_range(range, "");
        true
    }

    /// What its menu can offer.
    pub fn menu_state(&self) -> MenuState {
        MenuState {
            copy: self.selection().is_some(),
            something: !self.text.is_empty(),
        }
    }

    fn step(&self) -> Step {
        Step {
            text: Zeroizing::new(self.text.clone()),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    /// Keeps what is about to change, to come back to it.
    fn keep(&mut self, run: Option<usize>) {
        let now = self.step();
        self.history.keep(run, || now);
    }

    /// Writes at the cursor, in place of the selection.
    pub fn insert(&mut self, text: &str) {
        let kept: String = unbroken(text).chars().filter(|&c| accepted(c)).collect();
        let selected = self.selection().is_some();
        if kept.is_empty() && !selected {
            return;
        }
        self.keep((!selected).then_some(self.cursor));
        self.erase_selection();
        self.column = None;
        self.text.insert_str(self.cursor, &kept);
        self.cursor += kept.len();
        self.history.typed(self.cursor);
    }

    /// Holds a text put there in advance, which cannot be undone.
    pub fn preset(&mut self, text: &str) {
        *self = Self::default();
        self.insert(text);
        self.history = History::default();
    }

    /// The start of the character before a position.
    fn before(&self, at: usize) -> usize {
        self.text[..at]
            .chars()
            .next_back()
            .map_or(at, |c| at - c.len_utf8())
    }

    /// The end of the character after a position.
    fn after(&self, at: usize) -> usize {
        self.text[at..]
            .chars()
            .next()
            .map_or(at, |c| at + c.len_utf8())
    }

    /// Erases the selection, or from the cursor to where a movement leads.
    pub fn erase(&mut self, movement: Movement) {
        self.column = None;
        let range = self.selection().unwrap_or_else(|| {
            let at = self.cursor;
            let to = match movement {
                Movement::Left => self.before(at),
                Movement::Right => self.after(at),
                Movement::WordLeft => word_left(&self.text, at),
                Movement::WordRight => word_right(&self.text, at),
                Movement::Up | Movement::LineStart => self.line_start(at),
                Movement::Down | Movement::LineEnd => self.line_end(at),
            };
            to.min(at)..to.max(at)
        });
        if range.is_empty() {
            return;
        }
        self.keep(None);
        self.history.pause();
        self.anchor = None;
        self.cursor = range.start;
        self.text.replace_range(range, "");
    }

    /// Erases the selection, or the character before the cursor.
    pub fn backspace(&mut self) {
        self.erase(Movement::Left);
    }

    /// Erases the selection, or the character after the cursor.
    pub fn delete(&mut self) {
        self.erase(Movement::Right);
    }

    /// Selects the whole text.
    pub fn select_all(&mut self) {
        self.history.pause();
        self.pivot = None;
        self.anchor = Some(0);
        self.cursor = self.text.len();
        self.column = None;
    }

    /// Takes the selected text out.
    pub fn cut(&mut self) -> Option<String> {
        let selected = self.selected_text()?.to_owned();
        self.erase(Movement::Left);
        Some(selected)
    }

    /// Takes the last change back.
    pub fn undo(&mut self) {
        let now = self.step();
        if let Some(step) = self.history.undo(|| now) {
            self.restore(step);
        }
    }

    /// Makes it again.
    pub fn redo(&mut self) {
        let now = self.step();
        if let Some(step) = self.history.redo(|| now) {
            self.restore(step);
        }
    }

    fn restore(&mut self, step: Step) {
        self.text.clone_from(&step.text);
        self.cursor = step.cursor;
        self.anchor = step.anchor;
        self.column = None;
        self.pivot = None;
    }

    /// Does what a key asks; says whether the text changed.
    pub fn apply(&mut self, edit: Edit) -> bool {
        let before = self.text.clone();
        match edit {
            Edit::Move(movement, extend) => self.go(movement, extend),
            Edit::Erase(movement) => self.erase(movement),
            Edit::SelectAll => self.select_all(),
            Edit::Undo => self.undo(),
            Edit::Redo => self.redo(),
        }
        before != self.text
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |end| end + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |end| at + end)
    }

    /// The position of a column, in characters, of the line starting at
    /// `start`, or the end of that line.
    fn at_column(&self, start: usize, column: usize) -> usize {
        let line = &self.text[start..self.line_end(start)];
        let offset = line.char_indices().nth(column);
        start + offset.map_or(line.len(), |(at, _)| at)
    }

    /// Moves the cursor, selecting what it passes over when `extend`.
    pub fn go(&mut self, movement: Movement, extend: bool) {
        self.history.pause();
        self.pivot = None;
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else if let Some(range) = self.selection() {
            // Letting go of a selection, from the end moved towards.
            self.anchor = None;
            match movement {
                Movement::Left => {
                    self.cursor = range.start;
                    self.column = None;
                    return;
                }
                Movement::Right => {
                    self.cursor = range.end;
                    self.column = None;
                    return;
                }
                Movement::Up | Movement::LineStart | Movement::WordLeft => {
                    self.cursor = range.start;
                }
                Movement::Down | Movement::LineEnd | Movement::WordRight => {
                    self.cursor = range.end;
                }
            }
        } else {
            self.anchor = None;
        }
        let start = self.line_start(self.cursor);
        let column = self
            .column
            .unwrap_or_else(|| self.text[start..self.cursor].chars().count());
        self.column = None;
        self.cursor = match movement {
            Movement::Left => self.before(self.cursor),
            Movement::Right => self.after(self.cursor),
            Movement::LineStart => start,
            Movement::LineEnd => self.line_end(self.cursor),
            Movement::WordLeft => word_left(&self.text, self.cursor),
            Movement::WordRight => word_right(&self.text, self.cursor),
            Movement::Up if start == 0 => 0,
            Movement::Up => {
                self.column = Some(column);
                self.at_column(self.line_start(start - 1), column)
            }
            Movement::Down => match self.line_end(self.cursor) {
                end if end == self.text.len() => end,
                end => {
                    self.column = Some(column);
                    self.at_column(end + 1, column)
                }
            },
        };
    }

    /// Places the cursor after the last character, selecting nothing.
    pub fn click_end(&mut self) {
        self.history.pause();
        self.pivot = None;
        self.anchor = None;
        self.column = None;
        self.cursor = self.text.len();
    }

    /// Places the cursor where a click lands: a byte of a line, from 0. With
    /// `extend`, the selection reaches there.
    pub fn click(&mut self, line: usize, byte: usize, extend: bool) {
        self.press(line, byte, 1, extend);
    }

    /// A press of the pointer there: once as [`click`](Self::click) does, twice
    /// for the word, thrice for the line.
    pub fn press(&mut self, line: usize, byte: usize, clicks: usize, extend: bool) {
        let at = self.at(line, byte);
        self.history.pause();
        self.column = None;
        if clicks < 2 {
            if extend {
                self.anchor.get_or_insert(self.cursor);
            } else {
                self.anchor = None;
            }
            self.cursor = at;
            self.pivot = None;
            return;
        }
        let taken = if clicks == 2 {
            self.word(at)
        } else {
            self.line_start(at)..self.line_end(at)
        };
        self.anchor = Some(taken.start);
        self.cursor = taken.end;
        self.pivot = Some(taken);
    }

    /// The pointer moved there while pressed: the selection follows, by whole
    /// words after a double click.
    pub fn drag(&mut self, line: usize, byte: usize) {
        let at = self.at(line, byte);
        self.column = None;
        let Some(pivot) = self.pivot.clone() else {
            self.anchor.get_or_insert(self.cursor);
            self.cursor = at;
            return;
        };
        let (anchor, cursor) = if at < pivot.start {
            (pivot.end, self.word(at).start)
        } else if at > pivot.end {
            (pivot.start, self.word(at).end)
        } else {
            (pivot.start, pivot.end)
        };
        self.anchor = Some(anchor);
        self.cursor = cursor;
    }

    /// The word under a position, within its line.
    fn word(&self, at: usize) -> Range<usize> {
        let start = self.line_start(at);
        let line = &self.text[start..self.line_end(at)];
        let found = word_at(line, at - start);
        start + found.start..start + found.end
    }

    /// The position of a byte of a line, from 0.
    fn at(&self, line: usize, byte: usize) -> usize {
        let mut start = 0;
        for _ in 0..line {
            match self.text[start..].find('\n') {
                Some(end) => start += end + 1,
                None => {
                    start = self.line_start(self.text.len());
                    break;
                }
            }
        }
        let mut at = (start + byte).min(self.line_end(start));
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
}
