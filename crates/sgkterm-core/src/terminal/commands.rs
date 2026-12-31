// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the commands are in the history. When the shell says one begins or
//! ends, a character that shows nothing is left on the line concerned: it goes
//! up into the history, follows a resize and goes away with the line, which a
//! number of row kept apart would not do once the history is full.

use alacritty_terminal::{
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{TermMode, cell::Flags},
};

use super::{CellPoint, Mark, Terminal, keyboard::Keyboard, marks::Signal, pictures};

// Private use, in the last plane: what is left on the lines, after the
// characters that show.
/// On the first line of a command.
const STARTED: char = '\u{10ff00}';
/// On the last line of its output.
const ENDED: char = '\u{10ff01}';
/// On the last line of the command.
const BODY: char = '\u{10ff02}';
/// On the last cell of a prompt.
const PROMPT: char = '\u{10ff03}';
/// Around the command the shell said it ran.
const TEXT: char = '\u{10ff04}';
const TEXT_END: char = '\u{10ff05}';
/// On the last cell of a prompt asking for the rest of a command.
const CONTINUED: char = '\u{10ff06}';
/// Before the prompt of the right side.
const RIGHT: char = '\u{10ff07}';
/// The first of the 256 marks giving the status a command ended with.
const STATUS: char = '\u{10fd00}';
/// The first of the 256 marks left where a follower of the output read up to.
const READ: char = '\u{10fc00}';
/// Most lines of the output of a command in its record: what ends it matters,
/// and reading it all would hold up the interface.
const OUTPUT: usize = 500;
/// Marks of one kind: a status, or a reading.
const KINDS: u32 = 256;
/// How far up a command is looked for its prompt.
const TALLEST: i32 = 200;

/// Whether a character is one of those left on the lines: nothing after the
/// first of them in a cell shows.
pub(super) fn is_mark(character: char) -> bool {
    (STARTED..=RIGHT).contains(&character)
        || numbered(STATUS, character).is_some()
        || numbered(READ, character).is_some()
}

/// `text` without what was left on its lines, nor the cells of the pictures.
pub(super) fn without_marks(text: &str) -> String {
    let mut clean = pictures::without_placeholders(text);
    let mut said = false;
    clean.retain(|character| {
        said = (said || character == TEXT) && character != TEXT_END;
        !said && !is_mark(character)
    });
    clean
}

/// The number a mark of the kind beginning at `first` stands for.
fn numbered(first: char, character: char) -> Option<u32> {
    u32::from(character)
        .checked_sub(u32::from(first))
        .filter(|&number| number < KINDS)
}

/// A command the shell delimited, as it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRecord {
    /// What was typed.
    pub command: String,
    /// What it wrote.
    pub output: String,
    /// The status it ended with, when the shell said it.
    pub status: Option<i32>,
    /// Whether it still runs.
    pub running: bool,
}

/// Whether a command could be put at the prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    /// The shell waits at an empty line.
    Empty,
    /// It waits, something already typed.
    Typed,
    /// A command or a full-screen program runs.
    Busy,
    /// The shell signals nothing: it cannot be known.
    Unfollowed,
}

/// What was written since a position of the output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    /// The complete lines since.
    pub text: String,
    /// Where the next reading starts from.
    pub position: Option<u32>,
    /// Whether lines went missing: the position left the history.
    pub lost: bool,
}

impl Terminal {
    /// Whether a full-screen program holds the screen.
    pub fn full_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// Whether the shell waits for a command, and at an empty line.
    pub fn readiness(&self) -> Readiness {
        if self.full_screen() {
            return Readiness::Busy;
        }
        if !self.heard {
            return Readiness::Unfollowed;
        }
        if !self.at_prompt {
            return Readiness::Busy;
        }
        let cursor = self.term.grid().cursor.point;
        let prompt = (self.term.topmost_line().0..=cursor.line.0)
            .rev()
            .map(Line)
            .find_map(|line| Some((line, self.marked_column(line, &[PROMPT])?)));
        let Some((line, column)) = prompt else {
            return Readiness::Busy;
        };
        if self.typed_up_to(line, column + 1, cursor) {
            Readiness::Typed
        } else {
            Readiness::Empty
        }
    }

    /// Whether something is written from a column of the line of a prompt to
    /// the cursor, the cell under it included. What stands further right is
    /// not typed text: a shell may write a second prompt there.
    fn typed_up_to(&self, first: Line, from: usize, cursor: Point) -> bool {
        (first.0..=cursor.line.0).map(Line).any(|line| {
            let start = if line == first { from } else { 0 };
            let end = if line == cursor.line {
                cursor.column.0 + 1
            } else {
                self.term.columns()
            };
            (start..end.min(self.term.columns())).any(|column| {
                !matches!(self.term.grid()[line][Column(column)].c, ' ' | '\t' | '\0')
            })
        })
    }

