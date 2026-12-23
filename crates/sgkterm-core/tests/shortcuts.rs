// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcuts: their defaults on each system and keyboard, the changes the
//! user makes, and their file.

use std::{collections::BTreeMap, fs};

use sgkterm_core::{
    i18n::{Language, Text},
    inventory::LoadError,
    menu::{Command, SECTIONS},
    shortcut_list::ShortcutList,
    shortcuts::{Chord, Refusal, Shortcuts, System},
};

fn chord(text: &str) -> Chord {
    Chord::parse(text).unwrap_or_else(|| panic!("{text} is a shortcut"))
}

fn of(shortcuts: &Shortcuts, command: Command) -> Vec<String> {
    shortcuts.of(command).iter().map(Chord::to_string).collect()
}

fn mac() -> Shortcuts {
    Shortcuts::new(System::Mac)
}

/// What a French keyboard types where a United States one types some signs.
fn french() -> BTreeMap<char, char> {
    [('{', '¨'), ('}', '*'), ('1', '&'), ('2', 'é'), ('9', 'ç')].into()
}

#[test]
fn a_chord_is_written_one_way() {
    for (typed, written) in [
        ("cmd-d", "cmd-d"),
        ("shift-cmd-d", "shift-cmd-d"),
        ("cmd-ctrl-left", "ctrl-cmd-left"),
        ("cmd-shift-alt-ctrl-f5", "ctrl-alt-shift-cmd-f5"),
        ("cmd--", "cmd--"),
        ("cmd-é", "cmd-é"),
        ("ctrl-tab", "ctrl-tab"),
    ] {
        assert_eq!(chord(typed).to_string(), written);
    }
    // No key, a key unknown, or two of them.
    for wrong in ["", "cmd-", "cmd", "cmd-foo", "cmd-d e", "hyper-d", "cmd- "] {
        assert_eq!(Chord::parse(wrong), None, "{wrong:?}");
    }
}

#[test]
fn a_chord_is_shown_as_each_system_writes_it() {
    for (written, on_mac, on_linux) in [
        ("shift-cmd-d", "⇧⌘D", "Shift+Super+D"),
        ("ctrl-alt-cmd-left", "⌃⌥⌘←", "Ctrl+Alt+Super+←"),
        ("ctrl-shift-pagedown", "⌃⇧⇟", "Ctrl+Shift+PageDown"),
        ("ctrl-tab", "⌃⇥", "Ctrl+Tab"),
        ("cmd-enter", "⌘↩", "Super+Enter"),
        ("cmd-backspace", "⌘⌫", "Super+Backspace"),
        ("cmd-é", "⌘é", "Super+é"),
        ("cmd-f12", "⌘F12", "Super+F12"),
        ("cmd-,", "⌘,", "Super+,"),
    ] {
        assert_eq!(chord(written).shown(System::Mac, Language::French), on_mac);
        assert_eq!(
            chord(written).shown(System::Linux, Language::English),
            on_linux
        );
    }
}

#[test]
fn each_command_has_a_name_of_its_own() {
    let mut names: Vec<&str> = Command::ALL.iter().map(|command| command.id()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), Command::ALL.len());
}

#[test]
fn the_defaults_share_no_chord_and_are_all_allowed() {
    for system in [System::Mac, System::Linux] {
        for layout in [BTreeMap::new(), french()] {
            let mut shortcuts = Shortcuts::new(system);
            shortcuts.follow_layout(layout);
            let mut seen = Vec::new();
            for command in Command::ALL {
                for chord in shortcuts.of(command) {
                    assert_eq!(shortcuts.refusal(&chord), None, "{system:?} {chord}");
                    assert!(!seen.contains(&chord), "{system:?} {chord} twice");
                    seen.push(chord);
                }
            }
        }
    }
}

