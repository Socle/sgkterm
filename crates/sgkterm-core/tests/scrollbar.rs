// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar showing where the view is in the history.

use sgkterm_core::{
    scrollbar::{SHORTEST_THUMB, Scrollbar},
    terminal::{Terminal, TerminalSize},
    theme::Theme,
};

fn bar(history: usize, back: usize) -> Option<Scrollbar> {
    Scrollbar::new(history, 25, back, 400.0)
}

#[test]
fn there_is_none_without_a_history() {
    assert_eq!(bar(0, 0), None);
}

#[test]
fn the_thumb_shows_the_part_in_view() {
    let live = bar(75, 0).unwrap();
    assert_eq!((live.top, live.height), (300.0, 100.0));
    let oldest = bar(75, 75).unwrap();
    assert_eq!(oldest.top, 0.0);
    assert_eq!(bar(75, 30).unwrap().top, 180.0);
}

#[test]
fn a_long_history_keeps_a_thumb_that_can_be_seized() {
    let thumb = bar(100_000, 0).unwrap();
    assert_eq!(thumb.height, SHORTEST_THUMB);
    assert_eq!(thumb.top + thumb.height, 400.0);
    // A track shorter than that is filled, not overrun.
    let tiny = Scrollbar::new(100, 1, 0, 10.0).unwrap();
    assert_eq!((tiny.top, tiny.height), (0.0, 10.0));
    assert_eq!(tiny.back_at(5.0), 0);
}

#[test]
fn where_the_thumb_is_put_says_how_far_back_to_look() {
    let bar = bar(75, 0).unwrap();
    assert_eq!(bar.back_at(0.0), 75);
    assert_eq!(bar.back_at(180.0), 30);
    assert_eq!(bar.back_at(300.0), 0);
    // Beyond the track, its ends.
    assert_eq!(bar.back_at(-50.0), 75);
    assert_eq!(bar.back_at(900.0), 0);
}

#[test]
fn a_terminal_goes_as_far_back_as_asked_and_no_further() {
    let mut terminal = Terminal::new(TerminalSize::new(20, 4), 100, Theme::dark());
    terminal.advance("x\r\n".repeat(10).as_bytes());
    let history = terminal.history();
    assert_eq!(history, 7);
    terminal.scroll_back_to(5);
    assert_eq!(terminal.scrolled_back(), 5);
    terminal.scroll_back_to(999);
    assert_eq!(terminal.scrolled_back(), history);
    terminal.scroll_back_to(0);
    assert_eq!(terminal.scrolled_back(), 0);
    // A full-screen program has no history.
    terminal.advance(b"\x1b[?1049h");
    assert_eq!(terminal.history(), 0);
}