    /// The last `count` commands the shell delimited, the oldest first.
    pub fn command_records(&self, count: usize) -> Vec<CommandRecord> {
        if !self.marked || self.full_screen() {
            return Vec::new();
        }
        let mut records: Vec<_> = self
            .commands_above(self.term.bottommost_line())
            .take(count)
            .map(|first| self.record(first))
            .collect();
        records.reverse();
        records
    }

    fn record(&self, first: Line) -> CommandRecord {
        let last = self.command_end(first);
        // Read from the screen: the text the shell says is not shown.
        let prompt = (first.0..=last.0)
            .map(Line)
            .find_map(|line| Some((line, self.marked_column(line, &[PROMPT])?)));
        let command = match prompt {
            Some((line, column)) => self.visible(line, column + 1, last),
            None => self.visible(first, 0, last),
        };
        let next = self.next_command(first);
        let below = next.unwrap_or(self.term.bottommost_line() + 1);
        let ended = (first.0..below.0)
            .map(Line)
            .find(|&line| self.bears(line, ENDED));
        let status = ended.and_then(|line| {
            let marks = self.term.grid()[line][Column(0)].zerowidth()?;
            let number = marks
                .iter()
                .rev()
                .find_map(|&mark| numbered(STATUS, mark))?;
            i32::try_from(number).ok()
        });
        let output = self
            .output_of(first)
            .map(|(from, to)| {
                let kept = self.back(to, OUTPUT, from);
                let text = self.visible(kept, 0, to);
                if kept > from {
                    format!("[…]\n{text}")
                } else {
                    text
                }
            })
            .unwrap_or_default();
        CommandRecord {
            command,
            output,
            status,
            running: ended.is_none() && next.is_none() && !self.at_prompt,
        }
    }

    /// What [`Terminal::follow`] would give, without moving the position.
    pub fn peek(&self, position: Option<u32>, count: usize) -> String {
        self.since(position, count).1
    }

    /// The complete lines written since `position`, at most `count` of them,
    /// or the last ones without a position. A line still being written waits.
    pub fn follow(&mut self, position: Option<u32>, count: usize) -> Followed {
        let (lost, text, bottom) = self.since(position, count);
        let Some(bottom) = bottom else {
            return Followed {
                text,
                position,
                lost,
            };
        };
        let next = position.map_or(0, |number| (number + 1) % KINDS);
        if let Some(mark) = char::from_u32(u32::from(READ) + next) {
            self.term.grid_mut()[bottom][Column(0)].push_zerowidth(mark);
        }
        Followed {
            text,
            position: Some(next),
            lost,
        }
    }

    /// Whether the position was lost, the complete lines since it, and the row
    /// of the last of them when there is any.
    fn since(&self, position: Option<u32>, count: usize) -> (bool, String, Option<Line>) {
        let cursor = self.term.grid().cursor.point;
        let bottom: Line = cursor.line - 1;
        let top = self.term.topmost_line();
        if self.full_screen() || bottom < top {
            return (false, String::new(), None);
        }
        let mark = position.and_then(|number| char::from_u32(u32::from(READ) + number % KINDS));
        let read = mark.and_then(|mark| {
            (top.0..=bottom.0)
                .rev()
                .map(Line)
                .find(|&line| self.bears(line, mark))
        });
        let lost = position.is_some() && read.is_none();
        let from = read.map_or(top, |line| line + 1);
        if from > bottom {
            return (lost, String::new(), None);
        }
        let first = self.back(bottom, count, from);
        (lost, self.visible(first, 0, bottom), Some(bottom))
    }

    /// Whether the shell ever said where a prompt or a command is.
    pub fn hears_the_shell(&self) -> bool {
        self.heard
    }

    /// Keeps what the shell just said of a command.
    pub(super) fn pin(&mut self, signal: Signal) {
        let alternate = self.term.mode().contains(TermMode::ALT_SCREEN);
        match signal {
            Signal::Keyboard(request) => {
                if let Some(reply) = self.keyboard.take(request, alternate) {
                    self.events.send_event(Event::PtyWrite(reply));
                }
            }
            Signal::Reset => self.keyboard = Keyboard::default(),
            // A full-screen program has no history to go through.
            _ if alternate => {}
            Signal::Command(command) => self.saying = Some(command),
            Signal::Prompt => {
                self.heard = true;
                self.pin_prompt(PROMPT);
            }
            Signal::Continuation => self.pin_prompt(CONTINUED),
            Signal::RightPrompt => self.pin_prompt(RIGHT),
            Signal::Mark(mark) => {
                self.heard = true;
                self.pin_mark(mark);
            }
        }
    }

