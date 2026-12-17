// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The menu of a right click on a terminal.

use sgkterm_core::{
    i18n::{Language, Text},
    menu::{
        APPLICATION, Command, Entry, SECTIONS, TerminalPlace, button_menu, section_lines, tab_menu,
        terminal_menu,
    },
    shortcuts::{Shortcuts, System},
};

/// A terminal with or without a selection, other panes and a server.
fn at(selection: bool, shared: bool, remote: bool) -> TerminalPlace {
    TerminalPlace {
        there: true,
        selection,
        shared,
        remote,
        ready: remote,
        synchronized: None,
        vault_open: false,
        ended: false,
    }
}

fn commands(entries: &[Entry]) -> Vec<Option<(Command, bool)>> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Item {
                command, enabled, ..
            } => Some((*command, *enabled)),
            Entry::Separator => None,
        })
        .collect()
}

#[test]
fn offers_the_clipboard_then_the_panes_and_the_tabs() {
    assert_eq!(
        commands(&terminal_menu(Language::English, at(true, true, true))),
        [
            Some((Command::Copy, true)),
            Some((Command::Paste, true)),
            Some((Command::Find, true)),
            Some((Command::Diagnose, true)),
            Some((Command::Summary, true)),
            Some((Command::ShowFiles, false)),
            None,
            Some((Command::SplitColumns, true)),
            Some((Command::SplitRows, true)),
            Some((Command::BalancePanes, true)),
            Some((Command::PaneToTab, true)),
            Some((Command::ClosePane, true)),
            None,
            Some((Command::ToggleSync, true)),
            Some((Command::ShowSnippets, true)),
            None,
            Some((Command::NewTab, true)),
            Some((Command::QuickConnect, true)),
            Some((Command::CloseTab, true)),
            None,
            Some((Command::Themes, true)),
            Some((Command::Fonts, true)),
            Some((Command::Shortcuts, true)),
        ]
    );
}

#[test]
fn a_tab_offers_what_can_be_done_with_it() {
    assert_eq!(
        commands(&tab_menu(Language::English, 2, false)),
        [
            Some((Command::NewTab, true)),
            Some((Command::QuickConnect, true)),
            None,
            Some((Command::SplitColumns, true)),
            Some((Command::SplitRows, true)),
            Some((Command::BalancePanes, true)),
            Some((Command::ToggleSync, true)),
            Some((Command::SaveWorkspace, true)),
            None,
            Some((Command::CloseTab, true)),
        ]
    );
    // One pane is nothing to synchronize.
    let alone = commands(&tab_menu(Language::French, 1, false));
    assert_eq!(alone[5], Some((Command::BalancePanes, false)));
    assert_eq!(alone[6], Some((Command::ToggleSync, false)));
    for language in Language::ALL {
        assert_eq!(tab_menu(language, 1, false).len(), 10);
    }
}

/// The text of the entry of a command.
fn label(entries: &[Entry], wanted: Command) -> (&'static str, bool) {
    offered(entries, wanted).expect("the command is in the menu")
}

/// The same, unless the menu does not offer the command at all.
fn offered(entries: &[Entry], wanted: Command) -> Option<(&'static str, bool)> {
    entries.iter().find_map(|entry| match entry {
        Entry::Item {
            command,
            label,
            enabled,
        } if *command == wanted => Some((*label, *enabled)),
        _ => None,
    })
}

#[test]
fn a_pane_is_taken_in_or_out_only_of_synchronized_input() {
    let said = |synchronized| {
        let place = TerminalPlace {
            synchronized,
            ..at(false, true, true)
        };
        let entries = terminal_menu(Language::English, place);
        (
            offered(&entries, Command::ToggleSync),
            offered(&entries, Command::TogglePane),
        )
    };
    let leave = Language::English.text(Text::LeavePaneOut);
    let join = Language::English.text(Text::TakePaneIn);
    let start = Language::English.text(Text::ToggleSync);
    let stop = Language::English.text(Text::StopSyncCommand);
    assert_eq!(said(None), (Some((start, true)), None));
    assert_eq!(said(Some(true)), (Some((stop, true)), Some((leave, true))));
    assert_eq!(said(Some(false)), (Some((stop, true)), Some((join, true))));
}

