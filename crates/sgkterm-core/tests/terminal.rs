// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What programs write to a terminal and what it shows.

use std::time::{Duration, Instant};

use sgkterm_core::{
    terminal::{
        CellPoint, Resizing, SETTLED, SelectionKind, Terminal, TerminalEvent, TerminalSize,
    },
    theme::{Rgb, Theme},
};

fn size(columns: u16, rows: u16) -> TerminalSize {
    TerminalSize::new(columns, rows)
}

fn terminal(columns: u16, rows: u16) -> Terminal {
    Terminal::new(size(columns, rows), 3000, Theme::dark())
}

/// Text of the visible rows, without trailing blanks.
fn visible(terminal: &Terminal) -> Vec<String> {
    terminal
        .screen()
        .rows
        .iter()
        .map(|row| row.text().trim_end().to_owned())
        .collect()
}

#[test]
fn shows_what_the_program_writes() {
    let mut terminal = terminal(20, 3);
    terminal.advance(b"hello\r\nworld");
    assert_eq!(visible(&terminal), ["hello", "world", ""]);
}

#[test]
fn the_cursor_follows_the_text() {
    let mut terminal = terminal(20, 3);
    terminal.advance(b"ab\r\ncde");
    let cursor = terminal.screen().cursor.expect("a visible cursor");
    assert_eq!((cursor.column, cursor.row), (3, 1));
}

#[test]
fn a_hidden_cursor_is_not_drawn() {
    let mut terminal = terminal(20, 3);
    terminal.advance(b"\x1b[?25l");
    assert!(terminal.screen().cursor.is_none());
}

#[test]
fn colours_and_styles_split_the_runs() {
    let mut terminal = terminal(20, 1);
    terminal.advance(b"a\x1b[1;31mbb\x1b[0m\x1b[4mc");
    let screen = terminal.screen();
    let runs = &screen.rows[0].runs;
    let theme = Theme::dark();
    assert_eq!(runs[0].text, "a");
    assert_eq!(runs[0].foreground, theme.foreground);
    assert_eq!((runs[1].column, runs[1].text.as_str()), (1, "bb"));
    assert!(runs[1].bold);
    assert_eq!(runs[1].foreground, theme.ansi[1]);
    assert_eq!(runs[2].column, 3);
    assert!(runs[2].underline);
}

#[test]
fn true_colour_and_the_256_colour_cube_are_resolved() {
    let mut terminal = terminal(20, 1);
    terminal.advance(b"\x1b[38;2;1;2;3ma\x1b[38;5;196mb\x1b[38;5;232mc");
    let runs = terminal.screen().rows[0].runs.clone();
    assert_eq!(runs[0].foreground, Rgb::new(1, 2, 3));
    assert_eq!(runs[1].foreground, Rgb::new(255, 0, 0));
    assert_eq!(runs[2].foreground, Rgb::new(8, 8, 8));
}

#[test]
fn only_cells_with_their_own_background_are_filled() {
    let mut terminal = terminal(10, 1);
    terminal.advance(b"a\x1b[42mbc\x1b[0md");
    let backgrounds = terminal.screen().rows[0].backgrounds.clone();
    assert_eq!(backgrounds.len(), 1);
    assert_eq!((backgrounds[0].column, backgrounds[0].width), (1, 2));
    assert_eq!(backgrounds[0].colour, Theme::dark().ansi[2]);
}

#[test]
fn inverse_video_swaps_the_colours() {
    let mut terminal = terminal(10, 1);
    terminal.advance(b"\x1b[7ma");
    let screen = terminal.screen();
    let theme = Theme::dark();
    assert_eq!(screen.rows[0].runs[0].foreground, theme.background);
    assert_eq!(screen.rows[0].backgrounds[0].colour, theme.foreground);
}

#[test]
fn a_wide_character_stands_alone_in_its_run() {
    let mut terminal = terminal(10, 1);
    terminal.advance("a漢b".as_bytes());
    let runs = terminal.screen().rows[0].runs.clone();
    let placed: Vec<_> = runs.iter().map(|r| (r.column, r.text.as_str())).collect();
    assert_eq!(placed, [(0, "a"), (1, "漢"), (3, "b")]);
}

#[test]
fn a_combining_mark_stays_with_its_character() {
    let mut terminal = terminal(10, 1);
    terminal.advance("e\u{301}x".as_bytes());
    let runs = terminal.screen().rows[0].runs.clone();
    let placed: Vec<_> = runs.iter().map(|r| (r.column, r.text.as_str())).collect();
    assert_eq!(placed, [(0, "e\u{301}"), (1, "x")]);
}

