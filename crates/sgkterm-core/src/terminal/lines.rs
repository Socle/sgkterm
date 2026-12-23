// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lines of a terminal as they were written, for what reads them: the search
//! and the links.

use std::collections::{BTreeMap, BTreeSet};

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::cell::Flags,
};

use super::{CellPoint, Found, Step, Terminal};
use crate::{
    links::{self, Address},
    search::Needle,
};

/// A line as the program wrote it, which the width may have cut in several rows.
struct Written {
    text: Vec<char>,
    /// The cell of each character.
    cells: Vec<Point>,
    /// The last row it takes.
    last: Line,
}

impl Terminal {
    /// Whether a row goes on in the next one.
    pub(super) fn wraps(&self, line: Line) -> bool {
        let last = self.term.last_column();
        self.term.grid()[line][last].flags.contains(Flags::WRAPLINE)
    }

    /// The row where the written line holding a row begins.
    fn first_row(&self, mut line: Line) -> Line {
        while line > self.term.topmost_line() && self.wraps(line - 1) {
            line -= 1;
        }
        line
    }

    /// The written line beginning at a row.
    fn written(&self, first: Line) -> Written {
        // Room for a whole row at once, rather than growing a cell at a time.
        let mut written = Written {
            text: Vec::with_capacity(self.term.columns()),
            cells: Vec::with_capacity(self.term.columns()),
            last: first,
        };
        loop {
            let row = &self.term.grid()[written.last];
            for column in 0..self.term.columns() {
                let cell = &row[Column(column)];
                let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
                if cell.flags.intersects(spacers) {
                    continue;
                }
                let character = if cell.c == '\t' { ' ' } else { cell.c };
                let marks = cell.zerowidth().unwrap_or_default();
                let marks = marks
                    .iter()
                    .take_while(|&&mark| !super::commands::is_mark(mark));
                for character in std::iter::once(&character).chain(marks) {
                    written.text.push(*character);
                    written.cells.push(Point::new(written.last, Column(column)));
                }
            }
            if !self.wraps(written.last) || written.last >= self.term.bottommost_line() {
                return written;
            }
            written.last += 1;
        }
    }

    /// The written lines touching the rows from `top` to `bottom`.
    fn written_between(&self, top: Line, bottom: Line) -> impl Iterator<Item = Written> {
        let mut next = self.first_row(top);
        std::iter::from_fn(move || {
            (next <= bottom).then(|| {
                let written = self.written(next);
                next = written.last + 1;
                written
            })
        })
    }

    /// Adds a cell to a set, with the second half of a wide character.
    fn mark(&self, cells: &mut BTreeSet<Point>, point: Point) {
        cells.insert(point);
        if self.term.grid()[point].flags.contains(Flags::WIDE_CHAR) {
            cells.insert(Point::new(point.line, point.column + 1));
        }
    }

