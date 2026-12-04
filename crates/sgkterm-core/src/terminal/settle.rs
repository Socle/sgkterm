// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When a terminal being resized takes its new size.

use std::time::{Duration, Instant};

use super::TerminalSize;

/// The fewest columns a terminal takes, however narrow what shows it: line
/// editors lose their place when a prompt takes a dozen rows. What does not fit
/// is hidden.
pub const LEAST_COLUMNS: u16 = 20;

/// How long a size must hold before a terminal takes it.
pub const SETTLED: Duration = Duration::from_millis(150);

/// The sizes a terminal is drawn at while its window is resized. It takes the
/// first at once, and the later ones once they stop changing, its screen and its
/// program together: a shell told of every size a window passes through writes
/// its line again each time, for a screen that has changed since.
#[derive(Debug, Default)]
pub struct Resizing {
    taken: Option<TerminalSize>,
    /// The size drawn at since then, and since when.
    asked: Option<(TerminalSize, Instant)>,
}

impl Resizing {
    /// Says the size the terminal is drawn at, and gets it back when it is to
    /// be taken now.
    pub fn ask(&mut self, size: TerminalSize, now: Instant) -> Option<TerminalSize> {
        let size = TerminalSize::new(size.columns.max(LEAST_COLUMNS), size.rows);
        match self.taken {
            None => {
                self.taken = Some(size);
                return Some(size);
            }
            Some(taken) if taken == size => self.asked = None,
            Some(_) => {
                if self.asked.is_none_or(|(asked, _)| asked != size) {
                    self.asked = Some((size, now));
                }
            }
        }
        None
    }

    /// How long before the size waiting is to be taken, when one is.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let (_, since) = self.asked?;
        Some(SETTLED.saturating_sub(now.saturating_duration_since(since)))
    }

    /// The size to take now, when one has held long enough.
    pub fn due(&mut self, now: Instant) -> Option<TerminalSize> {
        let waited = self.wait(now)?.is_zero();
        let (size, _) = self.asked.take_if(|_| waited)?;
        self.taken = Some(size);
        Some(size)
    }
}
