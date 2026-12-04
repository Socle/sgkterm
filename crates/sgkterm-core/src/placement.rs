// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the window was, to open it there again, made to fit the screens there
//! are by then.

use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::files;

/// The file is a few lines: a larger one is something else.
const LARGEST: u64 = 64 * 1024;

/// A rectangle, in points, from the top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// Distance from the left.
    pub x: f32,
    /// Distance from the top.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Frame {
    fn makes_sense(&self) -> bool {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite());
        finite && self.width > 0.0 && self.height > 0.0
    }
}

/// A screen a window can be on.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// What tells it from the others from one start to the next.
    pub name: String,
    /// The part windows can occupy, in the coordinates a window on this screen
    /// is placed with.
    pub usable: Frame,
}

/// Where a window is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// The name of its screen.
    pub screen: String,
    /// Whether it covers the screen.
    pub fullscreen: bool,
    /// Its place when it does not.
    pub frame: Frame,
}

impl Placement {
    /// What the file keeps; nothing when it is absent or makes no sense, since
    /// only a habit is lost.
    pub fn load(file: &Path) -> Option<Self> {
        let mut content = String::new();
        let read = fs::File::open(file)
            .and_then(|file| file.take(LARGEST + 1).read_to_string(&mut content));
        if read.ok()? as u64 > LARGEST {
            return None;
        }
        let kept: Self = toml::from_str(&content).ok()?;
        kept.frame.makes_sense().then_some(kept)
    }

    /// Writes the file.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let content = toml::to_string(self).map_err(io::Error::other)?;
        files::replace(file, content.as_bytes())
    }

    /// The rank of the screen to open on, the first being the main one, and the
    /// frame to open with: whole on that screen, and no smaller than
    /// `smallest`. `None` without a screen.
    pub fn fitted(&self, screens: &[Screen], smallest: (f32, f32)) -> Option<(usize, Frame)> {
        let held = screens.iter().position(|screen| screen.name == self.screen);
        let rank = held.unwrap_or(0);
        let usable = screens.get(rank)?.usable;
        let width = self.frame.width.min(usable.width).max(smallest.0);
        let height = self.frame.height.min(usable.height).max(smallest.1);
        // A window larger than its screen starts at its corner.
        let within = |at: f32, from: f32, room: f32| at.min(from + room).max(from);
        let (x, y) = if held.is_some() {
            (self.frame.x, self.frame.y)
        } else {
            // A position on a screen that is gone means nothing. The middle is
            // a whole number of points, or the window would grow to reach one.
            let middle = |from: f32, room: f32| (from + room / 2.0).floor();
            (
                middle(usable.x, usable.width - width),
                middle(usable.y, usable.height - height),
            )
        };
        let frame = Frame {
            x: within(x, usable.x, usable.width - width),
            y: within(y, usable.y, usable.height - height),
            width,
            height,
        };
        Some((rank, frame))
    }

    /// Takes over where the window is now seen. Covering its screen, it keeps
    /// the place to come back to.
    pub fn seen(&mut self, now: Self) {
        if now.fullscreen {
            self.screen = now.screen;
            self.fullscreen = true;
        } else {
            *self = now;
        }
    }
}