    /// Marks the cell before the cursor, the last of the prompt: the one under
    /// the cursor is yet to be written, which would wipe what it bears.
    fn pin_prompt(&mut self, mark: char) {
        let cursor = self.term.grid().cursor.point;
        if cursor.column.0 > 0 {
            let cell = &mut self.term.grid_mut()[cursor.line][cursor.column - 1];
            cell.push_zerowidth(mark);
            self.at_prompt |= mark != RIGHT;
        }
    }

    fn pin_mark(&mut self, mark: Mark) {
        match mark {
            Mark::Started => self.keyboard.command_started(),
            Mark::Ended(_) => self.keyboard.command_ended(),
        }
        let said = self.saying.take();
        let cursor = self.term.grid().cursor.point;
        // Said after a line break, it is about the line just left.
        let line = if cursor.column.0 > 0 {
            cursor.line
        } else {
            cursor.line - 1
        };
        if line < self.term.topmost_line() {
            return;
        }
        self.marked = true;
        if let Mark::Ended(status) = mark {
            self.leave(line, ENDED);
            let status = status
                .and_then(|status| u32::try_from(status).ok())
                .filter(|&status| status < KINDS)
                .and_then(|status| char::from_u32(u32::from(STATUS) + status));
            if let Some(status) = status {
                self.term.grid_mut()[line][Column(0)].push_zerowidth(status);
            }
            return;
        }
        self.chosen = None;
        self.at_prompt = false;
        let last = self.line_start(line);
        // A command of several lines begins at its prompt, or as many lines up
        // as the shell said it has.
        let first = self.prompt_above(last).map_or_else(
            || {
                let breaks = said.as_ref().map_or(0, |said| said.matches('\n').count());
                (0..breaks).fold(last, |line, _| {
                    if line > self.term.topmost_line() {
                        self.line_start(line - 1)
                    } else {
                        line
                    }
                })
            },
            |prompt| self.line_start(prompt),
        );
        self.leave(first, STARTED);
        self.leave(last, BODY);
        if let Some(said) = said
            && !self.bears(first, TEXT)
        {
            let cell = &mut self.term.grid_mut()[first][Column(0)];
            cell.push_zerowidth(TEXT);
            for character in said.chars().filter(|&c| !is_mark(c)) {
                cell.push_zerowidth(character);
            }
            cell.push_zerowidth(TEXT_END);
        }
    }

    fn leave(&mut self, line: Line, mark: char) {
        if !self.bears(line, mark) {
            self.term.grid_mut()[line][Column(0)].push_zerowidth(mark);
        }
    }

    /// The first row of the written line `line` is on. A line filled with
    /// blanks after an output without a last line break runs on to the next:
    /// the end marked there stops.
    fn line_start(&self, mut line: Line) -> Line {
        while line > self.term.topmost_line()
            && self.wraps(line - 1)
            && !self.bears(line - 1, ENDED)
        {
            line -= 1;
        }
        line
    }

    /// The row of the prompt of the command ending on `line`, when marked.
    fn prompt_above(&self, mut line: Line) -> Option<Line> {
        let top = self.term.topmost_line().max(line - TALLEST);
        while line < self.term.bottommost_line() && self.wraps(line) {
            line += 1;
        }
        while line >= top {
            if self.marked_column(line, &[PROMPT]).is_some() {
                return Some(line);
            }
            if self.bears(line, ENDED) || self.bears(line, STARTED) {
                return None;
            }
            line -= 1;
        }
        None
    }