#[test]
fn the_defaults_of_a_mac() {
    let shortcuts = mac();
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    assert_eq!(of(&shortcuts, Command::PaneLeft), ["ctrl-cmd-left"]);
    assert_eq!(of(&shortcuts, Command::PaneToTab), ["alt-cmd-t"]);
    assert_eq!(
        of(&Shortcuts::new(System::Linux), Command::PaneToTab),
        ["ctrl-alt-shift-d"]
    );
    assert_eq!(of(&shortcuts, Command::Settings), ["cmd-,"]);
    assert_eq!(of(&shortcuts, Command::Shortcuts), ["alt-cmd-,"]);
    assert_eq!(of(&shortcuts, Command::Hide), ["cmd-h"]);
    assert_eq!(of(&shortcuts, Command::HideOthers), ["alt-cmd-h"]);
    assert_eq!(of(&shortcuts, Command::Minimize), ["cmd-m"]);
    assert_eq!(of(&shortcuts, Command::About), [""; 0]);
    // Linux desktops hide and shrink windows with their own shortcuts.
    let linux = Shortcuts::new(System::Linux);
    assert_eq!(of(&linux, Command::Hide), [""; 0]);
    assert_eq!(of(&linux, Command::Minimize), [""; 0]);
    // The first one is the one menus show.
    assert_eq!(
        of(&shortcuts, Command::NextTab),
        ["alt-cmd-right", "ctrl-tab", "cmd-}"]
    );
    assert_eq!(of(&shortcuts, Command::LockVault), [""; 0]);
    // Changing the vault is rare: no shortcut leads there by default.
    for command in [Command::ChangeMasterPassword, Command::ReplaceVault] {
        assert_eq!(of(&shortcuts, command), [""; 0]);
        assert_eq!(Command::ALL.iter().filter(|&&c| c == command).count(), 1);
        for language in sgkterm_core::i18n::Language::ALL {
            assert!(language.text(command.label()).ends_with('…'));
        }
    }
}

#[test]
fn the_defaults_follow_the_keyboard() {
    let mut shortcuts = mac();
    shortcuts.follow_layout(french());
    assert_eq!(
        of(&shortcuts, Command::NextTab),
        ["alt-cmd-right", "ctrl-tab", "cmd-*"]
    );
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    // Another keyboard, other defaults.
    shortcuts.follow_layout(BTreeMap::new());
    assert_eq!(of(&shortcuts, Command::NextTab)[2], "cmd-}");
    // What the user chose is what they typed: it stays.
    shortcuts
        .assign(Command::LockVault, chord("cmd-}"))
        .unwrap();
    shortcuts.follow_layout(french());
    assert_eq!(of(&shortcuts, Command::LockVault), ["cmd-}"]);
}

#[test]
fn a_shortcut_never_takes_what_a_terminal_needs() {
    let shortcuts = mac();
    for wrong in ["d", "shift-d", "alt-d", "ctrl-c", "ctrl-shift-c", "left"] {
        assert_eq!(
            shortcuts.refusal(&chord(wrong)),
            Some(Refusal::Modifier),
            "{wrong}"
        );
    }
    for right in ["cmd-m", "ctrl-cmd-m", "ctrl-tab", "f5", "shift-f5"] {
        assert_eq!(shortcuts.refusal(&chord(right)), None, "{right}");
    }
    let linux = Shortcuts::new(System::Linux);
    for wrong in ["ctrl-c", "shift-d", "alt-f", "ctrl-left"] {
        assert_eq!(
            linux.refusal(&chord(wrong)),
            Some(Refusal::Modifier),
            "{wrong}"
        );
    }
    for right in ["ctrl-shift-m", "ctrl-alt-m", "ctrl-pageup", "cmd-m", "f9"] {
        assert_eq!(linux.refusal(&chord(right)), None, "{right}");
    }
}

