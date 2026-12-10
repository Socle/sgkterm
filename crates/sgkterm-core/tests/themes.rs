// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The themes the user can choose, shipped or imported.

use std::{fs, path::Path};

use sgkterm_core::{
    theme::{Rgb, Theme},
    themes::{Choice, Library, Picker, Slot, ThemeError, builtin, parse_itermcolors},
};

fn component(value: u8) -> f64 {
    f64::from(value) / 255.0
}

fn entry(name: &str, colour: u32) -> String {
    let Rgb { r, g, b } = Rgb::hex(colour);
    format!(
        "<key>{name}</key><dict>\
         <key>Alpha Component</key><real>1</real>\
         <key>Blue Component</key><real>{}</real>\
         <key>Color Space</key><string>sRGB</string>\
         <key>Green Component</key><real>{}</real>\
         <key>Red Component</key><real>{}</real></dict>",
        component(b),
        component(g),
        component(r),
    )
}

fn file(entries: &[String]) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\
         <plist version=\"1.0\"><dict>{}</dict></plist>",
        entries.concat()
    )
    .into_bytes()
}

/// An invented theme: background, foreground and the sixteen colours.
fn minimal(background: u32, foreground: u32, suffix: &str) -> Vec<String> {
    let mut entries: Vec<String> = (0..16)
        .map(|index| {
            entry(
                &format!("Ansi {index} Color{suffix}"),
                0x0010_0000 * index + 7,
            )
        })
        .collect();
    entries.push(entry(&format!("Background Color{suffix}"), background));
    entries.push(entry(&format!("Foreground Color{suffix}"), foreground));
    entries
}

fn night() -> Vec<u8> {
    file(&minimal(0x0010_1418, 0x00d0_d8e0, ""))
}

#[test]
fn reads_the_colours_of_a_theme_file() {
    let mut entries = minimal(0x0010_1418, 0x00d0_d8e0, "");
    entries.push(entry("Cursor Color", 0x00ff_8800));
    entries.push(entry("Selection Color", 0x0033_4455));
    entries.push(entry("Bold Color", 0x0012_3456));
    let theme = parse_itermcolors(&file(&entries)).unwrap();
    assert_eq!(theme.background, Rgb::hex(0x0010_1418));
    assert_eq!(theme.foreground, Rgb::hex(0x00d0_d8e0));
    assert_eq!(theme.cursor, Rgb::hex(0x00ff_8800));
    assert_eq!(theme.selection, Rgb::hex(0x0033_4455));
    assert_eq!(theme.ansi[0], Rgb::hex(7));
    assert_eq!(theme.ansi[15], Rgb::hex(0x00f0_0007));
    assert!(theme.is_dark);
}

#[test]
fn a_file_without_cursor_nor_selection_gets_them_from_its_text() {
    let theme = parse_itermcolors(&file(&minimal(0x00ff_ffff, 0x0000_0000, ""))).unwrap();
    assert!(!theme.is_dark);
    assert_eq!(theme.cursor, theme.foreground);
    assert_ne!(theme.selection, theme.background);
    assert_ne!(theme.chrome, theme.background);
}

#[test]
fn a_file_with_two_appearances_gives_the_dark_one() {
    let mut entries = minimal(0x0000_0000, 0x00ff_ffff, " (Dark)");
    entries.extend(minimal(0x00ff_ffff, 0x0000_0000, " (Light)"));
    let theme = parse_itermcolors(&file(&entries)).unwrap();
    assert_eq!(theme.background, Rgb::hex(0));
}

#[test]
fn components_beyond_their_range_are_brought_back() {
    let mut entries = minimal(0, 0x00ff_ffff, "");
    entries.push(
        "<key>Cursor Color</key><dict><key>Red Component</key><real>7.5</real>\
         <key>Green Component</key><real>-1</real>\
         <key>Blue Component</key><integer>1</integer></dict>"
            .to_owned(),
    );
    let theme = parse_itermcolors(&file(&entries)).unwrap();
    assert_eq!(theme.cursor, Rgb::new(255, 0, 255));
}

