// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame of a window where the desktop draws none, as GNOME under Wayland:
//! the buttons of the window, and the places that resize it.

use crate::i18n::Text;

/// A button of the window, as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Puts the window away.
    Minimize,
    /// Makes it fill the screen.
    Maximize,
    /// Gives it back the size it had.
    Restore,
    /// Closes it.
    Close,
}

impl Control {
    /// Its name.
    pub fn label(self) -> Text {
        match self {
            Self::Minimize => Text::MinimizeWindow,
            Self::Maximize => Text::MaximizeWindow,
            Self::Restore => Text::RestoreWindow,
            Self::Close => Text::Close,
        }
    }
}

/// A button the desktop places in its title bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// That which puts the window away.
    Minimize,
    /// That which enlarges it, or restores it.
    Maximize,
    /// That which closes it.
    Close,
}

/// Where the desktop places its buttons, each side from left to right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// At the left end of the bar.
    pub left: Vec<Placed>,
    /// At its right end.
    pub right: Vec<Placed>,
}

impl Default for Placement {
    /// The three on the right, for a desktop that says nothing.
    fn default() -> Self {
        Self {
            left: Vec::new(),
            right: vec![Placed::Minimize, Placed::Maximize, Placed::Close],
        }
    }
}

/// How a window stands on its desktop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Standing {
    /// Whether the desktop can put it away.
    pub can_minimize: bool,
    /// Whether the desktop can enlarge it.
    pub can_maximize: bool,
    /// Whether it fills the screen, its bar in sight.
    pub maximized: bool,
    /// Whether it covers the screen.
    pub full_screen: bool,
    /// Whether its top is held against another window or the screen.
    pub tiled_top: bool,
    /// The same of its right side.
    pub tiled_right: bool,
    /// The same of its bottom.
    pub tiled_bottom: bool,
    /// The same of its left side.
    pub tiled_left: bool,
}

/// The buttons to draw at each end of the bar of a window.
pub fn controls(placement: &Placement, window: Standing) -> (Vec<Control>, Vec<Control>) {
    let drawn = |placed: &[Placed]| {
        placed
            .iter()
            .filter_map(|button| match button {
                Placed::Minimize => window.can_minimize.then_some(Control::Minimize),
                Placed::Maximize if !window.can_maximize => None,
                Placed::Maximize if window.maximized => Some(Control::Restore),
                Placed::Maximize => Some(Control::Maximize),
                Placed::Close => Some(Control::Close),
            })
            .collect()
    };
    if window.full_screen {
        return (Vec::new(), Vec::new());
    }
    (drawn(&placement.left), drawn(&placement.right))
}

/// A place of the frame that resizes the window when dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The top side.
    Top,
    /// The right side.
    Right,
    /// The bottom side.
    Bottom,
    /// The left side.
    Left,
    /// The top left corner.
    TopLeft,
    /// The top right corner.
    TopRight,
    /// The bottom right corner.
    BottomRight,
    /// The bottom left corner.
    BottomLeft,
}

/// The places that resize a window, the sides before the corners, which are
/// drawn over them. A side held against something does not move.
pub fn edges(window: Standing) -> Vec<Edge> {
    if window.maximized || window.full_screen {
        return Vec::new();
    }
    let top = !window.tiled_top;
    let right = !window.tiled_right;
    let bottom = !window.tiled_bottom;
    let left = !window.tiled_left;
    [
        (Edge::Top, top),
        (Edge::Right, right),
        (Edge::Bottom, bottom),
        (Edge::Left, left),
        (Edge::TopLeft, top && left),
        (Edge::TopRight, top && right),
        (Edge::BottomRight, bottom && right),
        (Edge::BottomLeft, bottom && left),
    ]
    .into_iter()
    .filter_map(|(edge, free)| free.then_some(edge))
    .collect()
}
