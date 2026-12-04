// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A field of one line, with a cursor and a selection.

use std::ops::Range;

use zeroize::Zeroizing;

use crate::{
    menu::MenuState,
    text_area::Movement,
    text_edit::{Edit, History, Step, word_at, word_left, word_right},
};

/// Room kept for a field, so that typing a secret rarely moves it in memory.
const ROOM: usize = 256;
const DOT: &str = "•";

/// A line of text being typed. Its content is erased once dropped.
#[derive(Debug, Clone)]
pub struct TextField {
    text: Zeroizing<String>,
    /// Position of the cursor, in bytes.
    cursor: usize,
    /// Where the selection started, the cursor being its other end.
    anchor: Option<usize>,
    /// What a double or triple click took, which dragging extends from.
    pivot: Option<Range<usize>>,
    /// Nothing of a hidden field is kept to come back.
    history: History,
    /// Whether the content is hidden.
    pub masked: bool,
}

impl Default for TextField {
    fn default() -> Self {
        Self {
            text: Zeroizing::new(String::with_capacity(ROOM)),
            cursor: 0,
            anchor: None,
            pivot: None,
            history: History::default(),
            masked: false,
        }
    }
}

impl TextField {
    /// The content.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position of the cursor, in bytes.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What is selected, if anything.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor.filter(|&anchor| anchor != self.cursor)?;
        Some(anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    /// The selected text, unless the field hides it.
    pub fn selected_text(&self) -> Option<&str> {
        self.selection()
            .filter(|_| !self.masked)
            .map(|range| &self.text[range])
    }

    /// Whether the whole content is selected.
    pub fn all_selected(&self) -> bool {
        self.selection() == Some(0..self.text.len())
    }

    /// What its menu can offer.
    pub fn menu_state(&self) -> MenuState {
        MenuState {
            copy: self.selected_text().is_some(),
            something: !self.text.is_empty(),
        }
    }

    fn step(&self) -> Step {
        Step {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    /// Keeps what is about to change, to come back to it.
    fn keep(&mut self, run: Option<usize>) {
        if !self.masked {
            let (text, cursor, anchor) = (&self.text, self.cursor, self.anchor);
            self.history.keep(run, || Step {
                text: text.clone(),
                cursor,
                anchor,
            });
        }
    }

    /// Writes at the cursor, in place of the selection. Control characters, line
    /// breaks among them, are left out.
    pub fn insert(&mut self, text: &str) {
        let kept = || text.chars().filter(|c| !c.is_control());
        let selection = self.selection();
        if kept().next().is_none() && selection.is_none() {
            return;
        }
        self.keep(selection.is_none().then_some(self.cursor));
        self.erase_selection();
        for character in kept() {
            self.text.insert(self.cursor, character);
            self.cursor += character.len_utf8();
        }
        self.history.typed(self.cursor);
    }

    /// Holds a text put there in advance, which cannot be undone.
    pub fn preset(&mut self, text: &str) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
        self.insert(text);
        self.history = History::default();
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

    /// Where a movement leads from the cursor.
    fn reached(&self, movement: Movement) -> usize {
        let text = self.text.as_str();
        let at = self.cursor;
        match movement {
            Movement::Left => text[..at]
                .chars()
                .next_back()
                .map_or(at, |c| at - c.len_utf8()),
            Movement::Right => text[at..].chars().next().map_or(at, |c| at + c.len_utf8()),
            // The words of a secret do not show.
            Movement::WordLeft if !self.masked => word_left(text, at),
            Movement::WordRight if !self.masked => word_right(text, at),
            Movement::Up | Movement::LineStart | Movement::WordLeft => 0,
            Movement::Down | Movement::LineEnd | Movement::WordRight => text.len(),
        }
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
                    return;
                }
                Movement::Right => {
                    self.cursor = range.end;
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
        self.cursor = self.reached(movement);
    }

    /// Erases the selection, or from the cursor to where a movement leads.
    pub fn erase(&mut self, movement: Movement) {
        let range = self.selection().unwrap_or_else(|| {
            let to = self.reached(movement);
            to.min(self.cursor)..to.max(self.cursor)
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

    /// Moves one character back, or to the start of a selection.
    pub fn left(&mut self) {
        self.go(Movement::Left, false);
    }

    /// Moves one character forward, or to the end of a selection.
    pub fn right(&mut self) {
        self.go(Movement::Right, false);
    }

    /// Moves to the start.
    pub fn home(&mut self) {
        self.go(Movement::LineStart, false);
    }

    /// Moves to the end.
    pub fn end(&mut self) {
        self.go(Movement::LineEnd, false);
    }

    /// Selects the whole content.
    pub fn select_all(&mut self) {
        self.history.pause();
        self.pivot = None;
        self.anchor = Some(0);
        self.cursor = self.text.len();
    }

    /// Takes the selected text out, unless the field hides it.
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
        self.text = step.text;
        self.cursor = step.cursor;
        self.anchor = step.anchor;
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

    /// What to draw while `composing` is being composed at the cursor, and where
    /// the cursor is in it, in bytes.
    pub fn shown(&self, composing: &str) -> (String, usize) {
        let (before, after) = self.text.split_at(self.cursor);
        let draw = |text: &str| {
            if self.masked {
                DOT.repeat(text.chars().count())
            } else {
                text.to_owned()
            }
        };
        let mut shown = draw(before) + &draw(composing);
        let cursor = shown.len();
        shown += &draw(after);
        (shown, cursor)
    }

    /// The selection, in bytes of the text [`shown`](Self::shown) with nothing
    /// being composed.
    pub fn shown_selection(&self) -> Option<Range<usize>> {
        let range = self.selection()?;
        if !self.masked {
            return Some(range);
        }
        let dots = |end: usize| self.text[..end].chars().count() * DOT.len();
        Some(dots(range.start)..dots(range.end))
    }

    /// The byte of the text under a byte of what is shown.
    fn under(&self, shown: usize) -> usize {
        if self.masked {
            // Each character shows as one dot.
            let rank = shown / DOT.len();
            let found = self.text.char_indices().nth(rank);
            found.map_or(self.text.len(), |(at, _)| at)
        } else {
            let mut at = shown.min(self.text.len());
            while !self.text.is_char_boundary(at) {
                at -= 1;
            }
            at
        }
    }

    /// The word under a position; a secret is one.
    fn word(&self, at: usize) -> Range<usize> {
        if self.masked {
            0..self.text.len()
        } else {
            word_at(&self.text, at)
        }
    }

    /// Places the cursor where a click lands, at a byte of the text
    /// [`shown`](Self::shown) with nothing being composed.
    pub fn click(&mut self, shown: usize) {
        self.press(shown, 1, false);
    }

    /// A press of the pointer there: once to place the cursor, or to reach there
    /// with the selection when `extend`; twice for the word, thrice for all.
    pub fn press(&mut self, shown: usize, clicks: usize, extend: bool) {
        let at = self.under(shown);
        self.history.pause();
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
            0..self.text.len()
        };
        self.anchor = Some(taken.start);
        self.cursor = taken.end;
        self.pivot = Some(taken);
    }

    /// The pointer moved there while pressed: the selection follows, by whole
    /// words after a double click.
    pub fn drag(&mut self, shown: usize) {
        let at = self.under(shown);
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

    /// Hands over the content and empties the field.
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        self.anchor = None;
        self.pivot = None;
        self.history = History::default();
        std::mem::take(&mut *self.text)
    }
}