#[test]
fn refuses_what_is_not_a_theme() {
    assert!(matches!(
        parse_itermcolors(b"not a property list"),
        Err(ThemeError::Malformed)
    ));
    assert!(matches!(
        parse_itermcolors(b"<plist version=\"1.0\"><array/></plist>"),
        Err(ThemeError::Malformed)
    ));
    let mut entries = minimal(0, 0x00ff_ffff, "");
    entries.remove(5);
    assert_eq!(
        parse_itermcolors(&file(&entries)),
        Err(ThemeError::Missing("Ansi 5 Color".to_owned()))
    );
    assert_eq!(
        parse_itermcolors(&vec![b' '; 300_000]),
        Err(ThemeError::TooLarge)
    );
}

#[test]
fn ships_dark_and_light_themes() {
    let themes = builtin();
    assert_eq!(themes[0].name, "SGKterm Dark");
    assert_eq!(themes[0].theme, Theme::dark());
    assert!(themes.iter().any(|t| t.theme == Theme::light()));
    assert!(themes.iter().filter(|t| t.theme.is_dark).count() >= 3);
    assert!(themes.iter().filter(|t| !t.theme.is_dark).count() >= 3);
    let mut names: Vec<_> = themes.iter().map(|t| &t.name).collect();
    names.dedup();
    assert_eq!(names.len(), themes.len());
    assert!(themes.iter().all(|t| !t.imported && t.theme.is_legible()));
}

#[test]
fn an_unreadable_theme_does_not_hide_the_dialogs() {
    let faint = parse_itermcolors(&file(&minimal(0x0010_1010, 0x0018_1818, ""))).unwrap();
    assert!(!faint.is_legible());
    assert_eq!(faint.interface(), Theme::dark());
    let pale = parse_itermcolors(&file(&minimal(0x00ff_ffff, 0x00f4_f4f4, ""))).unwrap();
    assert_eq!(pale.interface(), Theme::light());
    assert_eq!(Theme::light().interface(), Theme::light());
}

fn source(folder: &Path, name: &str, content: &[u8]) -> std::path::PathBuf {
    let path = folder.join(name);
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn an_imported_theme_is_kept_with_the_others() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    assert_eq!(library.themes(), builtin());
    let path = source(home.path(), "Night Sky.itermcolors", &night());

    assert_eq!(library.import(&path).unwrap(), "Night Sky");
    let added = library.themes().last().unwrap();
    assert!(added.imported && added.name == "Night Sky");
    assert_eq!(library.theme("Night Sky"), Some(added.theme));
    // It is a copy: the original may go.
    fs::remove_file(path).unwrap();
    assert_eq!(Library::load(&kept).themes(), library.themes());
}

#[test]
fn an_import_never_replaces_a_theme() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    let path = source(home.path(), "SGKterm Dark.itermcolors", &night());
    assert_eq!(library.import(&path).unwrap(), "SGKterm Dark (2)");
    assert_eq!(library.import(&path).unwrap(), "SGKterm Dark (3)");
    assert_eq!(library.theme("SGKterm Dark"), Some(Theme::dark()));
    assert_eq!(Library::load(&kept).themes().len(), builtin().len() + 2);
}

#[test]
fn a_refused_import_leaves_nothing_behind() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    let path = source(home.path(), "broken.itermcolors", b"nothing");
    assert_eq!(library.import(&path), Err(ThemeError::Malformed));
    assert!(matches!(
        library.import(&home.path().join("absent.itermcolors")),
        Err(ThemeError::Unreadable(_))
    ));
    assert_eq!(library.themes(), builtin());
    assert!(!kept.exists());
}

#[test]
fn broken_kept_files_are_reported_and_others_ignored() {
    let home = tempfile::tempdir().unwrap();
    source(home.path(), "good.itermcolors", &night());
    source(home.path(), "bad.itermcolors", b"nothing");
    source(home.path(), "notes.txt", b"not a theme");
    source(home.path(), ".hidden.itermcolors", &night());
    let library = Library::load(home.path());
    let imported: Vec<_> = library
        .themes()
        .iter()
        .filter(|t| t.imported)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(imported, ["good"]);
    assert_eq!(
        library.problems(),
        [("bad.itermcolors".to_owned(), ThemeError::Malformed)]
    );
}

