// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where terminal cells are in a drawing area.

use crate::terminal::{CellPoint, TerminalSize};

/// Turns the small movements of a wheel or a trackpad into whole lines.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wheel {
    pending: f32,
}

impl Wheel {
    /// Whole lines reached after a movement of `distance`, in the unit of
    /// `line_height`.
    pub fn lines(&mut self, distance: f32, line_height: f32) -> i32 {
        if distance * self.pending < 0.0 {
            self.pending = 0.0;
        }
        self.pending += distance;
        // Truncation is the intent: the remainder waits for the next movement.
        let lines = (self.pending / line_height) as i32;
        self.pending -= lines as f32 * line_height;
        lines
    }
}

/// A grid of equal cells whose top left corner is the origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellGrid {
    /// Width of a cell, in the unit of the positions.
    pub cell_width: f32,
    /// Height of a cell.
    pub cell_height: f32,
    /// Number of columns.
    pub columns: u16,
    /// Number of rows.
    pub rows: u16,
}

impl CellGrid {
    /// The largest grid of whole cells that an area holds.
    pub fn fitting(width: f32, height: f32, cell_width: f32, cell_height: f32) -> Self {
        // Truncation is the intent: only whole cells count.
        let size = TerminalSize::new((width / cell_width) as u16, (height / cell_height) as u16);
        Self {
            cell_width,
            cell_height,
            columns: size.columns,
            rows: size.rows,
        }
    }

    /// Lines a selection dragged to `y`, above or below the cells, scrolls at
    /// each tick: positive into the history, more the further out, 0 inside.
    pub fn drag_scroll(&self, y: f32) -> i32 {
        const FASTEST: f32 = 4.0;
        let height = f32::from(self.rows) * self.cell_height;
        let further = |out: f32| 1 + (out / self.cell_height).min(FASTEST) as i32;
        if y < 0.0 {
            further(-y)
        } else if y >= height {
            -further(y - height)
        } else {
            0
        }
    }

    /// The cell under a position; a position outside gives the nearest cell.
    pub fn cell_at(&self, x: f32, y: f32) -> CellPoint {
        let width = f32::from(self.columns) * self.cell_width;
        let last_column = self.columns.saturating_sub(1);
        let column = ((x / self.cell_width).max(0.0) as u16).min(last_column);
        let row = ((y / self.cell_height).max(0.0) as u16).min(self.rows.saturating_sub(1));
        let right_half = if x >= width {
            true
        } else {
            x - f32::from(column) * self.cell_width > self.cell_width / 2.0
        };
        CellPoint {
            column,
            row,
            right_half,
        }
    }
}

/// Whether a list goes on under what is seen of it: `furthest` is how far it
/// scrolls, `offset` where it is, negative once scrolled down. An offset past an
/// end, as a wheel leaves it until the next drawing, counts as that end.
pub fn more_below(furthest: f32, offset: f32) -> bool {
    furthest + offset.min(0.0) > 1.0
}
