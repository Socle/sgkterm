// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When an update may restart the application.
//!
//! An update is never installed over running work: while some goes on, it waits
//! for the user to quit.

/// What a pane holds, as far as a restart is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pane {
    /// Whether a program runs in it, or is about to.
    pub live: bool,
    /// Whether it is that of a server.
    pub remote: bool,
    /// Whether the user typed anything in it.
    pub typed: bool,
}

/// Whether restarting now would cut something short: a session on a server, a
/// terminal of this computer something was typed in, or one of the `tunnels`
/// open.
pub fn holds_the_restart(panes: impl IntoIterator<Item = Pane>, tunnels: usize) -> bool {
    tunnels > 0
        || panes
            .into_iter()
            .any(|pane| pane.live && (pane.remote || pane.typed))
}
