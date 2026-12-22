// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the commands are in the history. When the shell says one begins or
//! ends, a character that shows nothing is left on the line concerned: it goes
//! up into the history, follows a resize and goes away with the line, which a
//! number of row kept apart would not do once the history is full.

use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point},
    term::TermMode,
};

use super::{Mark, Terminal, pictures};

/// Left on the line of a command: private use, in the last plane.
const STARTED: char = '\u{10ff00}';
/// Left on the last line of its output.
const ENDED: char = '\u{10ff01}';

/// Whether a character is one of those left on the lines.
pub(super) fn is_mark(character: char) -> bool {
    matches!(character, STARTED | ENDED)
}

/// `text` without what was left on its lines, nor the cells of the pictures.
pub(super) fn without_marks(text: &str) -> String {
    let mut clean = pictures::without_placeholders(text);
    clean.retain(|character| !is_mark(character));
    clean
}

impl Terminal {
    /// Leaves on its line what the shell just said of a command.
    pub(super) fn pin_command(&mut self, mark: Mark) {
        // A full-screen program has no history to go through.
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let cursor = self.term.grid().cursor.point;
        // Said after a line break, it is about the line just left.
        let mut line = if cursor.column.0 > 0 {
            cursor.line
        } else {
            cursor.line - 1
        };
        if line < self.term.topmost_line() {
            return;
        }
        let character = match mark {
            Mark::Started => {
                while line > self.term.topmost_line() && self.wraps(line - 1) {
                    line -= 1;
                }
                STARTED
            }
            Mark::Ended(_) => ENDED,
        };
        if !self.bears(line, character) {
            self.term.grid_mut()[line][Column(0)].push_zerowidth(character);
        }
        self.marked = true;
    }

    fn bears(&self, line: Line, mark: char) -> bool {
        self.term.grid()[line][Column(0)]
            .zerowidth()
            .is_some_and(|marks| marks.contains(&mark))
    }

    /// Puts at the top of the view the command before what it shows, or after
    /// it when not `older`; past the last one, the live screen is shown. Says
    /// whether the view moved.
    pub fn jump_to_command(&mut self, older: bool) -> bool {
        let shown = self.term.grid().display_offset();
        let top = Line(-i32::try_from(shown).unwrap_or(i32::MAX));
        if !self.marked {
            return false;
        }
        let marked = |line: &Line| self.bears(*line, STARTED);
        let found = if older {
            (self.term.topmost_line().0..top.0)
                .rev()
                .map(Line)
                .find(marked)
        } else {
            (top.0 + 1..=self.term.bottommost_line().0)
                .map(Line)
                .find(marked)
        };
        // A command still on the live screen cannot be brought to the top.
        let target = match found {
            Some(line) => usize::try_from(-line.0).unwrap_or_default(),
            None if older => return false,
            None => 0,
        };
        let delta =
            i32::try_from(target).unwrap_or(i32::MAX) - i32::try_from(shown).unwrap_or(i32::MAX);
        self.term.scroll_display(Scroll::Delta(delta));
        self.term.grid().display_offset() != shown
    }

    /// The first and last lines of what the last command wrote, when it wrote.
    fn output_lines(&self) -> Option<(Line, Line)> {
        // Asked at each drawing of a menu: a shell that says nothing costs none.
        if !self.marked {
            return None;
        }
        let (top, bottom) = (self.term.topmost_line(), self.term.bottommost_line());
        let started = (top.0..=bottom.0)
            .rev()
            .map(Line)
            .find(|&line| self.bears(line, STARTED))?;
        let mut first = started;
        while first < bottom && self.wraps(first) {
            first += 1;
        }
        let ended = (started.0..=bottom.0)
            .map(Line)
            .find(|&line| self.bears(line, ENDED));
        // Running, it is at most where the cursor is.
        let last = ended.unwrap_or(self.term.grid().cursor.point.line);
        first += 1;
        (first <= last).then_some((first, last))
    }

    /// Whether the last command left something to copy.
    pub fn has_output(&self) -> bool {
        self.output_lines().is_some()
    }

    /// What the last command wrote, or wrote so far while it runs.
    pub fn last_output(&self) -> Option<String> {
        let (first, last) = self.output_lines()?;
        let end = Point::new(last, self.term.last_column());
        let text = self
            .term
            .bounds_to_string(Point::new(first, Column(0)), end);
        let text = without_marks(&text);
        let text = text.trim_end_matches(['\n', ' ']);
        (!text.is_empty()).then(|| text.to_owned())
    }
}
