// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list of rows in columns, selected as the servers of the inventory are.

use super::{Dialog, Role, Target};
use crate::{i18n::Language, selection::Selection};

/// The rows a dialog lists.
#[derive(Debug, Clone)]
pub struct Table {
    /// The names of the columns.
    pub headings: Vec<String>,
    /// What designates each row, with its cells.
    rows: Vec<(u64, Vec<String>)>,
    selection: Selection<u64>,
    pub(super) language: Language,
    /// Whether a rule could file a server still waiting.
    pub(super) fileable: bool,
}

/// A row as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// A text for each column.
    pub cells: Vec<String>,
    /// Whether it is among those acted on together.
    pub marked: bool,
    /// Whether it is the one the keyboard is on.
    pub current: bool,
}

impl Table {
    pub(super) fn new(
        language: Language,
        headings: Vec<String>,
        rows: Vec<(u64, Vec<String>)>,
    ) -> Self {
        Self {
            headings,
            rows,
            selection: Selection::default(),
            language,
            fileable: false,
        }
    }

    fn id(&self, rank: usize) -> Option<u64> {
        self.rows.get(rank).map(|(id, _)| *id)
    }

    /// The rows acted on: those marked, else the highlighted one.
    pub(super) fn acted_on(&self) -> Vec<u64> {
        if self.selection.marked.is_empty() {
            return self.id(self.selection.cursor).into_iter().collect();
        }
        self.rows
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| self.selection.marked.contains(id))
            .collect()
    }

    /// The rows marked, none when only one is highlighted.
    pub(super) fn marked_ids(&self) -> Vec<u64> {
        self.rows
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| self.selection.marked.contains(id))
            .collect()
    }

    /// Whether there is no row.
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Puts the keyboard on the row of that rank, or on the last one.
    pub(super) fn select(&mut self, rank: usize) {
        self.selection.cursor = rank.min(self.rows.len().saturating_sub(1));
    }

    /// Takes over what was selected in the list this one replaces.
    pub(super) fn keep(&mut self, previous: &Self) {
        let place = |id| self.rows.iter().position(|(row, _)| *row == id);
        let current = previous.id(previous.selection.cursor).and_then(place);
        // A row gone leaves the highlight near where it was.
        let near = previous
            .selection
            .cursor
            .min(self.rows.len().saturating_sub(1));
        let marked = previous.selection.marked.iter().copied();
        self.selection.marked = marked.filter(|&id| place(id).is_some()).collect();
        self.selection.cursor = current.unwrap_or(near);
    }
}

impl Dialog {
    /// The rows listed, from the top.
    pub fn table_rows(&self) -> Vec<TableRow> {
        let Some(table) = &self.table else {
            return Vec::new();
        };
        table
            .rows
            .iter()
            .enumerate()
            .map(|(rank, (id, cells))| TableRow {
                cells: cells.clone(),
                marked: table.selection.marked.contains(id),
                current: table.selection.cursor == rank,
            })
            .collect()
    }

    /// Changes what is selected, then offers the buttons that can act on it.
    fn select_rows(&mut self, change: impl FnOnce(&mut Selection<u64>, &[(u64, Vec<String>)])) {
        if let Some(table) = &mut self.table {
            change(&mut table.selection, &table.rows);
            self.error = None;
            self.preview = None;
            self.offer_rows();
        }
    }

    /// Selects a row alone, as a click does.
    pub fn click_row(&mut self, rank: usize) {
        self.focus(Target::Table);
        self.select_rows(|selection, rows| {
            if rank < rows.len() {
                selection.click(rank);
            }
        });
    }

    /// Adds a row to the selection or takes it out, as a Command-click does.
    pub fn command_click_row(&mut self, rank: usize) {
        self.focus(Target::Table);
        self.select_rows(|selection, rows| {
            if rank < rows.len() {
                selection.command_click(rank, |rank| rows.get(rank).map(|(id, _)| *id));
            }
        });
    }

    /// Selects every row from the highlighted one to another, as a Shift-click
    /// does.
    pub fn shift_click_row(&mut self, rank: usize) {
        self.focus(Target::Table);
        self.select_rows(|selection, rows| {
            if rank < rows.len() {
                selection.extend_to(rank, |rank| rows.get(rank).map(|(id, _)| *id));
            }
        });
    }

    /// Marks the highlighted row, or unmarks it.
    pub fn mark_row(&mut self) {
        self.select_rows(|selection, rows| {
            let current = rows.get(selection.cursor).map(|(id, _)| *id);
            selection.toggle(current);
        });
    }

    /// Marks every row.
    pub fn mark_all_rows(&mut self) {
        self.select_rows(|selection, rows| {
            selection.marked = rows.iter().map(|(id, _)| *id).collect();
        });
    }

    /// Unmarks every row, and says whether any was marked.
    pub fn clear_row_marks(&mut self) -> bool {
        let mut any = false;
        self.select_rows(|selection, _| any = selection.clear());
        any
    }

    /// Highlights the following row, or the preceding one.
    pub(super) fn walk_rows(&mut self, forward: bool) {
        self.select_rows(|selection, rows| selection.step(forward, rows.len()));
    }

    /// What Return chooses among the rows: editing the only one selected.
    pub(super) fn enter_row(&self) -> Option<Role> {
        let one = self.table.as_ref()?.acted_on().len() == 1;
        one.then_some(Role::EditRule)
    }
}
