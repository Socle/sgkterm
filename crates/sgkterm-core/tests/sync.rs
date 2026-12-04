// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Synchronized input: which panes receive what is typed, and what asks first.

use sgkterm_core::{
    dialog::{Dialog, Role, Target},
    i18n::Language,
    input::{InputMode, Key, KeyPress, Modifiers},
    sync::{Inclusion, Pane, Proposal, Synchronized, Typed, mark_on_top, mixed_prompts, propose},
    themes::Library,
};

fn ready(id: u32) -> Pane<u32> {
    Pane {
        id,
        ready: true,
        sensitive: false,
    }
}

fn busy(id: u32) -> Pane<u32> {
    Pane {
        ready: false,
        ..ready(id)
    }
}

fn sensitive(id: u32) -> Pane<u32> {
    Pane {
        sensitive: true,
        ..ready(id)
    }
}

/// Synchronized input on tab 1, with what was confirmed among the sensitive.
fn started(panes: &[Pane<u32>], confirmed: &[u32]) -> Synchronized<u8, u32> {
    let proposal = propose(panes).unwrap();
    Synchronized::start(1, proposal, confirmed).unwrap()
}

fn recipients(sync: &mut Synchronized<u8, u32>, focused: u32, panes: &[Pane<u32>]) -> Vec<u32> {
    sync.recipients(focused, panes)
}

#[test]
fn the_ready_panes_are_proposed_and_the_sensitive_ones_set_apart() {
    let panes = [ready(1), busy(2), sensitive(3), ready(4)];
    assert_eq!(
        propose(&panes),
        Some(Proposal {
            safe: vec![1, 4],
            sensitive: vec![3],
        })
    );
    // One pane is nothing to synchronize.
    assert_eq!(propose(&[ready(1), busy(2)]), None);
    assert_eq!(propose::<u32>(&[]), None);
}

#[test]
fn what_is_typed_in_a_participant_goes_to_every_participant() {
    let panes = [ready(1), ready(2), ready(3)];
    let mut sync = started(&panes, &[]);
    assert_eq!(recipients(&mut sync, 2, &panes), [1, 2, 3]);
    assert_eq!(sync.len(), 3);
}

#[test]
fn an_excluded_pane_receives_only_what_is_typed_in_it() {
    let panes = [ready(1), ready(2), ready(3)];
    let mut sync = started(&panes, &[]);
    sync.exclude(2);
    assert!(!sync.participates(2));
    assert_eq!(recipients(&mut sync, 1, &panes), [1, 3]);
    assert_eq!(recipients(&mut sync, 2, &panes), [2]);
    // Included again, it takes part again.
    assert_eq!(sync.include(panes[1]), Inclusion::Done);
    assert_eq!(recipients(&mut sync, 1, &panes), [1, 2, 3]);
}

#[test]
fn a_pane_that_cannot_receive_leaves_and_does_not_come_back_alone() {
    let all = [ready(1), ready(2), ready(3)];
    let mut sync = started(&all, &[]);
    // A question, or the end of its session.
    let asking = [ready(1), busy(2), ready(3)];
    assert_eq!(recipients(&mut sync, 1, &asking), [1, 3]);
    assert_eq!(recipients(&mut sync, 1, &all), [1, 3]);
    assert_eq!(sync.include(busy(2)), Inclusion::NotReady);
    assert!(!sync.participates(2));
    // A closed pane is gone from the count.
    sync.follow(&[ready(1)]);
    assert_eq!(sync.len(), 1);
}

#[test]
fn a_new_pane_never_joins_by_itself() {
    let panes = [ready(1), ready(2)];
    let mut sync = started(&panes, &[]);
    let more = [ready(1), ready(2), ready(3)];
    assert_eq!(recipients(&mut sync, 1, &more), [1, 2]);
    assert_eq!(recipients(&mut sync, 3, &more), [3]);
}