    /// Looks for a text in the screen and its history. The occurrence reached is
    /// selected and brought into view; the others are marked until
    /// [`end_search`](Self::end_search).
    pub fn search(&mut self, query: &str, step: Step) -> Option<Found> {
        self.query = (!query.is_empty()).then(|| query.to_owned());
        self.query.as_ref()?;
        let needle = Needle::new(query);
        // From the oldest to the newest.
        let matches: Vec<(Point, Point)> = self
            .written_between(self.term.topmost_line(), self.term.bottommost_line())
            .flat_map(|line| {
                needle
                    .occurrences(&line.text)
                    .into_iter()
                    .map(move |range| (line.cells[range.start], line.cells[range.end - 1]))
            })
            .collect();
        let here = self
            .term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&self.term))
            .map(|range| range.start);
        let newest = matches.len().checked_sub(1);
        let reached = match here {
            None => newest,
            Some(here) => match step {
                Step::Stay => matches
                    .iter()
                    .rposition(|(start, _)| *start <= here)
                    .or(newest.map(|_| 0)),
                Step::Older => matches
                    .iter()
                    .rposition(|(start, _)| *start < here)
                    .or(newest),
                Step::Newer => matches
                    .iter()
                    .position(|(start, _)| *start > here)
                    .or(newest.map(|_| 0)),
            },
        };
        let Some(index) = reached else {
            self.term.selection = None;
            return None;
        };
        let (start, end) = matches[index];
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        self.term.selection = Some(selection);
        self.term.scroll_to_point(start);
        Some(Found {
            rank: matches.len() - index,
            total: matches.len(),
        })
    }

    /// Stops marking what was searched. The occurrence reached stays selected.
    pub fn end_search(&mut self) {
        self.query = None;
    }

    /// The cells to mark on the visible screen for the search under way.
    pub(super) fn searched_cells(&self) -> BTreeSet<Point> {
        let mut cells = BTreeSet::new();
        let Some(query) = &self.query else {
            return cells;
        };
        let top = Line(0) - self.term.grid().display_offset();
        let bottom = top + (self.term.screen_lines() - 1);
        let needle = Needle::new(query);
        for line in self.written_between(top, bottom) {
            for range in needle.occurrences(&line.text) {
                for point in &line.cells[range] {
                    self.mark(&mut cells, *point);
                }
            }
        }
        cells
    }

    /// The cells of the visible screen the patterns colour, with the place of
    /// their colour in the theme. Where two meet, the first pattern wins.
    pub(super) fn patterned_cells(&self) -> BTreeMap<Point, usize> {
        let mut cells = BTreeMap::new();
        if self.patterns.is_empty() {
            return cells;
        }
        let top = Line(0) - self.term.grid().display_offset();
        let bottom = top + (self.term.screen_lines() - 1);
        let needles: Vec<_> = self
            .patterns
            .iter()
            .map(|pattern| (Needle::new(&pattern.text), pattern.colour.index()))
            .collect();
        for line in self.written_between(top, bottom) {
            for (needle, colour) in &needles {
                for range in needle.occurrences(&line.text) {
                    for point in &line.cells[range] {
                        let mut marked = BTreeSet::new();
                        self.mark(&mut marked, *point);
                        for point in marked {
                            cells.entry(point).or_insert(*colour);
                        }
                    }
                }
            }
        }
        cells
    }

    /// The link at a point of the screen, with the cells it covers: the one the
    /// program set there, or else an address written in the text.
    fn link(&self, point: CellPoint) -> Option<(Address, BTreeSet<Point>)> {
        let (mut point, _) = self.grid_point(point);
        let flags = self.term.grid()[point].flags;
        if flags.contains(Flags::WIDE_CHAR_SPACER) && point.column.0 > 0 {
            point.column -= 1;
        }
        let line = self.written(self.first_row(point.line));
        let index = line.cells.iter().position(|cell| *cell == point)?;
        let set_by_program = |point: Point| self.term.grid()[point].hyperlink();
        let (address, range) = if let Some(link) = set_by_program(point) {
            let same = |cell: &&Point| set_by_program(**cell).as_ref() == Some(&link);
            let before = line.cells[..index].iter().rev().take_while(same).count();
            let after = line.cells[index..].iter().take_while(same).count();
            (links::address(link.uri()), index - before..index + after)
        } else {
            let range = links::detect(&line.text)
                .into_iter()
                .find(|range| range.contains(&index))?;
            let text: String = line.text[range.clone()].iter().collect();
            (links::address(&text), range)
        };
        let mut cells = BTreeSet::new();
        for point in &line.cells[range] {
            self.mark(&mut cells, *point);
        }
        Some((address, cells))
    }

    /// Where the link at a point of the screen leads.
    pub fn link_at(&self, point: CellPoint) -> Option<Address> {
        self.link(point).map(|(address, _)| address)
    }

    /// Tells where the pointer asks about links, if it does.
    pub fn hover(&mut self, point: Option<CellPoint>) {
        self.hovered = point;
    }

    /// Where the link under the pointer leads.
    pub fn hovered_link(&self) -> Option<Address> {
        self.link_at(self.hovered?)
    }

    /// The cells of the link under the pointer.
    pub(super) fn hovered_cells(&self) -> BTreeSet<Point> {
        self.hovered
            .and_then(|point| self.link(point))
            .map(|(_, cells)| cells)
            .unwrap_or_default()
    }
}
