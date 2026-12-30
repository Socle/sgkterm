// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows of the settings.

use sgkterm_core::{
    dialog::{Dialog, Role, Target},
    i18n::Language,
    patterns::{Colour, Pattern},
    settings::{Settings, TicketDelegation},
    settings_page::Category,
};

fn word(text: &str, colour: Colour) -> Pattern {
    Pattern {
        text: text.to_owned(),
        colour,
    }
}

fn chosen() -> Settings {
    Settings {
        history_lines: 500,
        language: Some(Language::Spanish),
        option_as_meta: true,
        ticket_delegation: TicketDelegation::TrustedServers,
        kerberos_ca_file: Some("/etc/test/ca.pem".into()),
        notify_after: Some(10),
        notify_after_ssh: Some(20),
        follow_server_commands: Some(false),
        shell_marks: false,
        lock_after: Some(30),
        highlight: vec![word("error", Colour::Red), word("ok", Colour::Green)],
        ssh_agent: Some("~/agents/proton.sock".into()),
        font: Some("Menlo".into()),
        font_size: None,
    }
}

fn write(dialog: &mut Dialog, rank: usize, text: &str) {
    dialog.focus(Target::Field(rank));
    let field = dialog.field_mut().expect("a field has the keyboard");
    field.preset(text);
}

#[test]
fn the_window_shows_the_settings_and_gives_them_back() {
    for settings in [Settings::default(), chosen()] {
        for category in Category::ALL {
            let mut dialog = Dialog::settings_page(Language::French, category, &settings);
            assert_eq!(
                dialog.settings_form(&settings),
                Some(settings.clone()),
                "{category:?}"
            );
        }
    }
}

#[test]
fn an_empty_wait_tells_of_nothing_and_words_are_refused() {
    let mut dialog = Dialog::settings_page(Language::French, Category::Terminal, &chosen());
    write(&mut dialog, 1, " ");
    write(&mut dialog, 2, " ");
    let read = dialog.settings_form(&chosen()).expect("empty waits");
    assert_eq!((read.notify_after, read.notify_after_ssh), (None, None));
    for (rank, text) in [(0, "many"), (1, "0"), (1, "soon"), (2, "0"), (2, "soon")] {
        let mut dialog = Dialog::settings_page(Language::French, Category::Terminal, &chosen());
        write(&mut dialog, rank, text);
        assert_eq!(dialog.settings_form(&chosen()), None, "{text}");
        assert!(dialog.error.is_some());
    }
}

#[test]
fn the_words_are_listed_and_the_current_one_acted_on() {
    let mut dialog = Dialog::highlights(Language::French, &chosen().highlight, 1);
    assert_eq!(dialog.table_rows()[0].cells, ["error", "Rouge"]);
    assert_eq!(dialog.chosen_words(), [1]);
    assert_eq!(dialog.submit(), Some(Role::EditRule));
    let mut empty = Dialog::highlights(Language::French, &[], 3);
    assert!(empty.chosen_words().is_empty());
    assert_eq!(empty.submit(), None);
}

#[test]
fn a_word_is_written_with_its_colour() {
    let known = word("ok", Colour::Green);
    let mut dialog = Dialog::highlight_form(Language::French, Some(&known));
    assert_eq!(dialog.highlight_word(), Some(known));
    let mut empty = Dialog::highlight_form(Language::French, None);
    assert_eq!(empty.highlight_word(), None);
    assert!(empty.error.is_some());
}

#[test]
fn the_time_before_the_vault_locks_can_be_left_empty_for_never() {
    let mut dialog = Dialog::settings_page(Language::French, Category::Security, &chosen());
    write(&mut dialog, 0, " ");
    let read = dialog.settings_form(&chosen()).expect("an empty time");
    assert_eq!(read.lock_after, None);
    let mut dialog = Dialog::settings_page(Language::French, Category::Security, &chosen());
    write(&mut dialog, 0, "45");
    assert_eq!(
        dialog.settings_form(&chosen()).unwrap().lock_after,
        Some(45)
    );
    for text in ["0", "soon", "-3"] {
        let mut dialog = Dialog::settings_page(Language::French, Category::Security, &chosen());
        write(&mut dialog, 0, text);
        assert_eq!(dialog.settings_form(&chosen()), None, "{text}");
        assert!(dialog.error.is_some());
    }
}

#[test]
fn an_agent_that_is_not_a_socket_is_said_in_the_window() {
    let base = Settings::default();
    let mut dialog = Dialog::settings_page(Language::English, Category::Advanced, &base);
    write(&mut dialog, 0, "agent.sock");
    assert_eq!(dialog.settings_form(&base), None);
    assert!(dialog.error.is_some());
    write(&mut dialog, 0, "~/agents/proton.sock");
    let settings = dialog.settings_form(&base).expect("a socket");
    assert_eq!(settings.ssh_agent.as_deref(), Some("~/agents/proton.sock"));
    write(&mut dialog, 0, "");
    assert_eq!(dialog.settings_form(&base).unwrap().ssh_agent, None);
}

#[test]
fn the_window_keeps_the_font_the_list_of_fonts_chose() {
    for category in Category::ALL {
        let mut dialog = Dialog::settings_page(Language::English, category, &chosen());
        let read = dialog.settings_form(&chosen()).unwrap();
        assert_eq!(read.font.as_deref(), Some("Menlo"), "{category:?}");
    }
}

#[test]
fn a_page_offers_to_save_only_what_was_changed() {
    let mut page =
        Dialog::settings_page(Language::English, Category::Terminal, &Settings::default());
    let save = page.buttons[0].clone();
    assert!(!page.unwritten());
    assert!(!page.offers(&save));
    write(&mut page, 1, "45");
    assert!(page.unwritten());
    assert!(page.offers(&save));
    // Saved, there is nothing left to save.
    page.kept();
    assert!(!page.offers(&save));
    // Put back by hand, it is unchanged again.
    write(&mut page, 1, "40");
    write(&mut page, 1, "45");
    assert!(!page.offers(&save));
}

#[test]
fn following_servers_has_its_own_box() {
    let base = Settings::default();
    let mut dialog = Dialog::settings_page(Language::French, Category::Terminal, &base);
    assert!(!dialog.toggles[1].on);
    dialog.toggles[1].on = true;
    let read = dialog.settings_form(&base).expect("valid");
    assert!(read.signals_server_commands());
    assert_eq!(read.notify_after_ssh, None);
    // Never asked for, it follows the delay of the notices, as before.
    let mut dialog = Dialog::settings_page(Language::French, Category::Terminal, &base);
    write(&mut dialog, 2, "20");
    let read = dialog.settings_form(&base).expect("valid");
    assert!(read.signals_server_commands());
    assert_eq!(read.follow_server_commands, None);
}
