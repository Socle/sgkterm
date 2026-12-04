// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When an update may restart the application.

use sgkterm_core::updates::{Pane, holds_the_restart};

fn pane(live: bool, remote: bool, typed: bool) -> Pane {
    Pane {
        live,
        remote,
        typed,
    }
}

#[test]
fn a_session_on_a_server_holds_the_restart() {
    assert!(holds_the_restart([pane(true, true, false)], 0));
}

#[test]
fn a_tunnel_holds_the_restart() {
    assert!(holds_the_restart([], 1));
}

#[test]
fn a_terminal_of_this_computer_holds_it_once_something_was_typed() {
    assert!(!holds_the_restart([pane(true, false, false)], 0));
    assert!(holds_the_restart([pane(true, false, true)], 0));
}

#[test]
fn nothing_running_lets_it_restart() {
    assert!(!holds_the_restart([], 0));
    // Sessions that ended, and panes still empty.
    let over = [pane(false, true, true), pane(false, false, false)];
    assert!(!holds_the_restart(over, 0));
}