#[test]
fn keeps_the_requested_history() {
    let mut terminal = Terminal::new(size(10, 2), 3, Theme::dark());
    for line in 1..=20 {
        terminal.advance(format!("{line}\r\n").as_bytes());
    }
    terminal.scroll(1000);
    assert_eq!(terminal.screen().scrolled_back, 3);
    assert_eq!(visible(&terminal), ["17", "18"]);
    terminal.scroll_to_bottom();
    assert_eq!(visible(&terminal), ["20", ""]);
}

#[test]
fn the_cursor_is_hidden_while_reading_history() {
    let mut terminal = terminal(10, 2);
    terminal.advance(b"1\r\n2\r\n3\r\n4");
    terminal.scroll(2);
    assert!(terminal.screen().cursor.is_none());
}

#[test]
fn resizing_changes_the_screen() {
    let mut terminal = terminal(10, 2);
    terminal.resize(size(4, 3));
    terminal.advance(b"abcdef");
    assert_eq!(visible(&terminal), ["abcd", "ef", ""]);
    assert_eq!(terminal.size(), size(4, 3));
}

/// A line of output, then a prompt with what is being typed after it.
fn typing() -> Terminal {
    let mut terminal = terminal(20, 5);
    terminal.advance(b"output of a command\r\nuser@host:~$ ls -l");
    terminal
}

#[test]
fn the_line_being_typed_is_cut_rather_than_rewrapped() {
    let mut terminal = typing();
    terminal.resize(size(10, 5));
    // What was written before is rewrapped; the line of the cursor is not.
    assert_eq!(visible(&terminal), ["a command", "user@host:", "", "", ""]);
    let cursor = terminal.screen().cursor.expect("a visible cursor");
    assert_eq!((cursor.column, cursor.row), (9, 1));
    terminal.scroll(1);
    assert_eq!(visible(&terminal)[0], "output of");
}

#[test]
fn the_rows_of_the_line_being_typed_stay_where_they_are() {
    let mut terminal = terminal(10, 5);
    terminal.advance(b"user@a-long-host:~$ ");
    assert_eq!(visible(&terminal)[..3], ["user@a-lon", "g-host:~$", ""]);
    // Neither joined when there is room, nor split again when there is less.
    terminal.resize(size(40, 5));
    assert_eq!(visible(&terminal)[..3], ["user@a-lon", "g-host:~$", ""]);
    terminal.resize(size(6, 5));
    assert_eq!(visible(&terminal)[..3], ["user@a", "g-host", ""]);
    let cursor = terminal.screen().cursor.expect("a visible cursor");
    assert_eq!(cursor.row, 1);
}

#[test]
fn a_prompt_redrawn_by_the_shell_after_each_size_is_there_once() {
    let prompt = "user@a-long-host:~$ ";
    let mut terminal = terminal(40, 6);
    terminal.advance(b"done\r\n");
    terminal.advance(prompt.as_bytes());
    let mut width = 40;
    for next in [12, 8, 15, 6, 40] {
        // As a line editor does: back up over the rows the prompt took at the
        // former width, clear from there, and write it again.
        let rows = prompt.len().div_ceil(width);
        terminal.resize(size(next, 6));
        let up = "\x1b[A".repeat(rows - 1);
        terminal.advance(format!("\r{up}\x1b[J{prompt}").as_bytes());
        width = usize::from(next);
    }
    let shown = visible(&terminal);
    assert_eq!(shown[..3], ["done", "user@a-long-host:~$", ""]);
}

#[test]
fn a_wide_character_cut_by_the_new_edge_goes_whole() {
    let mut terminal = terminal(10, 2);
    terminal.advance("abc漢d".as_bytes());
    terminal.resize(size(4, 2));
    assert_eq!(visible(&terminal), ["abc", ""]);
}

#[test]
fn a_terminal_takes_the_size_it_is_first_drawn_at_at_once() {
    let mut resizing = Resizing::default();
    let now = Instant::now();
    assert_eq!(resizing.ask(size(80, 24), now), Some(size(80, 24)));
    assert_eq!(resizing.wait(now), None);
    assert_eq!(resizing.due(now + SETTLED), None);
}

#[test]
fn a_terminal_being_resized_takes_the_size_it_settles_at() {
    let mut resizing = Resizing::default();
    let start = Instant::now();
    resizing.ask(size(80, 24), start);
    // A window being dragged: a size every few milliseconds.
    let step = Duration::from_millis(10);
    let mut now = start;
    for columns in (40..60).rev() {
        now += step;
        assert_eq!(resizing.ask(size(columns, 24), now), None);
        assert_eq!(resizing.due(now), None);
    }
    // Drawn again at the same size, it does not wait any longer.
    assert_eq!(resizing.ask(size(40, 24), now + step), None);
    assert_eq!(resizing.wait(now + step), Some(SETTLED - step));
    assert_eq!(resizing.due(now + SETTLED), Some(size(40, 24)));
    assert_eq!(resizing.wait(now + SETTLED), None);
    assert_eq!(resizing.due(now + SETTLED * 2), None);
}

