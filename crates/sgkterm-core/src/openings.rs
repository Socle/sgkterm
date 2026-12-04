// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sessions waiting for their turn to open: opening many at once would exceed
//! what a server shared on the way accepts, and try a wrong password many times.

use std::collections::VecDeque;

/// Sessions opening at a time, below the ten a server refuses connections
/// beyond by default.
const AT_ONCE: usize = 4;

/// The sessions opening, and those waiting, in the order they were asked.
#[derive(Debug, Clone)]
pub struct Openings<K> {
    waiting: VecDeque<K>,
    running: Vec<K>,
}

impl<K> Default for Openings<K> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            running: Vec::new(),
        }
    }
}

impl<K: Clone + PartialEq> Openings<K> {
    /// Has a session wait for its turn.
    pub fn queue(&mut self, key: K) {
        self.waiting.push_back(key);
    }

    /// The sessions whose turn has come, to be started now.
    pub fn start(&mut self) -> Vec<K> {
        let free = AT_ONCE.saturating_sub(self.running.len());
        let started: Vec<K> = self.waiting.drain(..free.min(self.waiting.len())).collect();
        self.running.extend(started.iter().cloned());
        started
    }

    /// Whether a session has not started yet.
    pub fn is_waiting(&self, key: &K) -> bool {
        self.waiting.contains(key)
    }

    /// A session opened, failed or was given up.
    pub fn settled(&mut self, key: &K) {
        self.running.retain(|running| running != key);
        self.waiting.retain(|waiting| waiting != key);
    }
}

/// Above so many servers, a stray Return must not open them.
pub(crate) const MANY: usize = 8;
/// The most servers opened at once: each holds a terminal and its history.
pub const MOST_AT_ONCE: usize = 64;

/// What opening every server of a group takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupOpening {
    /// It holds none.
    Nothing,
    /// They open at once.
    AtOnce,
    /// The user is asked first.
    Asked,
    /// More than may be opened at once.
    TooMany,
}

/// What opening a group of `count` servers takes.
pub fn group_opening(count: usize) -> GroupOpening {
    match count {
        0 => GroupOpening::Nothing,
        1 => GroupOpening::AtOnce,
        _ if count <= MOST_AT_ONCE => GroupOpening::Asked,
        _ => GroupOpening::TooMany,
    }
}
