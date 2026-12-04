// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a tab says of what happened in it while it was not looked at.

use sgkterm_core::unseen::{Sign, Unseen, of_tab, turning};

#[test]
fn new_lines_are_marked_until_looked_at() {
    let mut pane = Unseen::default();
    assert_eq!(pane.sign(), None);
    assert!(pane.output(), "the first lines change the tab");
    assert!(!pane.output(), "the following ones do not");
    assert_eq!(pane.sign(), Some(Sign::News));
    pane.seen();
    assert_eq!(pane.sign(), None);
}

#[test]
fn an_ended_command_says_more_than_new_lines() {
    let mut pane = Unseen::default();
    pane.output();
    assert!(pane.ended(Some(0)));
    pane.output();
    assert_eq!(pane.sign(), Some(Sign::Done));
    pane.ended(Some(2));
    assert_eq!(pane.sign(), Some(Sign::Failed));
    pane.ended(None);
    assert_eq!(pane.sign(), Some(Sign::Done));
    pane.seen();
    assert_eq!(pane.sign(), None);
}

#[test]
fn a_tab_says_the_most_telling_of_its_panes() {
    let signs = [Some(Sign::News), None, Some(Sign::Done)];
    assert_eq!(of_tab(signs), Some(Sign::Done));
    assert_eq!(
        of_tab([Some(Sign::Done), Some(Sign::Failed)]),
        Some(Sign::Failed)
    );
    assert_eq!(of_tab([None, None]), None);
}

#[test]
fn the_sign_of_a_running_command_turns_and_comes_back() {
    assert_ne!(turning(1), turning(0));
    assert_eq!(turning(10), turning(0));
    assert_eq!(turning(usize::MAX), turning(usize::MAX % 10));
}
