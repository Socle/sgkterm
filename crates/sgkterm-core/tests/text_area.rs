// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The field of several lines, without its drawing.

use sgkterm_core::text_area::{Movement, TextArea};

fn area(text: &str) -> TextArea {
    let mut area = TextArea::default();
    area.insert(text);
    area
}

/// The text with `|` at the cursor and the selection between brackets.
fn shown(area: &TextArea) -> String {
    let mut text = area.text().to_owned();
    match area.selection() {
        Some(range) => {
            text.insert(range.end, ']');
            text.insert(range.start, '[');
        }
        None => text.insert(area.cursor(), '|'),
    }
    text
}

#[test]
fn lines_are_kept_and_other_control_characters_left_out() {
    let area = area("a\r\nb\rc\t\u{1b}[2J\u{202e}d");
    assert_eq!(area.text(), "a\nb\nc\t[2Jd");
}

#[test]
fn the_cursor_walks_characters_and_lines() {
    let mut field = area("héllo\nab\nworld");
    assert_eq!(shown(&field), "héllo\nab\nworld|");
    // Up keeps the column asked for through a shorter line.
    field.go(Movement::Up, false);
    assert_eq!(shown(&field), "héllo\nab|\nworld");
    field.go(Movement::Up, false);
    assert_eq!(shown(&field), "héllo|\nab\nworld");
    field.go(Movement::Left, false);
    field.go(Movement::Left, false);
    assert_eq!(shown(&field), "hél|lo\nab\nworld");
    field.go(Movement::Down, false);
    assert_eq!(shown(&field), "héllo\nab|\nworld");
    field.go(Movement::Down, false);
    assert_eq!(shown(&field), "héllo\nab\nwor|ld");
    field.go(Movement::LineStart, false);
    assert_eq!(shown(&field), "héllo\nab\n|world");
    field.go(Movement::Left, false);
    assert_eq!(shown(&field), "héllo\nab|\nworld");
    field.go(Movement::LineEnd, false);
    field.go(Movement::Right, false);
    assert_eq!(shown(&field), "héllo\nab\n|world");
    // Beyond the first and last lines, to the very ends.
    field.go(Movement::Down, false);
    assert_eq!(shown(&field), "héllo\nab\nworld|");
    field.go(Movement::Up, false);
    field.go(Movement::Up, false);
    field.go(Movement::Up, false);
    assert_eq!(shown(&field), "|héllo\nab\nworld");
}

#[test]
fn shift_selects_and_what_is_typed_replaces() {
    let mut field = area("one\ntwo");
    field.go(Movement::Left, true);
    field.go(Movement::Up, true);
    assert_eq!(shown(&field), "on[e\ntwo]");
    assert_eq!(field.selected_text(), Some("e\ntwo"));
    field.insert("x");
    assert_eq!(shown(&field), "onx|");

    let mut field = area("abc");
    field.select_all();
    assert_eq!(shown(&field), "[abc]");
    // Moving without Shift lets go, at the end moved towards.
    field.go(Movement::Left, false);
    assert_eq!(shown(&field), "|abc");
    field.select_all();
    field.go(Movement::Right, false);
    assert_eq!(shown(&field), "abc|");
    // A selection emptied is none.
    field.go(Movement::Left, true);
    field.go(Movement::Right, true);
    assert_eq!(field.selection(), None);
}

#[test]
fn erasing_takes_the_selection_or_a_character() {
    let mut field = area("ab\ncd");
    field.go(Movement::LineStart, false);
    field.backspace();
    assert_eq!(shown(&field), "ab|cd");
    field.delete();
    assert_eq!(shown(&field), "ab|d");
    field.select_all();
    assert_eq!(field.cut(), Some("abd".to_owned()));
    assert_eq!(shown(&field), "|");
    assert_eq!(field.cut(), None);
    field.backspace();
    field.delete();
    assert_eq!(field.text(), "");
}

#[test]
fn a_click_places_the_cursor_and_a_drag_selects() {
    let mut field = area("héllo\nab\n");
    let lines: Vec<&str> = field.lines().collect();
    assert_eq!(lines, ["héllo", "ab", ""]);
    // A line and a byte in it; between two bytes of a character, before it.
    field.click(0, 2, false);
    assert_eq!(shown(&field), "h|éllo\nab\n");
    field.click(1, 99, true);
    assert_eq!(shown(&field), "h[éllo\nab]\n");
    field.click(9, 0, false);
    assert_eq!(shown(&field), "héllo\nab\n|");
    assert_eq!(field.position(), (2, 0));
}
