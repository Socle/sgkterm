// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a field of one line, or of several, does with the keyboard and the
//! mouse, as the fields of the system do.

use sgkterm_core::{
    dialog::{Dialog, TextField},
    i18n::Language,
    menu::{TextAction, text_menu},
    shortcuts::System,
    text_area::{Movement, TextArea},
    text_edit::{Edit, Held, edit_of},
};

fn typed(text: &str) -> TextField {
    let mut field = TextField::default();
    for character in text.chars() {
        field.insert(&character.to_string());
    }
    field
}

fn secret(text: &str) -> TextField {
    let mut field = TextField::default();
    field.masked = true;
    field.insert(text);
    field
}

fn selected(field: &TextField) -> &str {
    field.selection().map_or("", |range| &field.text()[range])
}

#[test]
fn a_selection_grows_and_shrinks_from_where_it_started() {
    let mut field = typed("alpha beta");
    field.go(Movement::Left, true);
    field.go(Movement::Left, true);
    assert_eq!(selected(&field), "ta");
    field.go(Movement::Right, true);
    assert_eq!(selected(&field), "a");
    field.go(Movement::LineStart, true);
    assert_eq!(selected(&field), "alpha beta");
    assert!(field.all_selected());
    // Letting go goes to the end moved towards.
    field.go(Movement::Left, false);
    assert_eq!((field.cursor(), field.selection()), (0, None));
    field.go(Movement::Right, true);
    field.go(Movement::Right, true);
    field.go(Movement::Right, false);
    assert_eq!(field.cursor(), 2);
}

#[test]
fn typing_and_erasing_take_the_selection() {
    let mut field = typed("alpha beta");
    field.go(Movement::WordLeft, true);
    assert_eq!(selected(&field), "beta");
    field.insert("gamma");
    assert_eq!(field.text(), "alpha gamma");
    field.go(Movement::WordLeft, true);
    field.backspace();
    assert_eq!(field.text(), "alpha ");
    field.home();
    field.go(Movement::WordRight, true);
    field.delete();
    assert_eq!(field.text(), " ");
}

#[test]
fn the_cursor_walks_by_words() {
    let mut field = typed("admin@web-01.example.test  now");
    let mut stops = Vec::new();
    while field.cursor() > 0 {
        field.go(Movement::WordLeft, false);
        stops.push(field.cursor());
    }
    // now, test, example, 01, web, admin
    assert_eq!(stops, [27, 21, 13, 10, 6, 0]);
    field.go(Movement::WordRight, false);
    field.go(Movement::WordRight, false);
    assert_eq!(field.cursor(), 9);
}

#[test]
fn a_word_or_the_rest_of_the_line_is_erased_at_once() {
    let mut field = typed("one two three");
    field.erase(Movement::WordLeft);
    assert_eq!(field.text(), "one two ");
    field.home();
    field.erase(Movement::WordRight);
    assert_eq!(field.text(), " two ");
    field.erase(Movement::LineEnd);
    assert_eq!(field.text(), "");
    field.insert("left right");
    field.go(Movement::WordLeft, false);
    field.erase(Movement::LineStart);
    assert_eq!(field.text(), "right");
}

#[test]
fn a_double_click_takes_a_word_and_a_third_everything() {
    let mut field = typed("ssh admin@web.example  ok");
    // In the middle of "example".
    field.press(16, 2, false);
    assert_eq!(selected(&field), "example");
    // Between two words, the spaces.
    field.press(22, 2, false);
    assert_eq!(selected(&field), "  ");
    // Past the end, the last word.
    field.press(field.text().len(), 2, false);
    assert_eq!(selected(&field), "ok");
    field.press(5, 3, false);
    assert!(field.all_selected());
    field.press(5, 1, false);
    assert_eq!((field.cursor(), field.selection()), (5, None));
}

#[test]
fn the_pointer_drags_a_selection_and_extends_it_with_shift() {
    let mut field = typed("alpha beta gamma");
    field.press(6, 1, false);
    field.drag(10);
    assert_eq!(selected(&field), "beta");
    field.drag(2);
    assert_eq!(selected(&field), "pha ");
    field.press(13, 1, true);
    assert_eq!(selected(&field), "beta ga");
    // From a word, whole words follow the pointer.
    field.press(7, 2, false);
    field.drag(13);
    assert_eq!(selected(&field), "beta gamma");
    field.drag(8);
    assert_eq!(selected(&field), "beta");
    field.drag(1);
    assert_eq!(selected(&field), "alpha beta");
}

