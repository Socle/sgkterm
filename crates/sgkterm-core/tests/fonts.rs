// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The choice of the font of the terminals.

use sgkterm_core::fonts::{FontPicker, SHIPPED};

fn installed() -> Vec<String> {
    [
        "Menlo",
        "fira code",
        "Courier New",
        "Menlo",
        SHIPPED,
        "Iosevka",
    ]
    .map(str::to_owned)
    .to_vec()
}

#[test]
fn the_shipped_font_comes_first_then_the_others_without_doubles_in_order() {
    let picker = FontPicker::new(installed(), None);
    assert_eq!(
        picker.names(),
        [SHIPPED, "Courier New", "fira code", "Iosevka", "Menlo"]
    );
}

#[test]
fn the_font_chosen_before_is_the_one_highlighted_and_a_missing_one_is_not_made_up() {
    let picker = FontPicker::new(installed(), Some("Iosevka"));
    assert_eq!(picker.selected_name(), Some("Iosevka"));
    assert_eq!(picker.choice().as_deref(), Some("Iosevka"));
    // A font that is gone leaves the shipped one.
    let picker = FontPicker::new(installed(), Some("Gone Sans"));
    assert_eq!(picker.selected_name(), Some(SHIPPED));
    // The shipped font is the usual one: nothing is kept for it.
    assert_eq!(picker.choice(), None);
    let picker = FontPicker::new(installed(), None);
    assert_eq!(picker.selected_name(), Some(SHIPPED));
}

#[test]
fn the_arrows_stop_at_the_ends() {
    let mut picker = FontPicker::new(installed(), None);
    picker.previous();
    assert_eq!(picker.selected(), 0);
    for _ in 0..20 {
        picker.next();
    }
    assert_eq!(picker.selected_name(), Some("Menlo"));
    picker.select(2);
    assert_eq!(picker.selected_name(), Some("fira code"));
    picker.select(99);
    assert_eq!(picker.selected_name(), Some("fira code"));
}

#[test]
fn what_is_typed_keeps_the_names_that_hold_it_and_the_font_stays_if_it_does() {
    let mut picker = FontPicker::new(installed(), Some("Menlo"));
    picker.set_filter("RI");
    assert_eq!(picker.filter(), "RI");
    assert_eq!(picker.names(), ["Courier New"]);
    assert_eq!(picker.selected_name(), Some("Courier New"));
    // Everything again, and the font highlighted stays where it was.
    picker.set_filter("");
    assert_eq!(picker.names().len(), 5);
    assert_eq!(picker.selected_name(), Some("Courier New"));
    picker.set_filter(" en ");
    assert_eq!(picker.names(), ["Menlo"]);
    picker.set_filter("enzzz");
    assert!(picker.names().is_empty());
    assert_eq!(picker.selected_name(), None);
    assert_eq!(picker.choice(), None);
    picker.set_filter("en");
    assert_eq!(picker.selected_name(), Some("Menlo"));
}

#[test]
fn the_other_fonts_are_listed_only_when_asked_and_a_chosen_one_asks_for_itself() {
    let others = ["Arial", "Zapfino", "Menlo"].map(str::to_owned).to_vec();
    let mut picker = FontPicker::with_others(installed(), others.clone(), None);
    // Only the fixed-width ones, by default.
    assert!(!picker.shows_all());
    assert_eq!(picker.names().len(), 5);
    assert!(picker.is_fixed_width("Menlo"));
    assert!(!picker.is_fixed_width("Arial"));
    picker.set_show_all(true);
    // All of them, in one order, a name that was in both being there once.
    assert_eq!(
        picker.names(),
        [
            SHIPPED,
            "Arial",
            "Courier New",
            "fira code",
            "Iosevka",
            "Menlo",
            "Zapfino"
        ]
    );
    // The font highlighted stays while it is listed, and leaves with the others.
    picker.set_filter("zap");
    assert_eq!(picker.selected_name(), Some("Zapfino"));
    assert_eq!(picker.choice().as_deref(), Some("Zapfino"));
    picker.set_show_all(false);
    assert_eq!(picker.names(), Vec::<&str>::new());
    assert_eq!(picker.selected_name(), None);
    picker.set_filter("");
    assert_eq!(picker.selected_name(), Some(SHIPPED));

    // A font of the others that was chosen opens the list of all.
    let picker = FontPicker::with_others(installed(), others, Some("Arial"));
    assert!(picker.shows_all());
    assert_eq!(picker.selected_name(), Some("Arial"));
}
