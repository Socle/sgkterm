// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Logic of the user interface that does not depend on a drawing library.

use std::path::Path;

use sgkterm_core::{
    edition::Edition,
    geometry::CellGrid,
    i18n::{Language, Text},
    settings::{Settings, SettingsError},
    tabs::{self, Tabs},
    theme::Rgb,
};

#[test]
fn opening_a_tab_selects_it() {
    let mut tabs = Tabs::default();
    assert!(tabs.active().is_none());
    tabs.open("a");
    tabs.open("b");
    assert_eq!(tabs.active(), Some(&"b"));
    assert_eq!(tabs.active_index(), 1);
    assert_eq!(tabs.len(), 2);
}

#[test]
fn a_tab_may_open_next_to_the_one_shown() {
    let mut tabs = Tabs::default();
    // Without a tab, it is simply the first.
    tabs.open_next("a");
    assert_eq!(tabs.active(), Some(&"a"));
    tabs.open("c");
    tabs.select(0);
    tabs.open_next("b");
    assert_eq!(tabs.iter().copied().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(tabs.active(), Some(&"b"));
}

#[test]
fn closing_a_tab_selects_a_neighbour() {
    let mut tabs = Tabs::default();
    for name in ["a", "b", "c"] {
        tabs.open(name);
    }
    tabs.select(1);
    assert_eq!(tabs.close(1), Some("b"));
    assert_eq!(tabs.active(), Some(&"c"));
    assert_eq!(tabs.close(1), Some("c"));
    assert_eq!(tabs.active(), Some(&"a"));
    assert_eq!(tabs.close(7), None);
    tabs.close(0);
    assert!(tabs.is_empty());
}

#[test]
fn closing_a_tab_before_the_active_one_keeps_it() {
    let mut tabs = Tabs::default();
    for name in ["a", "b", "c"] {
        tabs.open(name);
    }
    tabs.close(0);
    assert_eq!(tabs.active(), Some(&"c"));
}

#[test]
fn moving_through_tabs_wraps_around() {
    let mut tabs = Tabs::default();
    tabs.next();
    tabs.previous();
    for name in ["a", "b"] {
        tabs.open(name);
    }
    tabs.next();
    assert_eq!(tabs.active(), Some(&"a"));
    tabs.previous();
    assert_eq!(tabs.active(), Some(&"b"));
    tabs.select(9);
    assert_eq!(tabs.active(), Some(&"b"));
    assert_eq!(tabs.iter().count(), 2);
}

#[test]
fn tabs_can_be_changed_where_they_are() {
    let mut tabs = Tabs::default();
    assert!(tabs.active_mut().is_none());
    tabs.open(1);
    tabs.open(2);
    *tabs.active_mut().unwrap() = 20;
    for tab in tabs.iter_mut() {
        *tab += 1;
    }
    assert_eq!(tabs.iter().copied().collect::<Vec<_>>(), [2, 21]);
}

#[test]
fn a_tab_is_moved_and_the_shown_one_stays_shown() {
    let order = |tabs: &Tabs<char>| tabs.iter().collect::<String>();
    let mut tabs = Tabs::default();
    for name in ['a', 'b', 'c', 'd'] {
        tabs.open(name);
    }
    tabs.select(1);
    // The shown one is moved.
    tabs.relocate(1, 3);
    assert_eq!(order(&tabs), "acdb");
    assert_eq!(tabs.active(), Some(&'b'));
    // Another passes over it, either way.
    tabs.relocate(0, 3);
    assert_eq!(order(&tabs), "cdba");
    assert_eq!(tabs.active(), Some(&'b'));
    tabs.relocate(3, 0);
    assert_eq!(order(&tabs), "acdb");
    assert_eq!(tabs.active(), Some(&'b'));
    // Nothing moves from or to where there is no tab.
    tabs.relocate(9, 0);
    tabs.relocate(0, 9);
    tabs.relocate(2, 2);
    assert_eq!(order(&tabs), "acdb");
}

#[test]
fn a_digit_key_gives_a_rank_also_where_digits_need_shift() {
    // The top row of a French keyboard, by what a US one types there.
    let french = |us| match us {
        '1' => Some('&'),
        '2' => Some('é'),
        '9' => Some('ç'),
        '0' => Some('à'),
        _ => None,
    };
    assert_eq!(tabs::rank_of_key("&", french), Some(1));
    assert_eq!(tabs::rank_of_key("é", french), Some(2));
    assert_eq!(tabs::rank_of_key("ç", french), Some(9));
    // With Shift, the digit itself.
    assert_eq!(tabs::rank_of_key("3", french), Some(3));
    for key in ["0", "à", "a", "left", ""] {
        assert_eq!(tabs::rank_of_key(key, french), None, "{key}");
    }
    // Where digits need nothing, only digits count.
    assert_eq!(tabs::rank_of_key("7", |_| None), Some(7));
    assert_eq!(tabs::rank_of_key("&", |_| None), None);
}

#[test]
fn a_position_gives_a_cell_and_its_side() {
    let grid = CellGrid {
        cell_width: 8.0,
        cell_height: 16.0,
        columns: 10,
        rows: 4,
    };
    let point = grid.cell_at(17.0, 33.0);
    assert_eq!((point.column, point.row, point.right_half), (2, 2, false));
    assert!(grid.cell_at(22.0, 0.0).right_half);
}

#[test]
fn a_position_outside_stays_on_the_edge() {
    let grid = CellGrid {
        cell_width: 8.0,
        cell_height: 16.0,
        columns: 10,
        rows: 4,
    };
    let before = grid.cell_at(-5.0, -5.0);
    assert_eq!(
        (before.column, before.row, before.right_half),
        (0, 0, false)
    );
    let after = grid.cell_at(500.0, 500.0);
    assert_eq!((after.column, after.row, after.right_half), (9, 3, true));
}

#[test]
fn an_area_holds_whole_cells() {
    let grid = CellGrid::fitting(805.0, 170.0, 8.0, 16.0);
    assert_eq!((grid.columns, grid.rows), (100, 10));
    let tiny = CellGrid::fitting(1.0, 1.0, 8.0, 16.0);
    assert_eq!((tiny.columns, tiny.rows), (2, 1));
}

/// Contrast ratio of the Web Content Accessibility Guidelines.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn every_shipped_theme_is_readable() {
    for sgkterm_core::themes::NamedTheme { name, theme, .. } in sgkterm_core::themes::builtin() {
        let background = theme.background;
        assert!(contrast(theme.foreground, background) >= 7.0, "{name} text");
        assert!(
            contrast(theme.foreground, theme.selection) >= 4.5,
            "{name} selection"
        );
        assert!(contrast(theme.cursor, background) >= 3.0, "{name} cursor");
        assert!(
            contrast(theme.foreground, theme.chrome) >= 7.0,
            "{name} chrome text"
        );
        // The active tab must stand out from the bar around it.
        assert!(contrast(theme.chrome, background) >= 1.15, "{name} chrome");
        // Black on a dark background and white on a light one are backgrounds first.
        let exempt: [usize; 1] = if theme.is_dark { [0] } else { [15] };
        for (index, colour) in theme.ansi.iter().enumerate() {
            if !exempt.contains(&index) {
                let ratio = contrast(*colour, background);
                assert!(ratio >= 4.5, "{name} colour {index}: {ratio:.2}");
            }
        }
    }
}