#[test]
fn what_tabs_and_lists_use_is_kept_for_them() {
    let mut shortcuts = mac();
    for kept in [
        "cmd-1",
        "shift-cmd-9",
        "cmd-enter",
        "cmd-e",
        "cmd-backspace",
        "cmd-a",
        "cmd-escape",
    ] {
        assert_eq!(
            shortcuts.refusal(&chord(kept)),
            Some(Refusal::Reserved),
            "{kept}"
        );
    }
    assert_eq!(shortcuts.refusal(&chord("alt-cmd-1")), None);
    assert_eq!(shortcuts.refusal(&chord("cmd-&")), None);
    // On a French keyboard, this key picks the first tab.
    shortcuts.follow_layout(french());
    assert_eq!(shortcuts.refusal(&chord("cmd-&")), Some(Refusal::Reserved));
    assert_eq!(
        shortcuts.assign(Command::LockVault, chord("cmd-&")),
        Err(Refusal::Reserved)
    );
}

#[test]
fn a_shortcut_assigned_replaces_those_of_the_command() {
    let mut shortcuts = mac();
    assert!(!shortcuts.changed(Command::NextTab));
    shortcuts.assign(Command::NextTab, chord("cmd-j")).unwrap();
    assert_eq!(of(&shortcuts, Command::NextTab), ["cmd-j"]);
    assert!(shortcuts.changed(Command::NextTab));
    // Given back its own, it is as before.
    shortcuts
        .assign(Command::SplitRows, chord("shift-cmd-d"))
        .unwrap();
    assert!(!shortcuts.changed(Command::SplitRows));
}

#[test]
fn a_shortcut_of_another_command_is_taken_from_it() {
    let mut shortcuts = mac();
    assert_eq!(
        shortcuts.holder(&chord("cmd-d"), Command::LockVault),
        Some(Command::SplitColumns)
    );
    assert_eq!(
        shortcuts.holder(&chord("cmd-d"), Command::SplitColumns),
        None
    );
    shortcuts
        .assign(Command::LockVault, chord("cmd-d"))
        .unwrap();
    assert_eq!(of(&shortcuts, Command::LockVault), ["cmd-d"]);
    assert_eq!(of(&shortcuts, Command::SplitColumns), [""; 0]);
    // Only the chord taken: the others stay.
    shortcuts
        .assign(Command::SaveWorkspace, chord("ctrl-tab"))
        .unwrap();
    assert_eq!(of(&shortcuts, Command::NextTab), ["alt-cmd-right", "cmd-}"]);
    // A default taken back leaves whoever had taken it.
    shortcuts.reset(Command::SplitColumns);
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    assert_eq!(of(&shortcuts, Command::LockVault), [""; 0]);
}

#[test]
fn a_shortcut_may_be_removed_and_defaults_restored() {
    let mut shortcuts = mac();
    shortcuts.clear(Command::Quit);
    assert_eq!(of(&shortcuts, Command::Quit), [""; 0]);
    assert!(shortcuts.changed(Command::Quit));
    shortcuts
        .assign(Command::LockVault, chord("cmd-l"))
        .unwrap();
    shortcuts.reset_all();
    assert_eq!(shortcuts, mac());
}

#[test]
fn changes_are_written_and_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("shortcuts.toml");
    assert_eq!(Shortcuts::load(&file, System::Mac), Ok(mac()));
    let mut shortcuts = mac();
    shortcuts
        .assign(Command::LockVault, chord("cmd-l"))
        .unwrap();
    shortcuts.clear(Command::Quit);
    shortcuts.save(&file).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("version = 1"), "{written}");
    assert!(written.contains("lock-vault = [\"cmd-l\"]"), "{written}");
    assert_eq!(Shortcuts::load(&file, System::Mac), Ok(shortcuts));
    // Each system keeps its own, and writing one leaves the other.
    let mut linux = Shortcuts::load(&file, System::Linux).unwrap();
    assert_eq!(linux, Shortcuts::load(&file, System::Linux).unwrap());
    assert!(!linux.changed(Command::LockVault));
    linux
        .assign(Command::LockVault, chord("ctrl-alt-l"))
        .unwrap();
    linux.save(&file).unwrap();
    let mac_again = Shortcuts::load(&file, System::Mac).unwrap();
    assert_eq!(of(&mac_again, Command::LockVault), ["cmd-l"]);
}