#[test]
fn a_tab_offers_to_stop_the_synchronized_input_it_has() {
    let entries = tab_menu(Language::English, 2, true);
    let stop = Language::English.text(Text::StopSyncCommand);
    assert_eq!(label(&entries, Command::ToggleSync), (stop, true));
}

#[test]
fn a_pane_alone_in_its_tab_has_nothing_to_synchronize_with() {
    let entries = terminal_menu(Language::English, at(false, false, true));
    assert_eq!(offered(&entries, Command::ToggleSync), None);
    assert_eq!(offered(&entries, Command::BalancePanes), None);
}

#[test]
fn nothing_can_be_copied_without_a_selection() {
    let entries = commands(&terminal_menu(Language::English, at(false, true, true)));
    assert_eq!(entries[0], Some((Command::Copy, false)));
}

#[test]
fn a_pane_alone_in_its_tab_moves_nowhere() {
    let entries = terminal_menu(Language::English, at(true, false, true));
    assert_eq!(offered(&entries, Command::PaneToTab), None);
}

#[test]
fn only_a_session_of_a_server_is_diagnosed() {
    let entries = terminal_menu(Language::English, at(true, true, false));
    assert_eq!(offered(&entries, Command::Diagnose), None);
}

#[test]
fn only_a_server_whose_shell_runs_is_asked_for_a_summary() {
    let said = |remote, ready| {
        let place = TerminalPlace {
            ready,
            ..at(false, false, remote)
        };
        offered(&terminal_menu(Language::English, place), Command::Summary).map(|said| said.1)
    };
    assert_eq!(said(true, true), Some(true));
    assert_eq!(said(true, false), Some(false));
    assert_eq!(said(false, true), None);
}

#[test]
fn speaks_the_language_of_the_interface() {
    let entries = terminal_menu(Language::Spanish, at(true, true, true));
    assert!(matches!(&entries[1], Entry::Item { label: "Pegar", .. }));
}

#[test]
fn the_button_of_linux_reaches_every_command_once() {
    let reached: Vec<Command> = button_menu()
        .flat_map(|(_, groups)| groups.iter().flat_map(|group| group.iter().copied()))
        .collect();
    // What only macOS does to an application, and the update engine no Linux
    // build carries.
    let absent = [
        Command::Hide,
        Command::HideOthers,
        Command::ShowAll,
        Command::CheckForUpdates,
        Command::AutomaticUpdates,
    ];
    for command in Command::ALL {
        let times = reached.iter().filter(|&&found| found == command).count();
        let expected = usize::from(!absent.contains(&command));
        assert_eq!(times, expected, "{command:?}");
    }
    // The application first, then the sections the bar of macOS has too.
    let titles: Vec<Text> = button_menu().map(|(title, _)| title).collect();
    assert_eq!(titles.first(), Some(&Text::ApplicationMenu));
    assert_eq!(titles[1..], SECTIONS.map(|(title, _)| title));
    for language in Language::ALL {
        assert!(titles.iter().all(|&title| !language.text(title).is_empty()));
    }
}