#[test]
fn the_choice_is_remembered() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("sgkterm/themes.toml");
    let mut choice = Choice::load(&path);
    assert_eq!(choice, Choice::default());
    assert_eq!(
        (choice.light.as_str(), choice.dark.as_str()),
        ("SGKterm Light", "SGKterm Dark")
    );
    choice.follow_system = true;
    choice.theme = "SGKterm Paper".to_owned();
    choice.dark = "SGKterm Black \"quoted\"".to_owned();
    choice.save(&path).unwrap();
    assert_eq!(Choice::load(&path), choice);
    fs::write(&path, "broken =").unwrap();
    assert_eq!(Choice::load(&path), Choice::default());
}

/// A choice following the appearance of the system.
fn following() -> Choice {
    Choice {
        follow_system: true,
        ..Choice::default()
    }
}

#[test]
fn one_theme_serves_both_appearances_by_default() {
    let library = Library::load(Path::new("/nonexistent"));
    let choice = Choice {
        theme: "SGKterm Paper".to_owned(),
        ..Choice::default()
    };
    assert!(!choice.follow_system);
    assert_eq!(Choice::default().theme, "SGKterm Dark");
    for dark in [false, true] {
        assert_eq!(
            Some(choice.theme(&library, dark)),
            library.theme("SGKterm Paper")
        );
    }
}

#[test]
fn each_appearance_has_its_theme_when_following_the_system() {
    let library = Library::load(Path::new("/nonexistent"));
    let choice = Choice {
        light: "SGKterm Paper".to_owned(),
        dark: "SGKterm Black".to_owned(),
        ..following()
    };
    assert_eq!(
        Some(choice.theme(&library, false)),
        library.theme("SGKterm Paper")
    );
    assert_eq!(
        Some(choice.theme(&library, true)),
        library.theme("SGKterm Black")
    );
}

#[test]
fn a_theme_that_is_gone_gives_way_to_a_default_one() {
    let library = Library::load(Path::new("/nonexistent"));
    let lost = |follow_system| Choice {
        follow_system,
        theme: "gone".to_owned(),
        light: "gone".to_owned(),
        dark: "gone".to_owned(),
    };
    assert_eq!(lost(false).theme(&library, false), Theme::dark());
    assert_eq!(lost(true).theme(&library, true), Theme::dark());
    assert_eq!(lost(true).theme(&library, false), Theme::light());
}

#[test]
fn a_choice_saved_before_the_option_keeps_its_themes() {
    let home = tempfile::tempdir().unwrap();
    let path = source(
        home.path(),
        "themes.toml",
        b"light = \"SGKterm Paper\"\ndark = \"SGKterm Black\"\n",
    );
    let choice = Choice::load(&path);
    assert!(!choice.follow_system);
    assert_eq!(
        (choice.light.as_str(), choice.dark.as_str()),
        ("SGKterm Paper", "SGKterm Black")
    );
}

#[test]
fn the_picker_chooses_one_theme_for_every_appearance() {
    let library = Library::load(Path::new("/nonexistent"));
    for system in [Slot::Light, Slot::Dark] {
        let mut picker = Picker::new(Choice::default(), system);
        assert!(!picker.follows());
        assert_eq!(picker.slot(), Slot::Always);
        assert_eq!(picker.selected(&library), 0);
        picker.next(&library);
        // There is no other appearance to switch to.
        picker.switch(Slot::Light);
        assert_eq!(picker.slot(), Slot::Always);
        assert_eq!(picker.preview(&library), library.themes()[1].theme);
        assert_eq!(picker.choice().theme, "SGKterm Midnight");
        assert_eq!(picker.choice().dark, "SGKterm Dark");
    }
}