#[test]
fn a_file_that_cannot_be_trusted_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("shortcuts.toml");
    let read = |content: &str| {
        fs::write(&file, content).unwrap();
        Shortcuts::load(&file, System::Mac)
    };
    assert_eq!(read("version = 2\n[future]\n"), Err(LoadError::Newer));
    for damaged in [
        "not toml",
        "version = 0",
        "version = 1\n[macos]\nunknown = []",
        "version = 1\n[macos]\nquit = [\"cmd-foo\"]",
        // A letter alone would be taken from every terminal.
        "version = 1\n[macos]\nquit = [\"q\"]",
        "version = 1\nother = 1",
    ] {
        assert!(
            matches!(read(damaged), Err(LoadError::Damaged(_))),
            "{damaged}"
        );
    }
    let huge = format!("version = 1\n#{}", "x".repeat(100_000));
    assert!(matches!(read(&huge), Err(LoadError::Damaged(_))));
}

#[test]
fn the_list_shows_each_command_with_its_shortcuts() {
    let mut shortcuts = mac();
    shortcuts
        .assign(Command::LockVault, chord("cmd-l"))
        .unwrap();
    let list = ShortcutList::new(Language::French, &shortcuts);
    let rows = &list.list.rows;
    assert_eq!(rows.len(), Command::ALL.len());
    let row = |title: &str| {
        let row = rows.iter().find(|row| row.title == title);
        row.unwrap_or_else(|| panic!("{title}")).detail.clone()
    };
    assert_eq!(row("Diviser côte à côte"), "⌘D");
    assert_eq!(row("Onglet suivant"), "⌥⌘→, ⌃⇥, ⌘}");
    assert_eq!(row("Verrouiller le coffre"), "⌘L — modifié");
    assert_eq!(row("Coffre"), "aucun");
}

/// The list on a command.
fn on(command: Command, shortcuts: &Shortcuts) -> ShortcutList {
    let mut list = ShortcutList::new(Language::English, shortcuts);
    let found = (0..list.list.rows.len()).any(|rank| {
        list.list.select(rank);
        list.command() == Some(command)
    });
    assert!(found, "{command:?} is listed");
    list
}

#[test]
fn the_next_chord_typed_becomes_the_shortcut() {
    let mut shortcuts = mac();
    let mut list = on(Command::LockVault, &shortcuts);
    assert_eq!(list.command(), Some(Command::LockVault));
    // Nothing is taken before it is asked for.
    assert!(!list.typed(chord("cmd-l"), &mut shortcuts));
    assert!(!list.waiting());
    list.capture();
    assert!(list.waiting());
    let said = list.message(&shortcuts).unwrap();
    assert!(said.contains("Escape"), "{said}");
    assert!(list.typed(chord("cmd-l"), &mut shortcuts));
    assert!(!list.waiting());
    assert_eq!(of(&shortcuts, Command::LockVault), ["cmd-l"]);
    assert!(
        list.list.rows[list.list.selected().unwrap()]
            .detail
            .starts_with("⌘L")
    );
}

#[test]
fn escape_gives_up_and_backspace_removes() {
    let mut shortcuts = mac();
    let mut list = on(Command::SplitColumns, &shortcuts);
    list.capture();
    assert!(!list.typed(chord("escape"), &mut shortcuts));
    assert!(!list.waiting());
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    list.capture();
    assert!(list.typed(chord("backspace"), &mut shortcuts));
    assert_eq!(of(&shortcuts, Command::SplitColumns), [""; 0]);
}

#[test]
fn a_chord_that_cannot_be_used_is_explained_and_another_awaited() {
    let mut shortcuts = mac();
    let mut list = on(Command::LockVault, &shortcuts);
    list.capture();
    assert!(!list.typed(chord("shift-l"), &mut shortcuts));
    assert!(list.waiting());
    let said = list.message(&shortcuts).unwrap();
    assert!(said.contains("⇧L") && said.contains('⌘'), "{said}");
    assert!(!list.typed(chord("cmd-1"), &mut shortcuts));
    let said = list.message(&shortcuts).unwrap();
    assert!(said.contains("⌘1"), "{said}");
    assert!(list.typed(chord("cmd-l"), &mut shortcuts));
}

