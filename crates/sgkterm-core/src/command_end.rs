// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Telling the user that a long command ended. Only what the shell signals is
//! used (see [`crate::terminal::Mark`]); one that signals nothing never tells.

use std::time::{Duration, Instant};

use crate::terminal::Mark;

/// A command that took long enough to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    /// How long it ran.
    pub took: Duration,
    /// Its status, when the shell gave one.
    pub status: Option<i32>,
}

/// Follows the commands of one terminal.
#[derive(Debug, Default)]
pub struct Watch {
    started: Option<Instant>,
}

impl Watch {
    /// Whether a command started and has not ended.
    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// Takes the marks that came at `now`. Gives what ended after at least
    /// `after`, once.
    pub fn feed(&mut self, marks: &[Mark], now: Instant, after: Duration) -> Option<Finished> {
        let mut told = None;
        for mark in marks {
            match mark {
                Mark::Started => self.started = Some(now),
                Mark::Ended(status) => {
                    let took = self
                        .started
                        .take()
                        .map(|started| now.saturating_duration_since(started));
                    if let Some(took) = took.filter(|took| *took >= after) {
                        told = Some(Finished {
                            took,
                            status: *status,
                        });
                    }
                }
            }
        }
        told
    }
}
