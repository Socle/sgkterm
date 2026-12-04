// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searching a terminal and finding its links.

use sgkterm_core::{
    i18n::Language,
    links::{self, Address},
    search::FindBar,
    terminal::{CellPoint, Found, Step, Terminal, TerminalSize},
    theme::Theme,
};

fn terminal(columns: u16, rows: u16, output: &str) -> Terminal {
    let mut terminal = Terminal::new(TerminalSize::new(columns, rows), 100, Theme::dark());
    terminal.advance(output.replace('\n', "\r\n").as_bytes());
    terminal
}

fn found(rank: usize, total: usize) -> Option<Found> {
    Some(Found { rank, total })
}

/// Thirty numbered lines on a screen of five: most of them are history.
fn history() -> Terminal {
    let lines: Vec<_> = (1..=30)
        .map(|number| {
            let word = if number % 10 == 3 { "Needle" } else { "hay" };
            format!("{word} {number:02}")
        })
        .collect();
    terminal(20, 5, &lines.join("\n"))
}

fn visible(terminal: &Terminal) -> Vec<String> {
    terminal
        .screen()
        .rows
        .iter()
        .map(|row| row.text())
        .collect()
}

#[test]
fn the_newest_occurrence_comes_first() {
    let mut terminal = history();
    assert_eq!(terminal.search("needle", Step::Stay), found(1, 3));
    assert_eq!(terminal.selected_text().as_deref(), Some("Needle"));
    // Line 23 is brought into view.
    assert!(visible(&terminal).contains(&"Needle 23".to_owned()));
}

#[test]
fn the_search_goes_up_the_history_and_round() {
    let mut terminal = history();
    terminal.search("needle", Step::Stay);
    assert_eq!(terminal.search("needle", Step::Older), found(2, 3));
    assert!(visible(&terminal).contains(&"Needle 13".to_owned()));
    assert_eq!(terminal.search("needle", Step::Older), found(3, 3));
    assert!(visible(&terminal).contains(&"Needle 03".to_owned()));
    assert_eq!(terminal.search("needle", Step::Older), found(1, 3));
    assert_eq!(terminal.search("needle", Step::Newer), found(3, 3));
    assert_eq!(terminal.search("needle", Step::Newer), found(2, 3));
}

#[test]
fn typing_more_stays_on_the_occurrence() {
    let mut terminal = history();
    terminal.search("n", Step::Stay);
    terminal.search("n", Step::Older);
    assert_eq!(terminal.search("needle 1", Step::Stay), found(1, 1));
    assert_eq!(terminal.selected_text().as_deref(), Some("Needle 1"));
    assert_eq!(terminal.search("needle", Step::Stay), found(2, 3));
}

#[test]
fn an_upper_case_letter_makes_the_case_count() {
    let mut terminal = terminal(20, 5, "Alpha alpha ALPHA");
    assert_eq!(terminal.search("alpha", Step::Stay), found(1, 3));
    assert_eq!(terminal.search("Alpha", Step::Stay), found(1, 1));
}

#[test]
fn what_is_not_there_selects_nothing() {
    let mut terminal = history();
    terminal.search("needle", Step::Stay);
    assert_eq!(terminal.search("thread", Step::Stay), None);
    assert_eq!(terminal.selected_text(), None);
    assert_eq!(terminal.search("", Step::Older), None);
}

#[test]
fn a_wrapped_line_is_searched_whole() {
    let mut terminal = terminal(6, 5, "abcdefghij\nkl");
    assert_eq!(terminal.search("efgh", Step::Stay), found(1, 1));
    assert_eq!(terminal.selected_text().as_deref(), Some("efgh"));
    // Two lines that were not wrapped stay apart.
    assert_eq!(terminal.search("ijkl", Step::Stay), None);
}

#[test]
fn wide_and_composed_characters_are_found() {
    let mut terminal = terminal(20, 3, "a 漢字 cafe\u{301}");
    assert_eq!(terminal.search("漢字", Step::Stay), found(1, 1));
    assert_eq!(terminal.selected_text().as_deref(), Some("漢字"));
    assert_eq!(terminal.search("cafe\u{301}", Step::Stay), found(1, 1));
}

