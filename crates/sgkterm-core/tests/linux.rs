// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What differs on a Linux desktop, wherever the tests run.

use sgkterm_core::{
    edition::Edition,
    i18n::{Language, Text},
    menu::TextAction,
    shortcuts::System,
    text_edit::clipboard_keys,
};

#[test]
fn fields_have_the_clipboard_keys_of_their_desktop() {
    use TextAction::{Copy, Cut, Paste};
    assert_eq!(
        clipboard_keys(System::Linux),
        [
            ("ctrl-c", Copy),
            ("ctrl-x", Cut),
            ("ctrl-v", Paste),
            ("ctrl-insert", Copy),
            ("shift-insert", Paste),
        ]
    );
    // The menus of macOS bind theirs already.
    assert!(clipboard_keys(System::Mac).is_empty());
}

#[test]
fn hints_name_the_keys_of_the_system() {
    for language in Language::ALL {
        for text in [Text::SnippetKeys, Text::SnippetVariablesHint] {
            let mac = language.keyed(text, System::Mac);
            let linux = language.keyed(text, System::Linux);
            assert_eq!(mac, language.text(text));
            assert!(mac.contains('⌘'), "{mac}");
            assert!(!linux.contains('⌘'), "{linux}");
            assert!(linux.contains("Ctrl+"), "{linux}");
            assert!(!linux.contains("Ctrl+ "), "{linux}");
        }
    }
}

#[test]
fn a_desktop_knows_each_edition_by_its_identifier() {
    assert_eq!(Edition::Published.identifier(), "com.sgkterm.desktop");
    assert_eq!(Edition::Trial.identifier(), "com.sgkterm.desktop.dev");
}