#[test]
fn following_the_system_starts_from_what_it_shows() {
    let library = Library::load(Path::new("/nonexistent"));
    let mut picker = Picker::new(Choice::default(), Slot::Light);
    picker.toggle_follow();
    assert!(picker.follows());
    assert_eq!(picker.slot(), Slot::Light);
    assert_eq!(picker.preview(&library), Theme::light());
    picker.toggle_follow();
    assert_eq!(picker.slot(), Slot::Always);
    assert_eq!(picker.preview(&library), Theme::dark());
}

#[test]
fn the_picker_changes_one_appearance_at_a_time() {
    let library = Library::load(Path::new("/nonexistent"));
    let count = library.themes().len();
    let mut picker = Picker::new(following(), Slot::Dark);
    assert_eq!(picker.selected(&library), 0);
    picker.next(&library);
    assert_eq!(picker.selected(&library), 1);
    assert_eq!(picker.preview(&library), library.themes()[1].theme);
    picker.previous(&library);
    picker.previous(&library);
    assert_eq!(picker.selected(&library), count - 1);

    picker.switch(Slot::Light);
    assert_eq!(picker.preview(&library), Theme::light());
    picker.select(0, &library);
    picker.select(99, &library);
    let choice = picker.choice();
    assert_eq!(choice.light, "SGKterm Dark");
    assert_eq!(choice.dark, library.themes()[count - 1].name);
    assert_eq!(picker.slot(), Slot::Light);
}

#[test]
fn the_appearances_are_named_after_the_system() {
    use sgkterm_core::i18n::Language;

    for language in Language::ALL {
        for (os, name) in [("macos", "macOS"), ("linux", "")] {
            let follow = language.follow_system(os);
            let light = language.when_system(os, false);
            let dark = language.when_system(os, true);
            assert!(light != dark);
            for text in [follow, light, dark] {
                assert!(text.contains(name), "{text}");
                assert_eq!(text.contains("macOS"), os == "macos", "{text}");
            }
        }
    }
    assert_eq!(
        Language::French.follow_system("macos"),
        "Suivre l’apparence de macOS"
    );
}

#[test]
fn a_refused_file_is_explained_in_every_language() {
    use sgkterm_core::i18n::Language;

    let errors = [
        ThemeError::Unreadable("denied".to_owned()),
        ThemeError::TooLarge,
        ThemeError::Malformed,
        ThemeError::Missing("Ansi 5 Color".to_owned()),
    ];
    for error in errors {
        for language in Language::ALL {
            let message = language.theme_error("night\u{1b}.itermcolors", &error);
            assert!(message.contains("night.itermcolors"), "{message}");
        }
    }
}

/// A library holding one imported theme, `Night`.
fn with_night(home: &Path) -> Library {
    let mut library = Library::load(&home.join("themes"));
    let path = source(home, "Night.itermcolors", &night());
    library.import(&path).unwrap();
    library
}

#[test]
fn an_imported_theme_can_be_removed_with_its_file() {
    let home = tempfile::tempdir().unwrap();
    let mut library = with_night(home.path());
    library.remove("Night").unwrap();
    assert_eq!(library.themes(), builtin());
    assert_eq!(
        Library::load(&home.path().join("themes")).themes(),
        builtin()
    );
    // The file the user imported it from is theirs.
    assert!(home.path().join("Night.itermcolors").exists());
}

#[test]
fn a_theme_renamed_on_loading_removes_its_own_file() {
    let home = tempfile::tempdir().unwrap();
    let kept = source(home.path(), "SGKterm Dark.itermcolors", &night());
    let mut library = Library::load(home.path());
    library.remove("SGKterm Dark (2)").unwrap();
    assert!(!kept.exists());
    assert_eq!(library.themes(), builtin());
}

#[test]
fn a_file_already_gone_is_not_a_failure() {
    let home = tempfile::tempdir().unwrap();
    let mut library = with_night(home.path());
    fs::remove_file(home.path().join("themes/Night.itermcolors")).unwrap();
    library.remove("Night").unwrap();
    assert_eq!(library.themes(), builtin());
}

#[test]
fn a_theme_that_cannot_be_removed_stays() {
    let home = tempfile::tempdir().unwrap();
    let mut library = with_night(home.path());
    let file = home.path().join("themes/Night.itermcolors");
    // A directory cannot be removed as a file.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(matches!(
        library.remove("Night"),
        Err(ThemeError::Unreadable(_))
    ));
    assert!(library.theme("Night").is_some());
}