#[test]
fn a_sensitive_server_takes_part_only_once_confirmed() {
    let panes = [ready(1), sensitive(2), sensitive(3)];
    // Confirming one confirms no other; what is not proposed cannot be.
    let mut sync = started(&panes, &[3, 9]);
    assert_eq!(recipients(&mut sync, 1, &panes), [1, 3]);
    assert_eq!(recipients(&mut sync, 2, &panes), [2]);

    assert_eq!(sync.include(panes[1]), Inclusion::Confirm);
    assert!(!sync.participates(2));
    sync.confirm(panes[1]);
    assert_eq!(recipients(&mut sync, 1, &panes), [1, 2, 3]);

    // Having left, it is confirmed anew.
    sync.exclude(2);
    assert_eq!(sync.include(panes[1]), Inclusion::Confirm);
}

#[test]
fn a_server_marked_sensitive_meanwhile_leaves() {
    let panes = [ready(1), ready(2)];
    let mut sync = started(&panes, &[]);
    let marked = [ready(1), sensitive(2)];
    assert_eq!(recipients(&mut sync, 1, &marked), [1]);
    assert_eq!(recipients(&mut sync, 1, &panes), [1]);
}

#[test]
fn refusing_every_pane_starts_nothing() {
    let panes = [sensitive(1), sensitive(2)];
    let proposal = propose(&panes).unwrap();
    assert!(Synchronized::<u8, u32>::start(1, proposal, &[]).is_none());
}

#[test]
fn synchronized_input_belongs_to_one_tab() {
    let sync = started(&[ready(1), ready(2)], &[]);
    assert!(sync.is_on(&1));
    assert!(!sync.is_on(&2));
}

fn key(key: Key) -> Typed {
    Typed::Key(KeyPress {
        key,
        modifiers: Modifiers::default(),
    })
}

#[test]
fn each_terminal_receives_what_its_program_asked() {
    let plain = InputMode::default();
    let full_screen = InputMode {
        application_cursor: true,
        bracketed_paste: true,
        ..InputMode::default()
    };
    let up = key(Key::Up);
    assert_eq!(up.bytes(&plain, false), Some(b"\x1b[A".to_vec()));
    assert_eq!(up.bytes(&full_screen, false), Some(b"\x1bOA".to_vec()));

    let paste = Typed::Paste("ls\npwd".to_owned());
    assert_eq!(paste.bytes(&plain, false), Some(b"ls\rpwd".to_vec()));
    assert_eq!(
        paste.bytes(&full_screen, false),
        Some(b"\x1b[200~ls\npwd\x1b[201~".to_vec())
    );
    let text = Typed::Text("é".to_owned());
    assert_eq!(text.bytes(&plain, false), Some("é".as_bytes().to_vec()));
    // Command belongs to the application.
    let command = Typed::Key(KeyPress {
        key: Key::Character('a'),
        modifiers: Modifiers {
            command: true,
            ..Modifiers::default()
        },
    });
    assert_eq!(command.bytes(&plain, false), None);
}

#[test]
fn a_text_with_a_line_break_asks_first() {
    let lines = |typed: Typed| typed.lines();
    assert_eq!(lines(Typed::Paste("ls".to_owned())), None);
    assert_eq!(lines(Typed::Paste("ls\n".to_owned())), Some(1));
    assert_eq!(lines(Typed::Paste("ls\r".to_owned())), Some(1));
    assert_eq!(lines(Typed::Paste("a\r\nb\r\nc".to_owned())), Some(3));
    assert_eq!(lines(Typed::Paste("a\n\nb\n".to_owned())), Some(3));
    assert_eq!(lines(Typed::Text("a\nb".to_owned())), Some(2));
    // Return typed by hand is a keystroke like any other.
    assert_eq!(lines(key(Key::Enter)), None);
}