#[test]
fn a_secret_is_selected_but_never_given() {
    let mut field = secret("open sesame");
    // Its words do not show: a double click takes it whole.
    field.press(3 * "•".len(), 2, false);
    assert!(field.all_selected());
    assert_eq!(field.selected_text(), None);
    assert_eq!(field.cut(), None);
    assert_eq!(field.text(), "open sesame");
    field.go(Movement::LineEnd, false);
    field.go(Movement::WordLeft, false);
    assert_eq!(field.cursor(), 0);
    // Nothing erased is kept to come back.
    field.select_all();
    field.backspace();
    field.undo();
    assert_eq!(field.text(), "");
}

#[test]
fn what_is_selected_shows_where_it_is_drawn() {
    let mut field = typed("héllo");
    assert_eq!(field.shown_selection(), None);
    field.go(Movement::Left, true);
    field.go(Movement::Left, true);
    assert_eq!(field.shown_selection(), Some(4..6));
    let mut hidden = secret("héllo");
    hidden.go(Movement::Left, true);
    assert_eq!(hidden.shown_selection(), Some(12..15));
}

#[test]
fn an_open_field_gives_what_is_selected() {
    let mut field = typed("copy me");
    assert_eq!(field.selected_text(), None);
    field.go(Movement::WordLeft, true);
    assert_eq!(field.selected_text(), Some("me"));
    assert_eq!(field.cut().as_deref(), Some("me"));
    assert_eq!(field.text(), "copy ");
}

#[test]
fn changes_are_undone_and_done_again() {
    let mut field = typed("alpha");
    field.insert(" beta");
    // Letters typed one after the other come back together.
    field.go(Movement::Left, false);
    field.insert("X");
    field.undo();
    assert_eq!(field.text(), "alpha beta");
    field.undo();
    assert_eq!(field.text(), "");
    field.undo();
    assert_eq!(field.text(), "");
    field.redo();
    assert_eq!(field.text(), "alpha beta");
    field.redo();
    assert_eq!(field.text(), "alpha betXa");
    field.select_all();
    field.backspace();
    field.undo();
    assert_eq!(field.text(), "alpha betXa");
    // A new change forgets what could be done again.
    field.undo();
    field.insert("!");
    field.redo();
    assert_eq!(field.text(), "alpha bet!a");
}

#[test]
fn what_a_form_fills_in_is_not_undone() {
    let mut field = TextField::default();
    field.preset("id_ed25519");
    field.undo();
    assert_eq!(field.text(), "id_ed25519");
    let mut dialog = Dialog::new_key(Language::English);
    let name = dialog.field_mut().unwrap();
    name.undo();
    assert_eq!(name.text(), "id_ed25519");
}

#[test]
fn several_lines_select_words_and_lines_and_undo() {
    let mut area = TextArea::default();
    area.insert("echo one\nsudo systemctl status");
    area.press(1, 8, 2, false);
    assert_eq!(area.selected_text(), Some("systemctl"));
    area.press(1, 3, 3, false);
    assert_eq!(area.selected_text(), Some("sudo systemctl status"));
    area.press(0, 0, 1, false);
    area.go(Movement::WordRight, true);
    assert_eq!(area.selected_text(), Some("echo"));
    area.erase(Movement::WordRight);
    assert_eq!(area.text(), " one\nsudo systemctl status");
    area.undo();
    assert_eq!(area.text(), "echo one\nsudo systemctl status");
    area.redo();
    assert_eq!(area.text(), " one\nsudo systemctl status");
}

fn held(command: bool, control: bool, alt: bool, shift: bool) -> Held {
    Held {
        command,
        control,
        alt,
        shift,
    }
}