#[test]
fn shipped_themes_cannot_be_removed() {
    let home = tempfile::tempdir().unwrap();
    let mut library = Library::load(home.path());
    for name in ["SGKterm Dark", "unknown"] {
        library.remove(name).unwrap();
    }
    assert_eq!(library.themes(), builtin());
}

#[test]
fn a_removed_theme_leaves_the_choice() {
    let mut choice = Choice {
        follow_system: true,
        theme: "Night".to_owned(),
        light: "Night".to_owned(),
        dark: "Night".to_owned(),
    };
    choice.forget("Night");
    assert_eq!(choice, following());
    choice.dark = "SGKterm Black".to_owned();
    choice.forget("Night");
    assert_eq!(choice.dark, "SGKterm Black");
}

#[test]
fn removing_takes_two_requests() {
    let home = tempfile::tempdir().unwrap();
    let mut library = with_night(home.path());
    let mut picker = Picker::new(following(), Slot::Dark);
    // The selected theme is a shipped one.
    assert!(!picker.removable(&library));
    assert_eq!(picker.request_removal(&library), None);
    assert!(!picker.removal_armed());

    picker.select(library.themes().len() - 1, &library);
    assert!(picker.removable(&library));
    assert_eq!(picker.request_removal(&library), None);
    assert!(picker.removal_armed());
    let name = picker.request_removal(&library).unwrap();
    assert_eq!(name, "Night");
    assert!(!picker.removal_armed());

    library.remove(&name).unwrap();
    picker.forget(&name);
    assert_eq!(picker.preview(&library), Theme::dark());
}

#[test]
fn moving_on_withdraws_a_removal() {
    let home = tempfile::tempdir().unwrap();
    let library = with_night(home.path());
    let night = library.themes().len() - 1;
    let mut picker = Picker::new(following(), Slot::Dark);
    picker.select(night, &library);
    let moves: [fn(&mut Picker, &Library); 4] = [
        |picker, library| picker.next(library),
        |picker, library| picker.previous(library),
        |picker, _| picker.switch(Slot::Light),
        |picker, _| picker.withdraw_removal(),
    ];
    for step in moves {
        picker.switch(Slot::Dark);
        picker.select(night, &library);
        picker.request_removal(&library);
        assert!(picker.removal_armed());
        step(&mut picker, &library);
        assert!(!picker.removal_armed());
    }
}

#[test]
fn every_warning_colour_reads_well_and_stands_out_on_every_theme() {
    use sgkterm_core::{inventory::AlertColour, theme::alert_colours};

    let colours = [
        AlertColour::Red,
        AlertColour::Orange,
        AlertColour::Yellow,
        AlertColour::Green,
        AlertColour::Blue,
        AlertColour::Violet,
    ];
    assert_eq!(alert_colours(AlertColour::Off), None);
    let mut backgrounds = Vec::new();
    for colour in colours {
        let (background, text) = alert_colours(colour).unwrap();
        assert!(text.contrast(background) >= 4.5, "text on {colour:?}");
        for theme in sgkterm_core::themes::builtin() {
            // What the Web Content Accessibility Guidelines ask of a shape.
            for around in [theme.theme.background, theme.theme.chrome] {
                let seen = background.contrast(around);
                assert!(seen >= 2.4, "{colour:?} on {}: {seen}", theme.name);
            }
            let seen = background.contrast(theme.theme.background);
            assert!(seen >= 3.0, "{colour:?} on {}: {seen}", theme.name);
        }
        assert!(!backgrounds.contains(&background), "{colour:?}");
        backgrounds.push(background);
    }
}

#[test]
fn outlines_are_quiet_and_the_one_with_the_keyboard_is_seen() {
    for theme in sgkterm_core::themes::builtin() {
        let colours = theme.theme;
        let (border, ring) = (colours.border(), colours.focus_ring());
        // What the Web Content Accessibility Guidelines ask of a focus.
        let seen = ring.contrast(colours.background);
        assert!(seen >= 3.0, "{}: {seen}", theme.name);
        assert!(border.contrast(colours.background) < seen, "{}", theme.name);
        // Neutral: a mix of the background and the text, never an accent.
        assert_ne!(ring, colours.ansi[4], "{}", theme.name);
    }
}