    /// The last column of a row bearing one of these marks.
    fn marked_column(&self, line: Line, wanted: &[char]) -> Option<usize> {
        let row = &self.term.grid()[line];
        (0..self.term.columns()).rev().find(|&column| {
            row[Column(column)]
                .zerowidth()
                .is_some_and(|marks| marks.iter().any(|mark| wanted.contains(mark)))
        })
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

    /// The line of the command acted on: the one pointed out, else the newest.
    fn acted_on(&self) -> Option<Line> {
        // Asked at each drawing of a menu: a shell that says nothing costs none.
        if !self.marked {
            return None;
        }
        self.chosen_line()
            .or_else(|| self.commands_above(self.term.bottommost_line()).next())
    }

    /// Where the next command after the one starting on `line` starts.
    fn next_command(&self, line: Line) -> Option<Line> {
        (line.0 + 1..=self.term.bottommost_line().0)
            .map(Line)
            .find(|&line| self.bears(line, STARTED))
    }

    /// The last row of the command starting on `line`.
    fn command_end(&self, line: Line) -> Line {
        let below = self
            .next_command(line)
            .unwrap_or(self.term.bottommost_line() + 1);
        let mut last = (line.0..below.0)
            .map(Line)
            .find(|&line| self.bears(line, BODY))
            .unwrap_or(line);
        while last < self.term.bottommost_line() && self.wraps(last) {
            last += 1;
        }
        last
    }

    fn output_of(&self, started: Line) -> Option<(Line, Line)> {
        let next = self.next_command(started);
        let below = next.unwrap_or(self.term.bottommost_line() + 1);
        let ended = (started.0..below.0)
            .map(Line)
            .find(|&line| self.bears(line, ENDED));
        // Running, it is at most where the cursor is.
        let last = ended
            .unwrap_or_else(|| next.map_or(self.term.grid().cursor.point.line, |next| next - 1));
        let first = self.command_end(started) + 1;
        (first <= last).then_some((first, last))
    }

    fn output_lines(&self) -> Option<(Line, Line)> {
        self.output_of(self.acted_on()?)
    }

    /// Selects what the command on the row clicked, or writing it, wrote. Says
    /// whether there was any.
    pub fn select_output_at(&mut self, point: CellPoint) -> bool {
        let line = self.line_at(point.row);
        let output = self
            .commands_above(line)
            .next()
            .and_then(|started| self.output_of(started))
            .filter(|&(_, last)| line <= last);
        let Some((first, last)) = output else {
            return false;
        };
        let start = Point::new(first, Column(0));
        let mut selection = Selection::new(SelectionType::Lines, start, Side::Left);
        selection.update(Point::new(last, self.term.last_column()), Side::Right);
        self.term.selection = Some(selection);
        true
    }

    fn is_blank(&self, line: Line) -> bool {
        (0..self.term.columns()).all(|column| self.term.grid()[line][Column(column)].c == ' ')
    }

    fn line_at(&self, row: u16) -> Line {
        let shown = i32::try_from(self.term.grid().display_offset()).unwrap_or(i32::MAX);
        Line(i32::from(row) - shown)
    }

    /// The keys that take the cursor where a click was, in the command being
    /// typed at a prompt; none elsewhere, so that a click types nothing.
    pub fn cursor_moves(&self, point: CellPoint) -> Option<Vec<u8>> {
        let mode = *self.term.mode();
        if !self.at_prompt
            || mode.contains(TermMode::ALT_SCREEN)
            || self.term.grid().display_offset() != 0
        {
            return None;
        }
        let cursor = self.term.grid().cursor.point;
        // The command being typed begins after the nearest prompt: what came
        // before a continuation prompt is beyond editing.
        let mut first = self.line_start(cursor.line);
        let start_column = loop {
            let column = (first.0..=cursor.line.0)
                .map(Line)
                .find_map(|line| self.marked_column(line, &[PROMPT, CONTINUED]));
            if let Some(column) = column {
                break column;
            }
            if first <= self.term.topmost_line()
                || cursor.line.0 - first.0 > TALLEST
                || self.bears(first - 1, ENDED)
                || self.bears(first - 1, STARTED)
            {
                return None;
            }
            first = self.line_start(first - 1);
        };
        // Its other lines are those written under it.
        let bottom = self.term.bottommost_line();
        let mut last = cursor.line;
        while last < bottom && (self.wraps(last) || !self.is_blank(last + 1)) {
            last += 1;
        }
        let clicked = self.line_at(point.row);
        if clicked < first || clicked > last {
            return None;
        }
        // One place for each character, and one for each line break.
        let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        let (mut here, mut there, mut start) = (0_usize, 0_usize, 0_usize);
        let (mut base, mut at, mut end) = (0, 0, 0);
        let (mut cursor_at, mut clicked_at) = (None, None);
        for line in (first.0..=last.0).map(Line) {
            let right = self.marked_column(line, &[RIGHT]);
            let prompt = self.marked_column(line, &[PROMPT, CONTINUED]);
            for column in 0..self.term.columns() {
                let cell = &self.term.grid()[line][Column(column)];
                if !cell.flags.intersects(spacers) {
                    at += 1;
                }
                // A wide character is met at either of its cells.
                if line == cursor.line && column == cursor.column.0 {
                    cursor_at = Some(at - 1);
                }
                if line == clicked && column == usize::from(point.column) {
                    clicked_at = Some(at - 1);
                }
                if cell.c != ' ' && right.is_none_or(|right| column <= right) {
                    end = at;
                }
                if prompt == Some(column) && column == start_column && base == 0 {
                    start = at;
                }
            }
            if line < last && self.wraps(line) {
                continue;
            }
            let length = cursor_at.map_or(end, |cursor| end.max(cursor));
            if let Some(cursor) = cursor_at.take() {
                here = base + cursor;
            }
            if let Some(clicked) = clicked_at.take() {
                there = base + clicked.min(length);
            }
            base += length + 1;
            (at, end) = (0, 0);
        }
        let there = there.max(start);
        let key = if there < here { 'D' } else { 'C' };
        let introducer = if mode.contains(TermMode::APP_CURSOR) {
            'O'
        } else {
            '['
        };
        let moves = format!("\x1b{introducer}{key}").repeat(there.abs_diff(here));
        (!moves.is_empty()).then(|| moves.into_bytes())
    }

    /// Whether there is an output to copy.
    pub fn has_output(&self) -> bool {
        self.output_lines().is_some()
    }

    /// What the command pointed out wrote, else the last one, so far while it
    /// runs.
    pub fn last_output(&self) -> Option<String> {
        let (first, last) = self.output_lines()?;
        let mut text = self.text_between(Point::new(first, Column(0)), last)?;
        if self.bears(last, ENDED) && self.marked_unended(last) {
            text.pop();
            text.truncate(text.trim_end_matches(['\n', ' ']).len());
        }
        (!text.is_empty()).then_some(text)
    }

    /// Whether zsh marked on `line` an output without a last line break: a
    /// `%`, or `#` for root, bold and reversed, then blanks up to the next line,
    /// where its prompt goes. The mark shows, but the command did not write it.
    fn marked_unended(&self, line: Line) -> bool {
        if !self.wraps(line) {
            return false;
        }
        let row = &self.term.grid()[line];
        (0..self.term.columns())
            .rev()
            .map(|column| &row[Column(column)])
            .find(|cell| cell.c != ' ')
            .is_some_and(|cell| {
                matches!(cell.c, '%' | '#') && cell.flags.contains(Flags::BOLD | Flags::INVERSE)
            })
    }

    /// The command pointed out, else the last one, when the shell delimits it.
    pub fn command(&self) -> Option<String> {
        let first = self.acted_on()?;
        let last = self.command_end(first);
        let said = self.said_on(first);
        if let Some(said) = said.filter(|said| self.shows(first, last, said)) {
            return Some(said);
        }
        let (prompt, column) = (first.0..=last.0)
            .map(Line)
            .find_map(|line| Some((line, self.marked_column(line, &[PROMPT])?)))?;
        let mut command = String::new();
        let mut line = prompt;
        let mut from = column + 1;
        while line <= last {
            let mut end = line;
            while end < last && self.wraps(end) {
                end += 1;
            }
            let start = Point::new(line, Column(from.min(self.term.columns() - 1)));
            let text = self.text_between(start, end).unwrap_or_default();
            command.push_str(&text);
            command.push('\n');
            line = end + 1;
            from = if line <= last {
                self.marked_column(line, &[CONTINUED])
                    .map_or(0, |column| column + 1)
            } else {
                0
            };
        }
        let command = command.trim_end_matches('\n');
        (!command.is_empty()).then(|| command.to_owned())
    }

    fn text_between(&self, start: Point, last: Line) -> Option<String> {
        let end = Point::new(last, self.term.last_column());
        let text = without_marks(&self.term.bounds_to_string(start, end));
        let text = text.trim_end_matches(['\n', ' ']);
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// The command the shell said, kept on `line`.
    fn said_on(&self, line: Line) -> Option<String> {
        let marks = self.term.grid()[line][Column(0)].zerowidth()?;
        let start = marks.iter().position(|&mark| mark == TEXT)? + 1;
        let said: String = marks[start..]
            .iter()
            .take_while(|&&mark| mark != TEXT_END)
            .collect();
        (!said.trim().is_empty()).then(|| said.trim_end().to_owned())
    }

    /// Whether what was said is what the lines show. A server may say anything:
    /// what is pasted must be what was read.
    fn shows(&self, first: Line, last: Line, said: &str) -> bool {
        let start = Point::new(first, Column(0));
        let end = Point::new(last, self.term.last_column());
        let shown = without_marks(&self.term.bounds_to_string(start, end));
        let squeezed =
            |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
        let mut shown = shown.lines();
        said.lines().all(|line| {
            let line = squeezed(line);
            shown.any(|row| squeezed(row).contains(&line))
        })
    }
}
