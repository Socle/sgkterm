// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel at the side of the terminals: when it opens, takes the keyboard and
//! closes, and where it stands.

use sgkterm_core::side::{Asked, Side, WIDTH, asked, beside, toggled};

#[test]
fn its_shortcut_opens_it_then_takes_the_keyboard_then_closes_it() {
    assert_eq!(asked(None, Side::Snippets, false), Asked::Open);
    let open = Some(Side::Snippets);
    assert_eq!(asked(open, Side::Snippets, false), Asked::Focus);
    assert_eq!(asked(open, Side::Snippets, true), Asked::Close);
    // The other one takes its place.
    assert_eq!(asked(open, Side::Tunnels, true), Asked::Open);
}

#[test]
fn its_button_opens_and_closes_it() {
    assert_eq!(toggled(None, Side::Tunnels), Asked::Open);
    assert_eq!(toggled(Some(Side::Tunnels), Side::Tunnels), Asked::Close);
    assert_eq!(toggled(Some(Side::Snippets), Side::Tunnels), Asked::Open);
}

#[test]
fn the_files_are_one_of_its_panels() {
    assert_eq!(asked(Some(Side::Tunnels), Side::Files, false), Asked::Open);
    assert_eq!(toggled(Some(Side::Files), Side::Files), Asked::Close);
}

#[test]
fn it_stands_beside_the_terminals_while_they_keep_twenty_columns() {
    let cell = 8.5;
    assert!(beside(WIDTH + 21.0 * cell + 12.0, cell));
    assert!(!beside(WIDTH + 19.0 * cell, cell));
    assert!(!beside(0.0, cell));
}