#[test]
fn a_terminal_brought_back_to_its_size_is_left_as_it_was() {
    let mut resizing = Resizing::default();
    let now = Instant::now();
    resizing.ask(size(80, 24), now);
    resizing.ask(size(20, 24), now);
    assert_eq!(resizing.ask(size(80, 24), now), None);
    assert_eq!(resizing.wait(now), None);
    assert_eq!(resizing.due(now + SETTLED), None);
}

#[test]
fn a_terminal_in_a_sliver_of_a_window_keeps_columns_a_shell_can_write_in() {
    let mut resizing = Resizing::default();
    let now = Instant::now();
    assert_eq!(resizing.ask(size(3, 2), now), Some(size(20, 2)));
    // Narrower still changes nothing.
    assert_eq!(resizing.ask(size(8, 2), now), None);
    assert_eq!(resizing.wait(now), None);
    resizing.ask(size(8, 10), now);
    assert_eq!(resizing.due(now + SETTLED), Some(size(20, 10)));
}

#[test]
fn a_degenerate_size_is_raised_to_the_minimum() {
    let size = TerminalSize::new(0, 0);
    assert_eq!((size.columns, size.rows), (2, 1));
}

#[test]
fn answers_a_cursor_position_request() {
    let mut terminal = terminal(10, 2);
    let events = terminal.advance(b"ab\x1b[6n");
    assert_eq!(events, [TerminalEvent::Reply(b"\x1b[1;3R".to_vec())]);
}

#[test]
fn answers_a_colour_request_with_the_theme() {
    let mut terminal = terminal(10, 2);
    let events = terminal.advance(b"\x1b]11;?\x07");
    let Rgb { r, g, b } = Theme::dark().background;
    let expected = format!("\x1b]11;rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}\x07");
    assert_eq!(events, [TerminalEvent::Reply(expected.into_bytes())]);
}

#[test]
fn reports_the_title_and_the_bell() {
    let mut terminal = terminal(10, 2);
    let events = terminal.advance(b"\x1b]0;editor\x07\x07");
    assert_eq!(
        events,
        [
            TerminalEvent::Title(Some("editor".to_owned())),
            TerminalEvent::Bell
        ]
    );
}