#[test]
fn missing_settings_give_the_defaults() {
    let folder = tempfile::tempdir().unwrap();
    let settings = Settings::load(&folder.path().join("settings.toml")).unwrap();
    assert_eq!(settings, Settings::default());
    assert_eq!(settings.history_lines, 3000);
    assert_eq!(settings.language, None);
    assert!(!settings.option_as_meta);
    // Nothing tells of a command's end unless asked.
    assert_eq!(settings.notify_after, Some(30));
}

#[test]
fn the_wait_before_telling_a_command_ended_is_in_seconds_and_never_nothing() {
    let after = |text: &str| Settings::parse(text).unwrap().notify_after;
    assert_eq!(after("notify_after = 30\n"), Some(30));
    // Zero would tell of every command.
    assert_eq!(after("notify_after = 0\n"), None);
    assert_eq!(after("notify_after = 99999999\n"), Some(86_400));
    assert!(Settings::parse("notify_after = -3\n").is_err());
}

#[test]
fn reads_the_settings_file() {
    let settings =
        Settings::parse("history_lines = 500\nlanguage = \"es\"\noption_as_meta = true\n").unwrap();
    assert_eq!(settings.history_lines, 500);
    assert_eq!(settings.language, Some(Language::Spanish));
    assert!(settings.option_as_meta);
}

