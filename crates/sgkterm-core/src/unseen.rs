// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a tab says of its panes: a command running, and what happened while they
//! were not looked at, until they are.

/// What a tab says, the most telling last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    /// New lines were written.
    News,
    /// A long command ended.
    Done,
    /// A long command ended on a failure.
    Failed,
}

impl Sign {
    /// The character that shows it: its shape says it as much as its colour.
    pub const fn mark(self) -> &'static str {
        match self {
            Self::News => "●",
            Self::Done => "✓",
            Self::Failed => "✗",
        }
    }
}

/// The shape, at that step of its turn, of the sign of a running command. It is
/// shown beside the others, which it does not replace.
pub const fn turning(step: usize) -> &'static str {
    const SHAPES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    SHAPES[step % SHAPES.len()]
}

/// What one pane holds unseen.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Unseen {
    sign: Option<Sign>,
}

impl Unseen {
    /// Lines were written. Says whether the tab has something new to show.
    pub fn output(&mut self) -> bool {
        let new = self.sign.is_none();
        self.sign.get_or_insert(Sign::News);
        new
    }

    /// A long command ended with that status. Says whether the sign changed.
    pub fn ended(&mut self, status: Option<i32>) -> bool {
        let sign = if status.is_some_and(|status| status != 0) {
            Sign::Failed
        } else {
            Sign::Done
        };
        // The last command to end is the one told.
        self.sign.replace(sign) != Some(sign)
    }

    /// The pane was looked at.
    pub fn seen(&mut self) {
        self.sign = None;
    }

    /// What is to be said.
    pub fn sign(self) -> Option<Sign> {
        self.sign
    }
}

/// What a tab says of the signs of its panes.
pub fn of_tab(panes: impl IntoIterator<Item = Option<Sign>>) -> Option<Sign> {
    panes.into_iter().flatten().max()
}