#[test]
fn occurrences_are_marked_until_the_search_ends() {
    let theme = Theme::dark();
    let mut terminal = terminal(20, 3, "one two one");
    terminal.search("one", Step::Stay);
    let marked: Vec<_> = terminal.screen().rows[0]
        .backgrounds
        .iter()
        .map(|fill| (fill.column, fill.width, fill.colour))
        .collect();
    assert_eq!(marked, [(0, 3, theme.ansi[3]), (8, 3, theme.selection)]);
    terminal.end_search();
    let marked: Vec<_> = terminal.screen().rows[0]
        .backgrounds
        .iter()
        .map(|fill| (fill.column, fill.colour))
        .collect();
    // The last one stays selected, to be copied.
    assert_eq!(marked, [(8, theme.selection)]);
}

fn open(address: &str) -> Address {
    Address {
        shown: address.to_owned(),
        openable: true,
    }
}

fn address_at(terminal: &Terminal, column: u16, row: u16) -> Option<Address> {
    terminal.link_at(CellPoint::left(column, row))
}

#[test]
fn addresses_in_the_text_are_links() {
    let terminal = terminal(
        60,
        4,
        "see https://example.org/a?b=1#c now\nmailto:a@example.org",
    );
    let link = open("https://example.org/a?b=1#c");
    assert_eq!(address_at(&terminal, 4, 0), Some(link.clone()));
    assert_eq!(address_at(&terminal, 30, 0), Some(link));
    assert_eq!(address_at(&terminal, 3, 0), None);
    assert_eq!(address_at(&terminal, 31, 0), None);
    assert_eq!(
        address_at(&terminal, 0, 1),
        Some(open("mailto:a@example.org"))
    );
}

#[test]
fn punctuation_around_an_address_is_not_part_of_it() {
    for (text, address) in [
        ("(http://example.org/x).", "http://example.org/x"),
        ("<https://example.org/>", "https://example.org/"),
        ("\"https://example.org\",", "https://example.org"),
        ("'https://example.org';", "https://example.org"),
        ("https://example.org/a_(b)", "https://example.org/a_(b)"),
        ("[https://example.org/[1]]!", "https://example.org/[1]"),
        ("HTTPS://Example.org│", "HTTPS://Example.org"),
        ("url=http://[::1]:80/", "http://[::1]:80/"),
    ] {
        let found = links::detect(&text.chars().collect::<Vec<_>>());
        assert_eq!(found.len(), 1, "{text}");
        let seen: String = text.chars().collect::<Vec<_>>()[found[0].clone()]
            .iter()
            .collect();
        assert_eq!(seen, address, "{text}");
    }
}

#[test]
fn only_web_and_mail_addresses_are_detected() {
    for text in [
        "file:///etc/passwd",
        "ssh://host",
        "javascript:alert(1)",
        "xhttp://example.org",
        "https://",
        "mailto:",
        "http:/example.org",
        "https:// example.org",
    ] {
        let found = links::detect(&text.chars().collect::<Vec<_>>());
        assert!(found.is_empty(), "{text}");
    }
}

#[test]
fn a_wrapped_address_is_one_link() {
    let terminal = terminal(10, 4, "https://example.org/long");
    let link = open("https://example.org/long");
    for (column, row) in [(0, 0), (9, 0), (0, 1), (3, 2)] {
        assert_eq!(address_at(&terminal, column, row), Some(link.clone()));
    }
    assert_eq!(address_at(&terminal, 4, 2), None);
}

#[test]
fn a_link_set_by_the_program_shows_where_it_really_goes() {
    let text = "\x1b]8;;https://elsewhere.example/\x1b\\https://trusted.example\x1b]8;;\x1b\\ end";
    let terminal = terminal(60, 3, text);
    assert_eq!(
        address_at(&terminal, 5, 0),
        Some(open("https://elsewhere.example/"))
    );
    assert_eq!(address_at(&terminal, 25, 0), None);
}

#[test]
fn other_kinds_of_links_are_shown_but_not_opened() {
    for address in [
        "file:///Applications/Calculator.app",
        "ssh://host",
        "javascript:alert(1)",
        "https:evil",
        "http:///path",
        "mailto:",
        "example.org",
    ] {
        let text = format!("\x1b]8;;{address}\x07click\x1b]8;;\x07");
        let terminal = terminal(60, 3, &text);
        assert_eq!(
            address_at(&terminal, 0, 0),
            Some(Address {
                shown: address.to_owned(),
                openable: false,
            }),
            "{address}"
        );
    }
}