#[test]
fn the_colours_of_commands_can_be_read_on_every_theme() {
    use sgkterm_core::highlight::Token;
    let tokens = [
        Token::Plain,
        Token::Command,
        Token::Option,
        Token::Text,
        Token::Variable,
        Token::Comment,
    ];
    for named in builtin() {
        let theme = named.theme.interface();
        for token in tokens {
            let colour = theme.syntax(token);
            let read = colour.contrast(theme.chrome) >= 4.5;
            assert!(
                read || colour == theme.foreground,
                "{} {token:?}",
                named.name
            );
        }
    }
    // A theme whose colours would not be seen: they move towards the text.
    let mut pale = sgkterm_core::theme::Theme::light();
    pale.ansi = [pale.chrome; 16];
    for token in tokens {
        assert!(pale.syntax(token).contrast(pale.chrome) >= 4.5, "{token:?}");
    }
}

/// A colour written in a colour space of its own, in components between 0 and 1.
fn spaced(name: &str, space: Option<&str>, r: f64, g: f64, b: f64) -> String {
    let space = space.map_or(String::new(), |space| {
        format!("<key>Color Space</key><string>{space}</string>")
    });
    format!(
        "<key>{name}</key><dict><key>Alpha Component</key><real>1</real>\
         <key>Blue Component</key><real>{b}</real>{space}\
         <key>Green Component</key><real>{g}</real>\
         <key>Red Component</key><real>{r}</real></dict>"
    )
}

fn in_space(space: Option<&str>) -> Vec<u8> {
    let mut entries: Vec<String> = (0..16)
        .map(|index| spaced(&format!("Ansi {index} Color"), space, 0.778, 0.207, 0.11))
        .collect();
    entries.push(spaced("Background Color", space, 0.0, 0.0, 0.0));
    entries.push(spaced("Foreground Color", space, 0.781, 0.781, 0.781));
    entries.push(spaced("Selection Color", space, 0.5, 0.5, 0.5));
    file(&entries)
}

#[test]
fn a_display_p3_colour_is_brought_to_srgb_as_iterm_shows_it() {
    let theme = parse_itermcolors(&in_space(Some("P3"))).unwrap();
    // Black and white stay, a grey stays a grey, and what is out of the gamut of
    // sRGB is brought to its edge.
    assert_eq!(theme.background, Rgb::new(0, 0, 0));
    assert_eq!(theme.foreground, Rgb::new(199, 199, 199));
    assert_eq!(theme.selection, Rgb::new(128, 128, 128));
    assert_eq!(theme.ansi[1], Rgb::new(216, 30, 0));
    let red = Rgb::new(255, 0, 0);
    let mut entries: Vec<String> = (1..16)
        .map(|index| spaced(&format!("Ansi {index} Color"), Some("P3"), 0.0, 0.0, 0.0))
        .collect();
    entries.push(spaced("Ansi 0 Color", Some("P3"), 1.0, 0.0, 0.0));
    entries.push(spaced("Background Color", Some("P3"), 0.0, 0.0, 0.0));
    entries.push(spaced("Foreground Color", Some("P3"), 1.0, 1.0, 1.0));
    let theme = parse_itermcolors(&file(&entries)).unwrap();
    assert_eq!(theme.ansi[0], red);
    assert_eq!(theme.foreground, Rgb::new(255, 255, 255));
}

#[test]
fn an_srgb_colour_or_one_without_a_space_is_taken_as_it_is() {
    for space in [Some("sRGB"), None] {
        let theme = parse_itermcolors(&in_space(space)).unwrap();
        assert_eq!(theme.foreground, Rgb::new(199, 199, 199), "{space:?}");
        assert_eq!(theme.ansi[1], Rgb::new(198, 53, 28), "{space:?}");
    }
}

