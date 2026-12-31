// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panes where the user said commands of agents run without a click, and
//! for how long. Only the user says so, never an agent.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::{
    check::unattended,
    proposals::{Proposal, State, What},
};

/// How long the user's word holds.
pub const TRUSTED: Duration = Duration::from_secs(30 * 60);

/// The panes trusted, each until a time.
#[derive(Debug, Default)]
pub struct Trust {
    panes: HashMap<u32, Instant>,
}

impl Trust {
    /// Trusts panes from now.
    pub fn give(&mut self, panes: &[u32], now: Instant) {
        for &pane in panes {
            self.panes.insert(pane, now + TRUSTED);
        }
    }

    /// Takes the trust of a pane back.
    pub fn revoke(&mut self, pane: u32) {
        self.panes.remove(&pane);
    }

    /// Takes all trust back.
    pub fn clear(&mut self) {
        self.panes.clear();
    }

    /// Whether a pane is trusted.
    pub fn holds(&self, pane: u32, now: Instant) -> bool {
        self.panes.get(&pane).is_some_and(|&until| now < until)
    }

    /// How many of `panes` are trusted and the time left to the last of them,
    /// none when none is.
    pub fn held(&self, panes: &[u32], now: Instant) -> Option<(usize, Duration)> {
        let left: Vec<Duration> = panes
            .iter()
            .filter_map(|pane| self.panes.get(pane)?.checked_duration_since(now))
            .filter(|left| !left.is_zero())
            .collect();
        Some((left.len(), left.iter().copied().max()?))
    }

    /// The time left to the last trust given, none when nothing is trusted.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        self.panes
            .values()
            .filter_map(|until| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
            .max()
    }

    /// Whether all of `panes` are trusted.
    pub fn covers(&self, panes: &[u32], now: Instant) -> bool {
        panes.iter().all(|&pane| self.holds(pane, now))
    }

    /// Whether a request runs without a click: leaving a shell, on any pane;
    /// on panes all trusted, Ctrl+C or a command that needs no click. Files and
    /// servers always take one.
    pub fn allows(&self, proposal: &Proposal, now: Instant) -> bool {
        if proposal.state != State::Pending {
            return false;
        }
        if proposal.what.leaves() {
            return true;
        }
        let asked = match proposal.what {
            What::Interrupt { .. } => true,
            What::Commands { .. } | What::Group { .. } => {
                proposal.next_command().is_some_and(unattended)
            }
            _ => false,
        };
        asked && self.covers(proposal.what.panes(), now)
    }
}