#[test]
fn a_section_shows_its_groups_with_their_keys_and_what_applies() {
    let shortcuts = Shortcuts::new(System::Linux);
    let lines = |groups, place| section_lines(Language::French, groups, place, &shortcuts);
    let application = lines(APPLICATION, TerminalPlace::default());
    let separators = |lines: &[(Entry, String)]| {
        lines
            .iter()
            .filter(|(entry, _)| *entry == Entry::Separator)
            .count()
    };
    assert_eq!(separators(&application), APPLICATION.len() - 1);
    assert!(matches!(
        application.last(),
        Some((
            Entry::Item {
                command: Command::Quit,
                enabled: true,
                ..
            },
            keys
        )) if keys == "Ctrl+Maj+Q"
    ));
    let state = |lines: &[(Entry, String)], wanted| {
        lines.iter().find_map(|(entry, _)| match entry {
            Entry::Item {
                command, enabled, ..
            } if *command == wanted => Some(*enabled),
            _ => None,
        })
    };
    // From the home page, nothing is selected and no pane stands anywhere.
    let all = |place| {
        SECTIONS
            .into_iter()
            .flat_map(|(_, groups)| lines(groups, place))
            .collect::<Vec<_>>()
    };
    let home = all(TerminalPlace::default());
    for command in [
        Command::Copy,
        Command::Cut,
        Command::SplitColumns,
        Command::ClosePane,
        Command::PaneToTab,
        Command::PaneLeft,
        Command::ToggleSync,
        Command::TogglePane,
        Command::Diagnose,
        Command::Summary,
    ] {
        assert_eq!(state(&home, command), Some(false), "{command:?}");
    }
    assert_eq!(state(&home, Command::QuickConnect), Some(true));
    let busy = TerminalPlace {
        there: true,
        selection: true,
        shared: true,
        remote: true,
        ready: true,
        synchronized: Some(true),
        vault_open: true,
        ended: false,
    };
    let busy = all(busy);
    for command in [
        Command::Copy,
        Command::PaneToTab,
        Command::PaneLeft,
        Command::ToggleSync,
        Command::TogglePane,
        Command::Diagnose,
        Command::Summary,
    ] {
        assert_eq!(state(&busy, command), Some(true), "{command:?}");
    }
    // Only a text being written has something to cut, which has its own menu.
    assert_eq!(state(&busy, Command::Cut), Some(false));
}

#[test]
fn the_files_are_offered_on_a_server_whose_shell_runs() {
    let offered = |remote, ready| {
        let place = TerminalPlace {
            remote,
            ready,
            ..at(false, false, remote)
        };
        commands(&terminal_menu(Language::English, place))
            .contains(&Some((Command::ShowFiles, true)))
    };
    assert!(offered(true, true));
    assert!(!offered(true, false));
    assert!(!offered(false, true));
}

#[test]
fn the_files_are_greyed_in_a_tab_of_several_panes() {
    let place = at(false, true, true);
    assert!(
        commands(&terminal_menu(Language::English, place))
            .contains(&Some((Command::ShowFiles, false)))
    );
    let offered = button_menu().any(|(_, groups)| {
        section_lines(
            Language::English,
            groups,
            place,
            &Shortcuts::new(System::Linux),
        )
        .iter()
        .any(|(entry, _)| {
            matches!(
                entry,
                Entry::Item {
                    command: Command::ShowFiles,
                    enabled: true,
                    ..
                }
            )
        })
    });
    assert!(!offered);
}

#[test]
fn the_vault_is_locked_only_when_it_is_open() {
    let offered = |vault_open| {
        let place = TerminalPlace {
            vault_open,
            ..TerminalPlace::default()
        };
        button_menu().any(|(_, groups)| {
            section_lines(
                Language::English,
                groups,
                place,
                &Shortcuts::new(System::Linux),
            )
            .iter()
            .any(|(entry, _)| {
                matches!(
                    entry,
                    Entry::Item {
                        command: Command::LockVault,
                        enabled: true,
                        ..
                    }
                )
            })
        })
    };
    assert!(offered(true));
    assert!(!offered(false));
}

#[test]
fn a_local_terminal_alone_is_not_offered_what_it_never_will_be() {
    let offered = commands(&terminal_menu(Language::English, at(false, false, false)));
    for command in [
        Command::Diagnose,
        Command::Summary,
        Command::ShowFiles,
        Command::BalancePanes,
        Command::PaneToTab,
        Command::ToggleSync,
        Command::TogglePane,
    ] {
        assert!(
            !offered.iter().flatten().any(|(known, _)| *known == command),
            "{command:?}"
        );
    }
}