#[test]
fn a_program_may_copy_to_the_clipboard() {
    let mut terminal = terminal(10, 2);
    let events = terminal.advance(b"\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(events, [TerminalEvent::CopyToClipboard("hello".to_owned())]);
}

#[test]
fn a_program_may_copy_through_the_selection_or_a_long_text_too() {
    let mut terminal = terminal(10, 2);
    // What vim and tmux write for `p` and `s`, and a text of several lines.
    for target in ["p", "s", "pc"] {
        let events = terminal.advance(format!("\x1b]52;{target};aGVsbG8=\x07").as_bytes());
        assert_eq!(
            events,
            [TerminalEvent::CopyToClipboard("hello".to_owned())],
            "{target}"
        );
    }
    let events = terminal.advance(b"\x1b]52;c;bGlnbmUgMQpsaWduZSAy\x1b\\");
    assert_eq!(
        events,
        [TerminalEvent::CopyToClipboard(
            "ligne 1\nligne 2".to_owned()
        )]
    );
}

#[test]
fn a_program_may_not_read_the_clipboard() {
    let mut terminal = terminal(10, 2);
    assert!(terminal.advance(b"\x1b]52;c;?\x07").is_empty());
}

#[test]
fn selects_text_across_rows() {
    let mut terminal = terminal(10, 3);
    terminal.advance(b"hello\r\nworld");
    terminal.start_selection(CellPoint::left(1, 0), SelectionKind::Characters);
    terminal.extend_selection(CellPoint::right(1, 1));
    assert_eq!(terminal.selected_text().as_deref(), Some("ello\nwo"));
    let screen = terminal.screen();
    assert_eq!(
        screen.rows[1].backgrounds[0].colour,
        Theme::dark().selection
    );
    terminal.clear_selection();
    assert_eq!(terminal.selected_text(), None);
}

#[test]
fn selects_a_word_or_a_line() {
    let mut terminal = terminal(20, 2);
    terminal.advance(b"cat /etc/hosts");
    terminal.start_selection(CellPoint::left(6, 0), SelectionKind::Word);
    assert_eq!(terminal.selected_text().as_deref(), Some("/etc/hosts"));
    terminal.start_selection(CellPoint::left(6, 0), SelectionKind::Line);
    assert_eq!(
        terminal.selected_text().as_deref(),
        Some("cat /etc/hosts\n")
    );
}

#[test]
fn a_selection_follows_the_scrolled_view() {
    let mut terminal = terminal(10, 2);
    terminal.advance(b"one\r\ntwo\r\nthree");
    terminal.scroll(1);
    terminal.start_selection(CellPoint::left(0, 0), SelectionKind::Line);
    assert_eq!(terminal.selected_text().as_deref(), Some("one\n"));
}

#[test]
fn exposes_the_modes_the_program_asked_for() {
    let mut terminal = terminal(10, 2);
    assert!(!terminal.mode().bracketed_paste);
    terminal.advance(b"\x1b[?1h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1049h");
    let mode = terminal.mode();
    assert!(mode.application_cursor);
    assert!(mode.bracketed_paste);
    assert!(mode.sgr_mouse);
    assert!(mode.alternate_screen);
    assert_eq!(mode.mouse, sgkterm_core::input::MouseTracking::Drag);
}

#[test]
fn an_unfinished_synchronised_update_is_flushed() {
    let mut terminal = terminal(10, 1);
    terminal.advance(b"\x1b[?2026hlate");
    assert_eq!(visible(&terminal), [""]);
    assert!(terminal.pending_update().is_some());
    terminal.flush_pending_update();
    assert_eq!(visible(&terminal), ["late"]);
    assert!(terminal.pending_update().is_none());
}

#[test]
fn changing_the_theme_recolours_the_screen() {
    let mut terminal = terminal(10, 1);
    terminal.advance(b"a");
    terminal.set_theme(Theme::light());
    assert_eq!(
        terminal.screen().rows[0].runs[0].foreground,
        Theme::light().foreground
    );
}

#[test]
fn finds_the_character_of_a_column() {
    let mut terminal = terminal(10, 1);
    terminal.advance("ab漢c".as_bytes());
    let row = terminal.screen().rows[0].clone();
    assert_eq!(row.character_at(1).as_deref(), Some("b"));
    assert_eq!(row.character_at(2).as_deref(), Some("漢"));
    assert_eq!(row.character_at(4).as_deref(), Some("c"));
    assert_eq!(row.character_at(8), None);
}

#[test]
fn only_grouped_characters_sit_one_per_column() {
    let mut terminal = terminal(10, 1);
    terminal.advance("ab漢e\u{301}".as_bytes());
    let singles: Vec<_> = terminal.screen().rows[0]
        .runs
        .iter()
        .map(|run| run.single)
        .collect();
    assert_eq!(singles, [false, true, true]);
}

/// What is asked many times a second is read without building the whole screen,
/// and says the same as the screen.
#[test]
fn the_cursor_its_line_and_the_background_are_those_of_the_screen() {
    let outputs: [&str; 6] = [
        "",
        "[sudo] password for alice: ",
        "one\r\ntwo \x1b[7mthree\x1b[0m   ",
        "漢字 \u{e9} e\u{301}> ",
        "hidden\x1b[?25l",
        "\x1b]11;#102030\x07on another background\x1b[H\x1b[4 q",
    ];
    for output in outputs {
        let mut terminal = Terminal::new(TerminalSize::new(40, 4), 100, Theme::dark());
        terminal.advance(output.as_bytes());
        for scrolled in [0, 2] {
            terminal.advance("\r\nfiller".repeat(scrolled * 3).as_bytes());
            terminal.scroll(scrolled as i32);
            let screen = terminal.screen();
            assert_eq!(terminal.background(), screen.background, "{output:?}");
            assert_eq!(terminal.cursor(), screen.cursor, "{output:?}");
            let line = screen.cursor.map(|cursor| screen.rows[cursor.row].text());
            assert_eq!(terminal.cursor_line(), line, "{output:?}");
            assert_eq!(terminal.scrolled_back(), screen.scrolled_back, "{output:?}");
        }
    }
}

/// A title names a tab and goes where the application writes: it holds only
/// what reads as it looks.
#[test]
fn a_title_cannot_hide_or_turn_round_what_it_says() {
    let mut terminal = Terminal::new(TerminalSize::new(40, 4), 100, Theme::dark());
    let events = terminal.advance("\x1b]0;web1\u{202e}2bew.test\x07".as_bytes());
    assert_eq!(
        events,
        [TerminalEvent::Title(Some("web12bew.test".to_owned()))]
    );
}