fn imported(library: &mut Library, home: &Path, name: &str) -> String {
    let path = source(home, &format!("{name}.itermcolors"), &night());
    library.import(&path).unwrap()
}

#[test]
fn an_imported_theme_is_renamed_with_its_file_and_its_colours() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    imported(&mut library, home.path(), "Night");
    let theme = library.theme("Night").unwrap();
    assert_eq!(
        library.save("Night", "  Dusk ", theme),
        Ok("Dusk".to_owned())
    );
    assert!(library.theme("Night").is_none());
    assert_eq!(library.theme("Dusk"), Some(theme));
    assert!(!kept.join("Night.itermcolors").exists());
    assert!(kept.join("Dusk.itermcolors").exists());
    // The place in the list is kept, and what was kept is read back.
    let reloaded = Library::load(&kept);
    assert_eq!(reloaded.themes(), library.themes());
    assert!(
        reloaded
            .themes()
            .last()
            .is_some_and(|entry| entry.name == "Dusk")
    );
}

#[test]
fn an_imported_theme_is_edited_in_place_and_read_back_the_same() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    imported(&mut library, home.path(), "Night");
    let mut theme = library.theme("Night").unwrap();
    theme.foreground = Rgb::hex(0x00ab_cdef);
    theme.ansi[3] = Rgb::hex(0x0012_3456);
    theme.cursor = Rgb::hex(0x00ff_0000);
    theme.selection = Rgb::hex(0x0000_8800);
    let name = library.save("Night", "Night", theme).unwrap();
    assert_eq!(name, "Night");
    let edited = library.theme("Night").unwrap();
    assert_eq!(edited.foreground, theme.foreground);
    assert_eq!(edited.ansi[3], theme.ansi[3]);
    assert_eq!(edited.cursor, theme.cursor);
    assert_eq!(edited.selection, theme.selection);
    assert_eq!(Library::load(&kept).theme("Night"), Some(edited));
    // Still one file, and still one theme of that name.
    assert_eq!(Library::load(&kept).themes().len(), builtin().len() + 1);
}

#[test]
fn a_shipped_theme_is_customised_into_a_new_one_and_stays_as_it_is() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    let mut theme = Theme::dark();
    theme.background = Rgb::hex(0x0001_0203);
    let name = library.save("SGKterm Dark", "My dark", theme).unwrap();
    assert_eq!(name, "My dark");
    assert_eq!(library.theme("SGKterm Dark"), Some(Theme::dark()));
    assert_eq!(
        library.theme("My dark").map(|theme| theme.background),
        Some(Rgb::hex(0x0001_0203))
    );
    assert!(library.themes().last().is_some_and(|entry| entry.imported));
    assert_eq!(
        Library::load(&kept).theme("My dark"),
        library.theme("My dark")
    );
}

#[test]
fn a_name_that_cannot_serve_is_refused_and_nothing_changes() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    imported(&mut library, home.path(), "Night");
    imported(&mut library, home.path(), "Dawn");
    let theme = library.theme("Night").unwrap();
    for bad in ["", "   ", "a/b", "..", ".hidden", "a\\b", "x:y"] {
        assert_eq!(
            library.save("Night", bad, theme),
            Err(ThemeError::BadName),
            "{bad:?}"
        );
    }
    let long = "x".repeat(200);
    assert_eq!(
        library.save("Night", &long, theme),
        Err(ThemeError::BadName)
    );
    // A name another theme bears, shipped or not, is not taken over.
    for taken in ["Dawn", "SGKterm Light"] {
        assert_eq!(
            library.save("Night", taken, theme),
            Err(ThemeError::Taken(taken.to_owned()))
        );
    }
    assert!(library.theme("Night").is_some());
    assert_eq!(Library::load(&kept).themes().len(), builtin().len() + 2);
    // A theme that is not there cannot be saved over.
    assert_eq!(
        library.save("Absent", "New", theme),
        Err(ThemeError::NoSuchTheme)
    );
}

