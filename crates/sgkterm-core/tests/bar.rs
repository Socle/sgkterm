// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar above the terminals: its buttons, what it shows of the ticket, and
//! its colours.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sgkterm_core::{
    bar::{self, PillState},
    i18n::{Language, Text},
    menu::Command,
    shortcuts::{Shortcuts, System},
    tabs,
    theme::{Rgb, Theme},
    themes::builtin,
    ticket::{Held, TicketStatus},
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// A ticket ending that many seconds from now, or ended that long ago.
fn ticket(left: i64) -> Held {
    let away = Duration::from_secs(left.unsigned_abs());
    Held {
        cache: "FILE:/tmp/ticket".to_owned(),
        principal: "alice@SGKTERM.TEST".to_owned(),
        starts: SystemTime::UNIX_EPOCH,
        ends: if left < 0 { now() - away } else { now() + away },
        renewable_until: None,
    }
}

#[test]
fn the_bar_offers_the_search_the_snippets_the_tunnels_and_the_files() {
    let shortcuts = Shortcuts::new(System::Mac);
    let buttons = bar::buttons(Language::English, &shortcuts, 0, false, 1);
    let commands: Vec<_> = buttons.iter().map(|button| button.command).collect();
    assert_eq!(
        commands,
        [
            Command::Palette,
            Command::ShowSnippets,
            Command::ShowTunnels,
            Command::ShowFiles
        ]
    );
    for button in &buttons {
        assert_eq!(button.badge, None);
    }
}

#[test]
fn the_files_button_is_disabled_for_a_tab_of_several_panes() {
    let shortcuts = Shortcuts::new(System::Mac);
    let enabled = |panes| {
        bar::buttons(Language::English, &shortcuts, 0, false, panes).map(|button| button.enabled)
    };
    // The home page has no pane, so no terminal to run a snippet on or to browse.
    assert_eq!(enabled(0), [true, false, true, false]);
    assert_eq!(enabled(1), [true; 4]);
    assert_eq!(enabled(2), [true, true, true, false]);
    for language in Language::ALL {
        let [.., files] = bar::buttons(language, &shortcuts, 0, false, 2);
        assert_eq!(files.tooltip, language.text(Text::FilesOnePane));
    }
}

#[test]
fn each_button_says_its_name_and_its_shortcut() {
    for language in Language::ALL {
        let shortcuts = Shortcuts::new(System::Mac);
        let mut all = vec![bar::home(language, &shortcuts)];
        all.extend(bar::buttons(language, &shortcuts, 0, false, 1));
        for button in all {
            let name = language.text(button.command.label());
            let chord = shortcuts.of(button.command)[0].shown(System::Mac, Language::English);
            assert_eq!(
                button.tooltip,
                format!("{} ({chord})", name.trim_end_matches('…'))
            );
        }
    }
}

#[test]
fn a_command_without_shortcut_says_its_name_alone() {
    let mut shortcuts = Shortcuts::new(System::Mac);
    shortcuts.clear(Command::ShowSnippets);
    let buttons = bar::buttons(Language::English, &shortcuts, 0, false, 1);
    let name = Language::English.text(Command::ShowSnippets.label());
    assert_eq!(buttons[1].tooltip, name.trim_end_matches('…'));
}

#[test]
fn the_home_button_leads_to_the_servers() {
    let shortcuts = Shortcuts::new(System::Mac);
    let home = bar::home(Language::English, &shortcuts);
    assert_eq!(home.command, Command::ShowServers);
}

#[test]
fn the_tunnels_show_how_many_are_open_and_whether_one_asks() {
    let shortcuts = Shortcuts::new(System::Mac);
    let badge = |open, asking| {
        bar::buttons(Language::English, &shortcuts, open, asking, 1)[2]
            .badge
            .clone()
    };
    assert_eq!(badge(2, false).as_deref(), Some("2"));
    // A question waiting matters more than a count.
    assert_eq!(badge(2, true).as_deref(), Some("?"));
    assert_eq!(badge(0, true).as_deref(), Some("?"));
    assert_eq!(badge(0, false), None);
}

#[test]
fn the_ticket_says_how_long_it_has_left() {
    let shortcuts = Shortcuts::new(System::Mac);
    let pill = |status: &TicketStatus| bar::ticket(status, now(), Language::English, &shortcuts);
    let valid = |left| TicketStatus::Valid(ticket(left));
    // Whole hours, then minutes, never more than what is left.
    for (left, text, state) in [
        (10 * 3600 - 1, "9 h", PillState::Valid),
        (2 * 3600, "2 h", PillState::Valid),
        (3601, "1 h", PillState::Valid),
        (3599, "59 min", PillState::Ending),
        (60, "1 min", PillState::Ending),
        (59, "<1 min", PillState::Ending),
    ] {
        let shown = pill(&valid(left));
        assert_eq!((shown.text.as_str(), shown.state), (text, state), "{left}");
        assert!(shown.tooltip.contains(text), "{}", shown.tooltip);
    }
    // One that ended since it was last looked at is not announced as valid.
    assert_eq!(pill(&valid(-1)).state, PillState::Expired);
    assert_eq!(
        pill(&TicketStatus::Expired(ticket(-60))).state,
        PillState::Expired
    );
    let absent = pill(&TicketStatus::Absent);
    assert_eq!(
        (absent.text.as_str(), absent.state),
        ("Ticket", PillState::Absent)
    );
    let chord = shortcuts.of(Command::ShowTicket)[0].shown(System::Mac, Language::English);
    assert!(absent.tooltip.contains(&chord));
}