#[test]
fn history_is_bounded() {
    let settings = Settings::parse("history_lines = 99000000\n").unwrap();
    assert_eq!(settings.history_lines, 100_000);
}

#[test]
fn a_broken_settings_file_is_reported() {
    for text in [
        "history_lines = \"many\"",
        "unknown_setting = 1",
        "language = \"de\"",
    ] {
        assert!(
            matches!(Settings::parse(text), Err(SettingsError::Invalid(_))),
            "{text}"
        );
    }
    let folder = tempfile::tempdir().unwrap();
    // A directory cannot be read as a file.
    let error = Settings::load(folder.path()).unwrap_err();
    assert!(matches!(error, SettingsError::Unreadable(_)));
    assert!(!error.to_string().is_empty());
}

#[test]
fn each_edition_keeps_its_files_apart() {
    let home = Path::new("/home/test");
    let macos = |edition: Edition| edition.config_dir("macos", home, None);
    assert_eq!(
        macos(Edition::Published),
        Path::new("/home/test/Library/Application Support/SGKterm")
    );
    assert_eq!(
        macos(Edition::Trial),
        Path::new("/home/test/Library/Application Support/SGKterm Dev")
    );
    let linux =
        |edition: Edition, xdg: Option<&str>| edition.config_dir("linux", home, xdg.map(Path::new));
    assert_eq!(
        linux(Edition::Published, None),
        Path::new("/home/test/.config/sgkterm")
    );
    assert_eq!(
        linux(Edition::Trial, Some("/xdg")),
        Path::new("/xdg/sgkterm-dev")
    );
    // The specification ignores a relative directory.
    assert_eq!(
        linux(Edition::Published, Some("relative")),
        Path::new("/home/test/.config/sgkterm")
    );
    assert_eq!(Edition::Published.name(), "SGKterm");
    assert_eq!(Edition::Trial.name(), "SGKterm Dev");
}

#[test]
fn picks_the_language_of_the_system() {
    assert_eq!(Language::from_locale("fr-FR"), Language::French);
    assert_eq!(Language::from_locale("es_ES.UTF-8"), Language::Spanish);
    assert_eq!(Language::from_locale("en-GB"), Language::English);
    assert_eq!(Language::from_locale("de-DE"), Language::English);
    assert_eq!(Language::from_locale(""), Language::English);
}

#[test]
fn every_text_exists_in_every_language() {
    for &text in Text::ALL {
        for language in Language::ALL {
            assert!(
                !language.text(text).trim().is_empty(),
                "{language:?} {text:?}"
            );
        }
    }
    assert_eq!(Language::French.text(Text::NewTab), "Nouvel onglet");
}

#[test]
fn the_end_of_a_session_is_told_in_each_language() {
    assert_eq!(
        Language::English.process_ended(Some(1)),
        "Process ended with status 1."
    );
    assert_eq!(Language::French.process_ended(None), "Processus terminé.");
    assert_eq!(
        Language::Spanish.process_ended(Some(0)),
        "El proceso terminó con el estado 0."
    );
}

#[test]
fn small_wheel_movements_add_up_to_lines() {
    let mut wheel = sgkterm_core::geometry::Wheel::default();
    assert_eq!(wheel.lines(10.0, 18.0), 0);
    assert_eq!(wheel.lines(10.0, 18.0), 1);
    assert_eq!(wheel.lines(34.0, 18.0), 2);
    // Turning back starts from nothing.
    assert_eq!(wheel.lines(-10.0, 18.0), 0);
    assert_eq!(wheel.lines(-30.0, 18.0), -2);
}

#[test]
fn a_selection_dragged_beyond_the_screen_scrolls_it_faster_the_further_out() {
    let grid = sgkterm_core::geometry::CellGrid {
        cell_width: 10.0,
        cell_height: 20.0,
        columns: 80,
        rows: 10,
    };
    // Inside, nothing moves.
    assert_eq!(grid.drag_scroll(0.0), 0);
    assert_eq!(grid.drag_scroll(199.0), 0);
    // Above goes into the history, below back to the live screen.
    assert_eq!(grid.drag_scroll(-1.0), 1);
    assert_eq!(grid.drag_scroll(-45.0), 3);
    assert_eq!(grid.drag_scroll(200.0), -1);
    assert_eq!(grid.drag_scroll(245.0), -3);
    // However far, it stays readable.
    assert_eq!(grid.drag_scroll(-10_000.0), 5);
    assert_eq!(grid.drag_scroll(10_000.0), -5);
}
