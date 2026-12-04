// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A click places the cursor of a text field.

use sgkterm_core::dialog::TextField;

fn field(text: &str) -> TextField {
    let mut field = TextField::default();
    field.insert(text);
    field
}

/// What is typed after a click at a byte of the text shown.
fn after_click(mut field: TextField, shown: usize) -> String {
    field.click(shown);
    field.insert("|");
    field.text().to_owned()
}

#[test]
fn a_click_places_the_cursor_where_it_lands() {
    assert_eq!(after_click(field("api-back*"), 5), "api-b|ack*");
    assert_eq!(after_click(field("api-back*"), 0), "|api-back*");
    // Past the end, the cursor is at the end.
    assert_eq!(after_click(field("abc"), 99), "abc|");
    assert_eq!(after_click(field(""), 3), "|");
}

#[test]
fn the_cursor_never_cuts_a_character() {
    // "é" takes two bytes.
    assert_eq!(after_click(field("été"), 2), "é|té");
    assert_eq!(after_click(field("été"), 1), "|été");
}

#[test]
fn a_hidden_text_is_clicked_by_its_dots() {
    let mut secret = field("héllo");
    secret.masked = true;
    // Each character shows as one dot of three bytes.
    let (shown, _) = secret.shown("");
    assert_eq!(shown.len(), 15);
    assert_eq!(after_click(secret.clone(), 0), "|héllo");
    assert_eq!(after_click(secret.clone(), 6), "hé|llo");
    assert_eq!(after_click(secret, 99), "héllo|");
}

#[test]
fn a_click_lets_go_of_the_selection() {
    let mut chosen = field("abc");
    chosen.select_all();
    assert_eq!(after_click(chosen, 1), "a|bc");
}