/// Every shipped theme, and invented ones as an imported file may be: of the
/// colours of the logo, or of little contrast.
fn themes() -> Vec<Theme> {
    let mut themes: Vec<_> = builtin().into_iter().map(|named| named.theme).collect();
    for (background, foreground) in [
        (0x0045_c9b2, 0x0000_0000),
        (0x0014_7c72, 0x00ff_ffff),
        (0x0023_334f, 0x00e8_f0ff),
        (0x00e8_f0ff, 0x0023_334f),
        (0x0000_2b36, 0x0093_a1a1),
        (0x00fd_f6e3, 0x0058_6e75),
        (0x0080_8080, 0x0090_9090),
        (0x003a_6ea5, 0x00ff_ffff),
    ] {
        let mut theme = Theme::dark();
        theme.background = Rgb::hex(background);
        theme.foreground = Rgb::hex(foreground);
        theme.is_dark = theme.background.contrast(Rgb::hex(0x00ff_ffff))
            > theme.background.contrast(Rgb::hex(0));
        theme.chrome = theme.background;
        themes.push(theme.interface());
    }
    themes
}

#[test]
fn the_accent_is_seen_on_every_bar() {
    for theme in themes() {
        let colour = theme.accent();
        // What is not text needs three to one.
        assert!(
            colour.contrast(theme.chrome) >= 3.0,
            "{:06x} on {:06x}",
            colour.value(),
            theme.chrome.value()
        );
    }
}

#[test]
fn the_accent_is_a_teal_of_the_logo_where_it_can_be_seen() {
    assert_eq!(Theme::dark().accent(), Rgb::hex(0x0036_d4bc));
    assert_eq!(Theme::light().accent(), Rgb::hex(0x0004_7781));
}

#[test]
fn quiet_text_stays_readable() {
    for theme in themes() {
        let muted = theme.muted();
        let wanted = theme.foreground.contrast(theme.chrome).min(4.5);
        assert!(
            muted.contrast(theme.chrome) >= wanted,
            "{:06x} on {:06x}",
            muted.value(),
            theme.chrome.value()
        );
    }
    let dark = Theme::dark();
    assert_ne!(dark.muted(), dark.foreground);
}

#[test]
fn the_tabs_in_sight_hold_the_one_shown_and_move_as_little_as_they_can() {
    // (tabs, shown, how many fit, first in sight before) and the first after.
    for ((count, shown, fit, before), first) in [
        // All fit: the first is in sight.
        ((3, 2, 5, 2), 0),
        ((5, 4, 5, 1), 0),
        // The one shown is already in sight: nothing moves.
        ((9, 4, 3, 3), 3),
        ((9, 3, 3, 3), 3),
        ((9, 5, 3, 3), 3),
        // It is after them: it comes last in sight.
        ((9, 8, 3, 0), 6),
        // Before them: first.
        ((9, 1, 3, 4), 1),
        // Tabs were closed: no room is left empty at the end.
        ((5, 4, 3, 7), 2),
        // No room at all still shows one.
        ((4, 2, 0, 0), 2),
        ((0, 0, 3, 0), 0),
    ] {
        assert_eq!(
            tabs::first_in_sight(count, shown, fit, before),
            first,
            "{count} tabs, {shown} shown, {fit} fit, from {before}"
        );
    }
}

#[test]
fn a_tab_of_several_panes_offers_to_synchronize_them() {
    let shortcuts = Shortcuts::new(System::Mac);
    let chord = shortcuts.of(Command::ToggleSync)[0].shown(System::Mac, Language::English);
    for language in Language::ALL {
        let off = bar::sync(language, &shortcuts, 2, false).expect("two panes");
        assert!(!off.on);
        assert_eq!(off.text, language.text(Text::SyncPill));
        let start = language.text(Text::ToggleSync);
        assert_eq!(off.tooltip, format!("{start} ({chord})"));
        let on = bar::sync(language, &shortcuts, 2, true).expect("two panes");
        assert!(on.on);
        let stop = language.text(Text::StopSyncCommand);
        assert_eq!(on.tooltip, format!("{stop} ({chord})"));
    }
}

#[test]
fn a_pane_alone_has_no_button_to_synchronize() {
    let shortcuts = Shortcuts::new(System::Mac);
    assert_eq!(bar::sync(Language::English, &shortcuts, 1, false), None);
    assert_eq!(bar::sync(Language::English, &shortcuts, 0, false), None);
    // What is synchronized can always be stopped.
    assert!(bar::sync(Language::English, &shortcuts, 1, true).is_some());
}