#[test]
fn nothing_of_an_address_is_hidden_from_the_eye() {
    // A Cyrillic letter that looks Latin, a right-to-left override and a space.
    let address = links::address("https://\u{430}pple.example/\u{202e}fdp. x");
    assert_eq!(
        address,
        open("https://%D0%B0pple.example/%E2%80%AEfdp.%20x")
    );
}

#[test]
fn the_hovered_link_is_underlined() {
    let mut terminal = terminal(40, 3, "go to https://example.org now");
    let underlined = |terminal: &Terminal| -> String {
        terminal.screen().rows[0]
            .runs
            .iter()
            .filter(|run| run.underline)
            .map(|run| run.text.clone())
            .collect()
    };
    terminal.hover(Some(CellPoint::left(10, 0)));
    assert_eq!(underlined(&terminal), "https://example.org");
    assert_eq!(terminal.hovered_link(), Some(open("https://example.org")));
    terminal.hover(Some(CellPoint::left(0, 0)));
    assert_eq!(underlined(&terminal), "");
    assert_eq!(terminal.hovered_link(), None);
    terminal.hover(None);
    assert_eq!(underlined(&terminal), "");
}

#[test]
fn the_find_bar_says_where_it_is() {
    let mut terminal = history();
    let mut bar = FindBar::default();
    bar.run(&mut terminal, Step::Stay);
    assert_eq!(bar.outcome(Language::English), None);
    bar.field.insert("needle");
    bar.run(&mut terminal, Step::Stay);
    assert_eq!(bar.outcome(Language::English).as_deref(), Some("1/3"));
    bar.run(&mut terminal, Step::Older);
    assert_eq!(bar.outcome(Language::English).as_deref(), Some("2/3"));
    bar.field.insert(" 99");
    bar.run(&mut terminal, Step::Stay);
    for (language, nothing) in [
        (Language::English, "No result"),
        (Language::French, "Aucun résultat"),
        (Language::Spanish, "Sin resultados"),
    ] {
        assert_eq!(bar.outcome(language).as_deref(), Some(nothing));
    }
}

#[test]
fn an_endless_address_is_left_alone() {
    let text = format!("https://example.org/{}", "a".repeat(5000));
    let found = links::detect(&text.chars().collect::<Vec<_>>());
    assert!(found.is_empty());
}

#[test]
fn an_account_before_the_server_could_hide_it() {
    for (written, shown) in [
        (
            "https://trusted.example@evil.example/",
            "https://trusted.example@evil.example/",
        ),
        (
            "https://trusted.example\\@evil.example/",
            "https://trusted.example%5C@evil.example/",
        ),
    ] {
        let address = links::address(written);
        assert_eq!((address.shown.as_str(), address.openable), (shown, false));
    }
    assert!(links::address("https://example.org/@someone").openable);
    assert!(links::address("https://example.org?mail=a@b").openable);
}

#[test]
fn a_server_name_longer_than_any_is_refused() {
    let name = "a.".repeat(140);
    assert!(!links::address(&format!("https://{name}example/")).openable);
}

#[test]
fn a_long_address_is_cut_after_the_server() {
    let long = links::address(&format!("https://example.org/{}", "a".repeat(900)));
    let brief = long.brief();
    assert_eq!(brief.chars().count(), 401);
    assert!(brief.starts_with("https://example.org/aaa"));
    assert!(brief.ends_with('…'));
    assert_eq!(
        links::address("https://example.org").brief(),
        "https://example.org"
    );
}

#[test]
fn case_does_not_count_for_any_letter_unless_an_upper_case_one_is_typed() {
    let mut terminal = terminal(40, 4, "ÉTÉ été Ete");
    assert_eq!(terminal.search("été", Step::Stay), found(1, 2));
    assert_eq!(terminal.search("Été", Step::Stay), None);
    assert_eq!(terminal.search("ete", Step::Stay), found(1, 1));
    // Overlapping occurrences count once.
    terminal.end_search();
    let mut terminal = self::terminal(40, 4, "aaaaa");
    assert_eq!(terminal.search("aa", Step::Stay), found(1, 2));
}