#[test]
fn a_chord_in_use_is_taken_only_once_confirmed() {
    let mut shortcuts = mac();
    let mut list = on(Command::LockVault, &shortcuts);
    list.capture();
    assert!(!list.typed(chord("cmd-d"), &mut shortcuts));
    assert!(list.confirming());
    let said = list.message(&shortcuts).unwrap();
    assert!(
        said.contains("⌘D") && said.contains("Split side by side"),
        "{said}"
    );
    assert!(!list.typed(chord("escape"), &mut shortcuts));
    assert!(!list.confirming() && !list.waiting());
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    list.capture();
    list.typed(chord("cmd-d"), &mut shortcuts);
    assert!(list.typed(chord("enter"), &mut shortcuts));
    assert_eq!(of(&shortcuts, Command::LockVault), ["cmd-d"]);
    // Another chord typed instead is considered in turn.
    list.capture();
    list.typed(chord("cmd-t"), &mut shortcuts);
    assert!(list.confirming());
    assert!(list.typed(chord("cmd-l"), &mut shortcuts));
    assert_eq!(of(&shortcuts, Command::LockVault), ["cmd-l"]);
}

#[test]
fn the_buttons_remove_and_restore() {
    let mut shortcuts = mac();
    let mut list = on(Command::SplitColumns, &shortcuts);
    list.clear(&mut shortcuts);
    assert_eq!(of(&shortcuts, Command::SplitColumns), [""; 0]);
    list.reset(&mut shortcuts);
    assert_eq!(of(&shortcuts, Command::SplitColumns), ["cmd-d"]);
    list.clear(&mut shortcuts);
    list.reset_all(&mut shortcuts);
    assert_eq!(shortcuts, mac());
    // Choosing another command gives up a capture.
    list.capture();
    list.choose(0);
    assert!(!list.waiting());
}

#[test]
fn menus_show_a_shortcut_any_keyboard_types() {
    // A menu shows the first one: a letter, a key known by name, the comma, or
    // the plus, minus and equal signs (which both keyboards reach without
    // Option), never another sign that French or Spanish keyboards only reach
    // through Option.
    for system in [System::Mac, System::Linux] {
        let shortcuts = Shortcuts::new(system);
        for command in Command::ALL {
            if let Some(shown) = shortcuts.of(command).first() {
                let key = shown.key.as_str();
                assert!(
                    key.len() > 1
                        || [",", "+", "-", "="].contains(&key)
                        || key.chars().all(|c| c.is_ascii_alphanumeric()),
                    "{command:?} shows {key}"
                );
            }
        }
    }
}

#[test]
fn a_linux_desktop_writes_keys_in_its_language() {
    let shown = |written, language| chord(written).shown(System::Linux, language);
    assert_eq!(
        shown("ctrl-shift-pagedown", Language::French),
        "Ctrl+Maj+Page suiv."
    );
    assert_eq!(shown("cmd-enter", Language::Spanish), "Super+Intro");
    assert_eq!(shown("alt-left", Language::French), "Alt+←");
}

#[test]
fn the_window_goes_full_screen_as_each_system_does() {
    // Control-Command-F on a Mac, F11 on a Linux desktop.
    assert_eq!(
        of(&mac(), Command::ToggleFullScreen),
        ["ctrl-cmd-f"].map(str::to_owned)
    );
    assert_eq!(
        of(&Shortcuts::new(System::Linux), Command::ToggleFullScreen),
        ["f11"].map(str::to_owned)
    );
    // It is in the menu of the window, with the others of the window.
    let window = SECTIONS
        .iter()
        .find(|(title, _)| *title == Text::WindowMenu)
        .unwrap();
    assert!(
        window
            .1
            .iter()
            .any(|group| group.contains(&Command::ToggleFullScreen))
    );
}