#[test]
fn a_session_that_ended_can_be_reconnected_from_its_menu() {
    let live = commands(&terminal_menu(Language::English, at(false, false, true)));
    assert!(!live.contains(&Some((Command::Reconnect, true))));
    let over = TerminalPlace {
        ready: false,
        ended: true,
        ..at(false, false, true)
    };
    let entries = terminal_menu(Language::English, over);
    assert!(commands(&entries).contains(&Some((Command::Reconnect, true))));
    let label = entries.iter().find_map(|entry| match entry {
        Entry::Item {
            command: Command::Reconnect,
            label,
            ..
        } => Some(*label),
        _ => None,
    });
    assert_eq!(label, Some("Reconnect"));
    let label = |language| {
        terminal_menu(language, over)
            .iter()
            .find_map(|entry| match entry {
                Entry::Item {
                    command: Command::Reconnect,
                    label,
                    ..
                } => Some(*label),
                _ => None,
            })
    };
    assert_eq!(label(Language::French), Some("Reconnecter"));
    assert_eq!(label(Language::Spanish), Some("Reconectar"));
}

#[test]
fn a_terminal_of_this_computer_has_nothing_to_reconnect() {
    let local = TerminalPlace {
        ended: false,
        ..at(false, false, false)
    };
    assert!(
        !commands(&terminal_menu(Language::English, local))
            .contains(&Some((Command::Reconnect, true)))
    );
}

#[test]
fn the_menu_bar_reconnects_only_a_session_that_ended() {
    let shortcuts = Shortcuts::new(System::Mac);
    let enabled = |place| {
        SECTIONS
            .iter()
            .flat_map(|(_, groups)| section_lines(Language::English, groups, place, &shortcuts))
            .find_map(|(entry, _)| match entry {
                Entry::Item {
                    command: Command::Reconnect,
                    enabled,
                    ..
                } => Some(enabled),
                _ => None,
            })
    };
    assert_eq!(enabled(at(false, false, true)), Some(false));
    let over = TerminalPlace {
        ready: false,
        ended: true,
        ..at(false, false, true)
    };
    assert_eq!(enabled(over), Some(true));
}

/// The lines of the menu bar of a Mac that act on a terminal wait for one: on the
/// home page there is none. What can be asked anywhere stays available.
#[test]
fn the_menu_bar_offers_what_a_terminal_can_do_only_where_there_is_one() {
    use sgkterm_core::menu::{TerminalPlace, available_in_menu_bar};

    let home = TerminalPlace::default();
    let terminal = TerminalPlace {
        there: true,
        ..TerminalPlace::default()
    };
    for command in [
        Command::SplitColumns,
        Command::SplitRows,
        Command::ClosePane,
        Command::ToggleSync,
        Command::Reconnect,
        Command::Diagnose,
    ] {
        assert!(!available_in_menu_bar(command, home), "{command:?} at home");
    }
    for command in [
        Command::SplitColumns,
        Command::SplitRows,
        Command::ClosePane,
    ] {
        assert!(available_in_menu_bar(command, terminal), "{command:?}");
    }
    // The panes of a tab that has several.
    assert!(!available_in_menu_bar(Command::PaneLeft, terminal));
    let shared = TerminalPlace {
        shared: true,
        ..terminal
    };
    assert!(available_in_menu_bar(Command::PaneLeft, shared));
    // What does not depend on a terminal is always there, as what depends on the
    // text selected or on a vault whose state the bar does not follow.
    for command in [
        Command::NewTab,
        Command::Palette,
        Command::Copy,
        Command::Cut,
        Command::Paste,
        Command::LockVault,
        Command::Settings,
        Command::Quit,
    ] {
        assert!(available_in_menu_bar(command, home), "{command:?}");
    }
}