#[test]
fn the_question_before_a_paste_shows_what_goes_where() {
    let text = "echo one\necho \u{1b}[2Jtwo\n3\n4\n5\n6\n7";
    for language in Language::ALL {
        let mut dialog = Dialog::sync_paste(language, text, 4, &["db".to_owned()]);
        let body = dialog.body.join("\n");
        assert!(
            body.contains('7') && body.contains('4'),
            "{language:?} {body}"
        );
        assert!(body.contains("db"), "{language:?}");
        assert!(body.contains("echo one"), "{language:?}");
        assert!(!body.contains('\u{1b}'), "{language:?}");
        // The first lines only.
        assert!(!dialog.body.iter().any(|line| line == "6"), "{language:?}");
        // A stray Return sends nothing.
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept), "{language:?}");
    }
}

#[test]
fn no_sensitive_server_is_ticked_beforehand() {
    for language in Language::ALL {
        let names = ["db".to_owned(), "web\u{7}".to_owned()];
        let mut dialog = Dialog::sync_sensitive(language, &names);
        let boxes: Vec<(&str, bool)> = dialog
            .toggles
            .iter()
            .map(|toggle| (toggle.label.as_str(), toggle.on))
            .collect();
        assert_eq!(boxes, [("db", false), ("web", false)], "{language:?}");
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.focus(Target::Toggle(1));
        assert_eq!(dialog.submit(), None);
        assert!(dialog.toggles[1].on && !dialog.toggles[0].on);
    }
}

#[test]
fn the_banner_is_readable_on_every_theme() {
    let library = Library::load(std::path::Path::new("no folder"));
    for named in library.themes() {
        let (background, text) = named.theme.interface().banner();
        assert!(text.contrast(background) >= 4.5, "{}", named.name);
        // It stands apart from the bar of the tabs.
        assert!(
            background.contrast(named.theme.interface().chrome) >= 3.0,
            "{}",
            named.name
        );
    }
}

#[test]
fn the_mark_of_a_pane_stays_out_of_the_way_of_what_is_typed() {
    // At the top: a full screen writes at the bottom.
    assert!(mark_on_top(Some(23), false));
    assert!(mark_on_top(Some(1), false));
    // A screen just cleared writes on the first line: the mark goes down.
    assert!(!mark_on_top(Some(0), false));
    // The search bar holds that corner while it is open.
    assert!(!mark_on_top(Some(23), true));
    // Nothing is being typed where no cursor shows.
    assert!(mark_on_top(None, false));
}

#[test]
fn panes_are_in_different_states_when_only_some_wait_at_a_password_prompt() {
    assert!(mixed_prompts([true, false]));
    assert!(mixed_prompts([false, false, true]));
    assert!(!mixed_prompts([true, true]));
    assert!(!mixed_prompts([false, false]));
    assert!(!mixed_prompts([true]));
    assert!(!mixed_prompts([]));
}

#[test]
fn the_banner_warns_of_different_states_in_every_language() {
    for language in [Language::English, Language::French, Language::Spanish] {
        let calm = language.sync_banner(3);
        let warned = language.sync_mixed_prompts(1, 3);
        assert_ne!(warned, calm);
        assert!(warned.contains('1') && warned.contains('3'), "{warned}");
        assert!(warned.contains("sudo"), "{warned}");
    }
}

#[test]
fn a_paste_that_would_run_unread_is_asked_about() {
    use sgkterm_core::input::InputMode;
    let plain = InputMode::default();
    let announced = InputMode {
        bracketed_paste: true,
        ..plain
    };
    let paste = |text: &str| Typed::Paste(text.to_owned());
    assert_eq!(paste("ls\nrm a").runs_unread(&plain), Some(2));
    assert_eq!(paste("ls\n").runs_unread(&plain), Some(1));
    assert_eq!(paste("ls").runs_unread(&plain), None);
    assert_eq!(paste("ls\nrm a").runs_unread(&announced), None);
    assert_eq!(Typed::Text("a\n".to_owned()).runs_unread(&plain), None);
}

#[test]
fn the_question_about_a_paste_shows_it_and_a_stray_return_sends_nothing() {
    let mut dialog = Dialog::paste(Language::French, "ls\nrm a");
    assert!(dialog.body.iter().any(|line| line == "rm a"));
    assert_eq!(dialog.submit(), Some(Role::Cancel));
}