#[test]
fn the_main_shortcuts_of_a_window_are_those_of_its_system() {
    let linux = Shortcuts::new(System::Linux);
    // Alt-F4 closes a window on a Linux desktop; on a Mac Shift-Command-W
    // closes a tab, and the window is closed from its menu.
    assert_eq!(of(&linux, Command::CloseWindow), ["alt-f4"]);
    assert_eq!(of(&mac(), Command::CloseWindow), [""; 0]);
    assert_eq!(of(&mac(), Command::CloseTab), ["shift-cmd-w"]);
    // The desktops of Linux put away and enlarge windows with their own.
    assert_eq!(of(&linux, Command::Minimize), [""; 0]);
    assert_eq!(of(&linux, Command::Zoom), [""; 0]);
}

#[test]
fn the_list_is_searched_by_name_and_by_shortcut() {
    let shortcuts = mac();
    let mut list = ShortcutList::new(Language::English, &shortcuts);
    let all = list.list.rows.len();
    assert_eq!(all, Command::ALL.len());
    assert_eq!(list.query(), "");

    // By the name of the action, in any case, every word needed.
    list.search("SPLIT side", &shortcuts);
    assert_eq!(list.list.rows.len(), 1);
    assert_eq!(list.command(), Some(Command::SplitColumns));
    assert_eq!(list.list.rows[0].detail, "⌘D");

    // By the shortcut: the commands that hold it.
    list.search("⇧⌘D", &shortcuts);
    assert_eq!(list.command(), Some(Command::SplitRows));

    // Nothing found leaves nothing to change.
    list.search("zzz", &shortcuts);
    assert!(list.list.rows.is_empty());
    assert_eq!(list.command(), None);

    // The shortcut of a command found is changed as ever.
    let mut shortcuts = mac();
    list.search("split side", &shortcuts);
    list.clear(&mut shortcuts);
    assert_eq!(of(&shortcuts, Command::SplitColumns), [""; 0]);
    assert_eq!(list.command(), Some(Command::SplitColumns));
    // Even after a change, the search holds.
    assert_eq!(list.list.rows.len(), 1);

    // An empty search lists everything again.
    list.search("", &shortcuts);
    assert_eq!(list.list.rows.len(), all);
}

#[test]
fn typing_and_erasing_edit_the_search_and_give_up_a_change_under_way() {
    let shortcuts = mac();
    let mut list = ShortcutList::new(Language::English, &shortcuts);
    list.capture();
    for letter in "fon".chars() {
        list.type_char(letter, &shortcuts);
    }
    assert_eq!(list.query(), "fon");
    assert!(!list.waiting());
    assert_eq!(list.command(), Some(Command::Fonts));
    list.erase(&shortcuts);
    assert_eq!(list.query(), "fo");
    // Erasing nothing is harmless.
    list.search("", &shortcuts);
    list.erase(&shortcuts);
    assert_eq!(list.query(), "");
}

#[test]
fn the_list_of_shortcuts_is_grouped_as_the_menus_are() {
    let shortcuts = Shortcuts::new(System::Mac);
    let mut list = ShortcutList::new(Language::English, &shortcuts);

    let headings: Vec<_> = (0..list.list.rows.len())
        .filter_map(|rank| list.heading(rank))
        .collect();
    let expected: Vec<_> = [
        Text::TabMenu,
        Text::PaneMenu,
        Text::EditMenu,
        Text::ViewMenu,
        Text::SecurityMenu,
        Text::ToolsMenu,
        Text::WindowMenu,
        Text::ApplicationMenu,
    ]
    .into_iter()
    .map(|text| Language::English.text(text))
    .collect();
    assert_eq!(headings, expected);
    // Every command is still there, once.
    assert_eq!(list.list.rows.len(), Command::ALL.len());

    // A search keeps the heading of what it finds, and finds by category too.
    list.search("paste", &shortcuts);
    assert_eq!(
        list.heading(0),
        Some(Language::English.text(Text::EditMenu))
    );
    list.search(Language::English.text(Text::PaneMenu), &shortcuts);
    assert!(list.list.rows.iter().any(|row| row.title.contains("Split")));
}
