// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel at the side of the terminals, one at a time: when it opens, takes
//! the keyboard and closes, and where it stands.

use crate::terminal::LEAST_COLUMNS;

/// Its width.
pub const WIDTH: f32 = 340.0;
/// What surrounds a terminal across, its borders and margins.
const AROUND: f32 = 10.0;

/// What the panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The snippets.
    Snippets,
    /// The tunnels.
    Tunnels,
    /// The files of the server of a pane.
    Files,
}

/// Whether the files are offered to a tab of `panes` panes. They are those of
/// one server: beside several, nothing says which.
pub fn offers_files(panes: usize) -> bool {
    panes <= 1
}

/// What asking for a panel does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Shows it, with the keyboard.
    Open,
    /// Gives it the keyboard.
    Focus,
    /// Takes it away.
    Close,
}

/// What its shortcut or a menu does, while `open` is shown and has the keyboard
/// or not.
pub fn asked(open: Option<Side>, wanted: Side, has_keyboard: bool) -> Asked {
    match open {
        Some(open) if open == wanted && has_keyboard => Asked::Close,
        Some(open) if open == wanted => Asked::Focus,
        _ => Asked::Open,
    }
}

/// What its button in the bar does.
pub fn toggled(open: Option<Side>, wanted: Side) -> Asked {
    if open == Some(wanted) {
        Asked::Close
    } else {
        Asked::Open
    }
}

/// Whether it stands beside the terminals, in a window `room` wide whose cells
/// are `cell` wide: they must keep their fewest columns. Otherwise it goes over
/// them.
pub fn beside(room: f32, cell: f32) -> bool {
    room - WIDTH >= f32::from(LEAST_COLUMNS) * cell + AROUND
}