#[test]
fn the_keys_of_macos_edit_a_field() {
    let none = held(false, false, false, false);
    let shift = held(false, false, false, true);
    let command = held(true, false, false, false);
    let option = held(false, false, true, false);
    let control = held(false, true, false, false);
    let both = held(true, false, false, true);
    let option_shift = held(false, false, true, true);
    use Edit::{Erase, Move, Redo, SelectAll, Undo};
    use Movement::{Left, LineEnd, LineStart, Right, WordLeft, WordRight};
    for (key, held, expected) in [
        ("left", none, Some(Move(Left, false))),
        ("right", shift, Some(Move(Right, true))),
        ("left", option, Some(Move(WordLeft, false))),
        ("right", option_shift, Some(Move(WordRight, true))),
        ("left", command, Some(Move(LineStart, false))),
        ("right", both, Some(Move(LineEnd, true))),
        ("up", command, Some(Move(LineStart, false))),
        ("down", command, Some(Move(LineEnd, false))),
        ("home", none, Some(Move(LineStart, false))),
        ("end", shift, Some(Move(LineEnd, true))),
        // Alone, the arrows going up and down belong to lists.
        ("up", none, None),
        ("down", none, None),
        ("backspace", none, Some(Erase(Left))),
        ("backspace", option, Some(Erase(WordLeft))),
        ("backspace", command, Some(Erase(LineStart))),
        ("delete", none, Some(Erase(Right))),
        ("delete", option, Some(Erase(WordRight))),
        ("a", command, Some(SelectAll)),
        ("a", control, Some(Move(LineStart, false))),
        ("e", control, Some(Move(LineEnd, false))),
        ("z", command, Some(Undo)),
        ("z", both, Some(Redo)),
        ("a", none, None),
        ("k", command, None),
    ] {
        assert_eq!(edit_of(System::Mac, key, held), expected, "{key} {held:?}");
    }
}

#[test]
fn the_keys_of_linux_edit_a_field() {
    let none = held(false, false, false, false);
    let control = held(false, true, false, false);
    let both = held(false, true, false, true);
    use Edit::{Erase, Move, Redo, SelectAll, Undo};
    use Movement::{Left, LineStart, WordLeft, WordRight};
    for (key, held, expected) in [
        ("left", none, Some(Move(Left, false))),
        ("left", control, Some(Move(WordLeft, false))),
        ("right", both, Some(Move(WordRight, true))),
        ("home", none, Some(Move(LineStart, false))),
        ("backspace", control, Some(Erase(WordLeft))),
        ("delete", control, Some(Erase(WordRight))),
        ("a", control, Some(SelectAll)),
        ("z", control, Some(Undo)),
        ("z", both, Some(Redo)),
        ("y", control, Some(Redo)),
    ] {
        assert_eq!(
            edit_of(System::Linux, key, held),
            expected,
            "{key} {held:?}"
        );
    }
}

#[test]
fn an_edit_says_whether_the_text_changed() {
    let mut field = typed("ab");
    assert!(!field.apply(Edit::Move(Movement::Left, false)));
    assert!(field.apply(Edit::Erase(Movement::Left)));
    assert!(!field.apply(Edit::SelectAll));
    assert!(field.apply(Edit::Undo));
    assert_eq!(field.text(), "ab");
    assert!(field.apply(Edit::Redo));
    // At the end of what there is, nothing changes.
    field.end();
    assert!(!field.apply(Edit::Erase(Movement::Right)));
}

#[test]
fn the_menu_of_a_field_offers_what_can_be_done() {
    for language in Language::ALL {
        let mut field = typed("some text");
        let offered = |field: &TextField| {
            text_menu(language, field.menu_state())
                .into_iter()
                .map(|entry| (entry.action, entry.enabled))
                .collect::<Vec<_>>()
        };
        use TextAction::{Copy, Cut, Paste, SelectAll};
        assert_eq!(
            offered(&field),
            [
                (Cut, false),
                (Copy, false),
                (Paste, true),
                (SelectAll, true)
            ]
        );
        field.select_all();
        assert_eq!(
            offered(&field),
            [(Cut, true), (Copy, true), (Paste, true), (SelectAll, true)]
        );
        let mut hidden = secret("open sesame");
        hidden.select_all();
        assert_eq!(
            offered(&hidden),
            [
                (Cut, false),
                (Copy, false),
                (Paste, true),
                (SelectAll, true)
            ]
        );
        assert!(
            text_menu(language, field.menu_state())
                .iter()
                .all(|entry| !entry.label.is_empty())
        );
    }
}
