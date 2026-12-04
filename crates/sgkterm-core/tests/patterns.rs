// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Colouring words in the output of a terminal: the patterns the user keeps in
//! the settings. Only the display changes, never what the program wrote.

use std::time::{Duration, Instant};

use sgkterm_core::{
    patterns::{Colour, Pattern},
    settings::Settings,
    terminal::{Terminal, TerminalSize},
    theme::Theme,
};

fn pattern(text: &str, colour: Colour) -> Pattern {
    Pattern {
        text: text.to_owned(),
        colour,
    }
}

fn terminal(patterns: Vec<Pattern>) -> Terminal {
    let mut terminal = Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark());
    terminal.set_patterns(patterns);
    terminal
}

/// The colour of each run of the first row, with its text.
fn first_row(terminal: &Terminal) -> Vec<(String, sgkterm_core::theme::Rgb)> {
    terminal.screen().rows[0]
        .runs
        .iter()
        .map(|run| (run.text.clone(), run.foreground))
        .collect()
}

#[test]
fn a_word_of_a_pattern_takes_its_colour() {
    let theme = Theme::dark();
    let mut terminal = terminal(vec![pattern("ERROR", Colour::Red)]);
    terminal.advance(b"disk ERROR now");
    assert_eq!(
        first_row(&terminal),
        [
            ("disk ".to_owned(), theme.foreground),
            ("ERROR".to_owned(), theme.ansi[9]),
            (" now".to_owned(), theme.foreground),
        ]
    );
}

#[test]
fn what_is_shown_is_the_text_unchanged() {
    let mut terminal = terminal(vec![pattern("ok", Colour::Green)]);
    terminal.advance(b"ok ok\r\nbook");
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].text(), "ok ok");
    assert_eq!(screen.rows[1].text(), "book");
}

#[test]
fn a_lower_case_pattern_ignores_case_an_upper_case_one_does_not() {
    let theme = Theme::dark();
    let mut terminal = terminal(vec![
        pattern("warn", Colour::Yellow),
        pattern("FAIL", Colour::Red),
    ]);
    terminal.advance(b"WARN fail FAIL");
    let row = first_row(&terminal);
    assert_eq!(row[0], ("WARN".to_owned(), theme.ansi[11]));
    assert_eq!(row[2], ("FAIL".to_owned(), theme.ansi[9]));
    assert_eq!(row[1].1, theme.foreground);
}

#[test]
fn the_first_pattern_wins_where_two_meet() {
    let theme = Theme::dark();
    let mut terminal = terminal(vec![
        pattern("error", Colour::Red),
        pattern("rror", Colour::Blue),
    ]);
    terminal.advance(b"error");
    assert_eq!(first_row(&terminal), [("error".to_owned(), theme.ansi[9])]);
}

#[test]
fn what_the_program_coloured_is_recoloured_only_where_a_pattern_matches() {
    let theme = Theme::dark();
    let mut terminal = terminal(vec![pattern("b", Colour::Cyan)]);
    terminal.advance(b"\x1b[32mabc\x1b[0m");
    let row = first_row(&terminal);
    assert_eq!(row[0], ("a".to_owned(), theme.ansi[2]));
    assert_eq!(row[1], ("b".to_owned(), theme.ansi[14]));
    assert_eq!(row[2], ("c".to_owned(), theme.ansi[2]));
}

#[test]
fn no_pattern_changes_nothing() {
    let theme = Theme::dark();
    let mut terminal = terminal(Vec::new());
    terminal.advance(b"ERROR");
    assert_eq!(
        first_row(&terminal),
        [("ERROR".to_owned(), theme.foreground)]
    );
}

#[test]
fn the_settings_hold_the_patterns() {
    let settings = Settings::parse(
        "[[highlight]]\ntext = \"ERROR\"\ncolour = \"red\"\n\n[[highlight]]\ntext = \"ok\"\ncolour = \"green\"\n",
    )
    .unwrap();
    assert_eq!(
        settings.highlight,
        [pattern("ERROR", Colour::Red), pattern("ok", Colour::Green)]
    );
    assert!(Settings::default().highlight.is_empty());
}

#[test]
fn the_settings_refuse_a_pattern_that_cannot_be_used() {
    let one = |text: &str| format!("[[highlight]]\ntext = {text}\ncolour = \"red\"\n");
    assert!(Settings::parse(&one("\"\"")).is_err());
    assert!(Settings::parse(&one("\"a\\nb\"")).is_err());
    assert!(Settings::parse(&one(&format!("\"{}\"", "x".repeat(129)))).is_err());
    assert!(Settings::parse("[[highlight]]\ntext = \"a\"\ncolour = \"pink\"\n").is_err());
    let many: String = (0..33).map(|n| one(&format!("\"w{n}\""))).collect();
    assert!(Settings::parse(&many).is_err());
    let enough: String = (0..32).map(|n| one(&format!("\"w{n}\""))).collect();
    assert!(Settings::parse(&enough).is_ok());
}

#[test]
fn a_full_screen_with_every_pattern_is_drawn_in_good_time() {
    let patterns: Vec<Pattern> = (0..32)
        .map(|n| pattern(&format!("word{n}"), Colour::Magenta))
        .collect();
    let mut terminal = Terminal::new(TerminalSize::new(200, 60), 1000, Theme::dark());
    terminal.set_patterns(patterns);
    let line = "lorem word3 ipsum word17 dolor sit amet ".repeat(5);
    for _ in 0..60 {
        terminal.advance(format!("{line}\r\n").as_bytes());
    }
    let begun = Instant::now();
    for _ in 0..10 {
        let _ = terminal.screen();
    }
    let each = begun.elapsed() / 10;
    println!("a screen of 200 x 60 with 32 patterns takes {each:?}");
    // Generous for a test build; the figure printed is the one to read.
    assert!(each < Duration::from_millis(250), "{each:?}");
}