#[test]
fn colours_are_typed_as_hexadecimal() {
    use sgkterm_core::themes::parse_hex;

    assert_eq!(parse_hex("#102030"), Some(Rgb::hex(0x0010_2030)));
    assert_eq!(parse_hex(" ABCDEF "), Some(Rgb::hex(0x00ab_cdef)));
    assert_eq!(parse_hex("#fa0"), Some(Rgb::hex(0x00ff_aa00)));
    for bad in ["", "#", "#12345", "#1234567", "#ggg", "red", "#12 34 56"] {
        assert_eq!(parse_hex(bad), None, "{bad:?}");
    }
}

#[test]
fn a_colour_is_chosen_by_hue_saturation_and_value_and_comes_back_the_same() {
    use sgkterm_core::themes::{hsv_to_rgb, rgb_to_hsv};

    assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
    assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), Rgb::new(0, 255, 0));
    assert_eq!(hsv_to_rgb(240.0, 1.0, 1.0), Rgb::new(0, 0, 255));
    assert_eq!(hsv_to_rgb(60.0, 0.0, 1.0), Rgb::new(255, 255, 255));
    assert_eq!(hsv_to_rgb(300.0, 1.0, 0.0), Rgb::new(0, 0, 0));
    assert_eq!(rgb_to_hsv(Rgb::new(0, 0, 255)), (240.0, 1.0, 1.0));
    assert_eq!(rgb_to_hsv(Rgb::new(128, 128, 128)).1, 0.0);
    // Every colour of a regular sampling comes back to itself.
    for r in (0..=255).step_by(15) {
        for g in (0..=255).step_by(15) {
            for b in (0..=255).step_by(15) {
                let colour = Rgb::new(r, g, b);
                let (h, s, v) = rgb_to_hsv(colour);
                assert_eq!(hsv_to_rgb(h, s, v), colour, "{colour:?}");
            }
        }
    }
}

#[test]
fn a_customised_shipped_theme_keeps_its_bar_and_gets_a_free_name() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    let theme = Theme::dark();
    let name = library.free_theme_name("SGKterm Dark custom");
    assert_eq!(name, "SGKterm Dark custom");
    let saved = library.save("SGKterm Dark", &name, theme).unwrap();
    // Unchanged, it is the shipped theme, the bar and all, and so it stays.
    assert_eq!(library.theme(&saved), Some(theme));
    assert_eq!(Library::load(&kept).theme(&saved), Some(theme));
    assert_eq!(
        library.free_theme_name("SGKterm Dark custom"),
        "SGKterm Dark custom (2)"
    );
}

#[test]
fn the_opacity_of_a_theme_is_kept_in_its_file_and_absent_means_opaque() {
    use sgkterm_core::themes::{parse_itermcolors, write_itermcolors};

    let mut theme = Theme::dark();
    assert_eq!(theme.opacity, 100);
    // A file of iTerm says nothing of it: opaque.
    assert_eq!(
        parse_itermcolors(&write_itermcolors(&theme))
            .unwrap()
            .opacity,
        100
    );
    theme.opacity = 65;
    let written = write_itermcolors(&theme);
    assert_eq!(parse_itermcolors(&written).unwrap(), theme);
    // What a file says beyond the bounds is brought back to them.
    let text = String::from_utf8(written).unwrap();
    let too_much = text.replace("<real>0.65</real>", "<real>7</real>");
    assert_eq!(parse_itermcolors(too_much.as_bytes()).unwrap().opacity, 100);
    let too_little = text.replace("<real>0.65</real>", "<real>0.01</real>");
    assert_eq!(
        parse_itermcolors(too_little.as_bytes()).unwrap().opacity,
        10
    );
}

#[test]
fn an_imported_theme_keeps_the_opacity_it_is_saved_with() {
    let home = tempfile::tempdir().unwrap();
    let kept = home.path().join("themes");
    let mut library = Library::load(&kept);
    let mut theme = Theme::dark();
    theme.opacity = 40;
    let saved = library.save("SGKterm Dark", "Glass", theme).unwrap();
    assert_eq!(library.theme(&saved).map(|t| t.opacity), Some(40));
    assert_eq!(
        Library::load(&kept).theme(&saved).map(|t| t.opacity),
        Some(40)
    );
}
