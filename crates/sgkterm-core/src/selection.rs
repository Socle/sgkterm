// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Choosing one or several lines of a list, as the lists of the system do.

use std::collections::BTreeSet;

/// The line the keyboard is on, and those marked to be acted on together. A
/// line is marked by what it stands for, so that it stays marked when the list
/// is reordered.
#[derive(Debug, Clone)]
pub(crate) struct Selection<T> {
    /// The rank of the highlighted line.
    pub cursor: usize,
    /// What the marked lines stand for.
    pub marked: BTreeSet<T>,
}

impl<T> Default for Selection<T> {
    fn default() -> Self {
        Self {
            cursor: 0,
            marked: BTreeSet::new(),
        }
    }
}

impl<T: Ord> Selection<T> {
    /// A click: that line alone.
    pub fn click(&mut self, rank: usize) {
        self.marked.clear();
        self.cursor = rank;
    }

    /// Marks a line, or unmarks it.
    pub fn toggle(&mut self, line: Option<T>) {
        if let Some(line) = line
            && !self.marked.remove(&line)
        {
            self.marked.insert(line);
        }
    }

    /// A Command-click: adds a line or takes it out. The line merely
    /// highlighted until then is part of the selection.
    pub fn command_click(&mut self, rank: usize, line: impl Fn(usize) -> Option<T>) {
        if self.marked.is_empty() && rank != self.cursor {
            self.toggle(line(self.cursor));
        }
        self.cursor = rank;
        self.toggle(line(rank));
    }

    /// A Shift-click: marks every line from the highlighted one to another.
    pub fn extend_to(&mut self, rank: usize, line: impl Fn(usize) -> Option<T>) {
        let (from, to) = (self.cursor.min(rank), self.cursor.max(rank));
        self.marked.extend((from..=to).filter_map(line));
        self.cursor = rank;
    }

    /// Unmarks everything, and says whether anything was marked.
    pub fn clear(&mut self) -> bool {
        let any = !self.marked.is_empty();
        self.marked.clear();
        any
    }

    /// Goes to the following line of `count`, or the preceding one.
    pub fn step(&mut self, forward: bool, count: usize) {
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            self.cursor = (self.cursor + step) % count;
        }
    }
}
