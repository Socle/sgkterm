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
        if mark == Mark::Started {
            self.chosen = None;
        }
        let character = match mark {
            Mark::Started => {
                // A line filled with blanks after an output without a last
                // line break runs on to the next: the end marked there stops.
                while line > self.term.topmost_line()
                    && self.wraps(line - 1)
                    && !self.bears(line - 1, ENDED)
                {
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

    /// The lines of the commands from `bottom` up, the newest first.
    fn commands_above(&self, bottom: Line) -> impl Iterator<Item = Line> {
        (self.term.topmost_line().0..=bottom.0)
            .rev()
            .map(Line)
            .filter(|&line| self.bears(line, STARTED))
    }

    /// The line of the command pointed out. It is counted from the newest: a
    /// resize and a full history do not change that number.
    fn chosen_line(&self) -> Option<Line> {
        self.commands_above(self.term.bottommost_line())
            .nth(self.chosen?)
    }

    /// The rows of the view holding the command pointed out: the first, and
    /// how many.
    pub(super) fn chosen_rows(&self) -> Option<(usize, usize)> {
        let first = self.chosen_line()?;
        let mut last = first;
        while last < self.term.bottommost_line() && self.wraps(last) {
            last += 1;
        }
        let shown = i32::try_from(self.term.grid().display_offset()).ok()?;
        let rows = i32::from(self.size.rows);
        let (top, bottom) = ((first.0 + shown).max(0), (last.0 + shown).min(rows - 1));
        (top <= bottom).then(|| (top as usize, (bottom - top + 1) as usize))
    }

    /// Points out the command before the one pointed out, or after it when not
    /// `older`, and brings it to the top of the view as far as the history
    /// allows; past the newest, the live screen is shown. Says whether
    /// anything changed.
    pub fn jump_to_command(&mut self, older: bool) -> bool {
        if !self.marked {
            return false;
        }
        let shown = self.term.grid().display_offset();
        let bottom = self.term.bottommost_line();
        // The line at the top of a view the user moved into the history.
        let top = Line(-i32::try_from(shown).unwrap_or(i32::MAX));
        let chosen = match (self.chosen, older) {
            (Some(rank), true) if self.commands_above(bottom).nth(rank + 1).is_some() => {
                Some(rank + 1)
            }
            (Some(_), true) => return false,
            (Some(rank), false) => rank.checked_sub(1),
            // From the live screen, the newest; from further back, what is
            // beside the view.
            (None, true) => {
                let found = self.commands_above(bottom);
                let rank = found
                    .enumerate()
                    .find(|&(_, line)| shown == 0 || line < top)
                    .map(|(rank, _)| rank);
                match rank {
                    Some(rank) => Some(rank),
                    None => return false,
                }
            }
            (None, false) if shown == 0 => return false,
            (None, false) => self
                .commands_above(bottom)
                .take_while(|&line| line > top)
                .count()
                .checked_sub(1),
        };
        self.chosen = chosen;
        let target = self
            .chosen_line()
            .map_or(0, |line| usize::try_from(-line.0).unwrap_or_default());
        let delta =
            i32::try_from(target).unwrap_or(i32::MAX) - i32::try_from(shown).unwrap_or(i32::MAX);
        self.term.scroll_display(Scroll::Delta(delta));
        true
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
