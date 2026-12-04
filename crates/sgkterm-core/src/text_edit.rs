// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the fields of one line and of several share: the keys that edit them,
//! words, and what can be undone.

use std::ops::Range;

use zeroize::Zeroizing;

use crate::{menu::TextAction, shortcuts::System, text_area::Movement};

/// Most changes that can be undone.
const STEPS: usize = 100;

/// The modifiers held with a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    /// The Command key of a Mac.
    pub command: bool,
    /// The Control key.
    pub control: bool,
    /// The Option key of a Mac, Alt elsewhere.
    pub alt: bool,
    /// The Shift key.
    pub shift: bool,
}

/// What a key asks of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Moves the cursor, selecting what it passes over when the flag is set.
    Move(Movement, bool),
    /// Erases the selection, or from the cursor to there.
    Erase(Movement),
    /// Selects everything.
    SelectAll,
    /// Takes the last change back.
    Undo,
    /// Makes it again.
    Redo,
}

/// What a key does to a field, by the habits of the system; none when it is not
/// one of a field. The arrows going up and down are left alone unless a
/// modifier says they are meant for the text: they walk the lists.
pub fn edit_of(system: System, key: &str, held: Held) -> Option<Edit> {
    use Movement::{Left, LineEnd, LineStart, Right, WordLeft, WordRight};

    let (primary, by_word, to_end) = match system {
        System::Mac => (held.command, held.alt, held.command),
        System::Linux => (held.control, held.control, false),
    };
    let moved = |movement| Some(Edit::Move(movement, held.shift));
    match key {
        "left" if to_end => moved(LineStart),
        "right" if to_end => moved(LineEnd),
        "left" if by_word => moved(WordLeft),
        "right" if by_word => moved(WordRight),
        "left" => moved(Left),
        "right" => moved(Right),
        "up" if to_end || held.shift => moved(LineStart),
        "down" if to_end || held.shift => moved(LineEnd),
        "home" => moved(LineStart),
        "end" => moved(LineEnd),
        "backspace" if to_end => Some(Edit::Erase(LineStart)),
        "backspace" if by_word => Some(Edit::Erase(WordLeft)),
        "backspace" => Some(Edit::Erase(Left)),
        "delete" if by_word => Some(Edit::Erase(WordRight)),
        "delete" => Some(Edit::Erase(Right)),
        "a" if primary => Some(Edit::SelectAll),
        "z" if primary && held.shift => Some(Edit::Redo),
        "z" if primary => Some(Edit::Undo),
        "y" if primary && system == System::Linux => Some(Edit::Redo),
        // The habit macOS keeps from older editors.
        "a" if system == System::Mac && held.control => moved(LineStart),
        "e" if system == System::Mac && held.control => moved(LineEnd),
        _ => None,
    }
}

/// The keys of the clipboard in a text field, where no menu binds them: on Linux
/// those of a terminal hold Shift, which a field does not ask for.
pub fn clipboard_keys(system: System) -> &'static [(&'static str, TextAction)] {
    match system {
        System::Mac => &[],
        System::Linux => &[
            ("ctrl-c", TextAction::Copy),
            ("ctrl-x", TextAction::Cut),
            ("ctrl-v", TextAction::Paste),
            ("ctrl-insert", TextAction::Copy),
            ("shift-insert", TextAction::Paste),
        ],
    }
}

/// What a character is part of: spaces, a word, or the signs between words.
fn class(character: char) -> u8 {
    if character.is_whitespace() {
        0
    } else if character.is_alphanumeric() || character == '_' {
        1
    } else {
        2
    }
}

/// The run of characters of one kind under a position: a word, spaces or signs.
/// At the end of the text, the one that ends it.
pub(crate) fn word_at(text: &str, at: usize) -> Range<usize> {
    let under = text
        .char_indices()
        .take_while(|&(start, _)| start <= at)
        .last();
    let Some((start, found)) = under else {
        return 0..0;
    };
    let kind = class(found);
    let before = text[..start]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| class(c) == kind)
        .last();
    let after = text[start..]
        .char_indices()
        .find(|&(_, c)| class(c) != kind);
    let end = after.map_or(text.len(), |(offset, _)| start + offset);
    before.map_or(start, |(first, _)| first)..end
}

/// The start of the word before a position, past what is between.
pub(crate) fn word_left(text: &str, at: usize) -> usize {
    let mut start = at;
    let mut found = false;
    for (position, character) in text[..at].char_indices().rev() {
        let word = class(character) == 1;
        if found && !word {
            break;
        }
        found |= word;
        start = position;
    }
    start
}

/// The end of the word after a position, past what is between.
pub(crate) fn word_right(text: &str, at: usize) -> usize {
    let mut found = false;
    for (offset, character) in text[at..].char_indices() {
        let word = class(character) == 1;
        if found && !word {
            return at + offset;
        }
        found |= word;
    }
    text.len()
}

/// A text, its cursor and where its selection started.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub text: Zeroizing<String>,
    pub cursor: usize,
    pub anchor: Option<usize>,
}

/// What can be undone and done again.
#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// Where the text typed last ended: what is typed there comes back with it.
    typing: Option<usize>,
}

impl History {
    /// Keeps what a change is about to replace. Text typed at `run`, right where
    /// the last one ended, is part of the same change.
    pub fn keep(&mut self, run: Option<usize>, now: impl FnOnce() -> Step) {
        self.undone.clear();
        if run.is_some() && run == self.typing {
            return;
        }
        if self.done.len() == STEPS {
            self.done.remove(0);
        }
        self.done.push(now());
    }

    /// Notes where typed text ended.
    pub fn typed(&mut self, end: usize) {
        self.typing = Some(end);
    }

    /// Ends the run of typed text: the cursor moved, or something else was done.
    pub fn pause(&mut self) {
        self.typing = None;
    }

    /// What was there before the last change.
    pub fn undo(&mut self, now: impl FnOnce() -> Step) -> Option<Step> {
        self.pause();
        let step = self.done.pop()?;
        self.undone.push(now());
        Some(step)
    }

    /// What the last change undone had made.
    pub fn redo(&mut self, now: impl FnOnce() -> Step) -> Option<Step> {
        self.pause();
        let step = self.undone.pop()?;
        self.done.push(now());
        Some(step)
    }
}
