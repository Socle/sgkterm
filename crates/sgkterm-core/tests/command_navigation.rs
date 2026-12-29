// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Going from one command to another in the history, and taking its output.

use sgkterm_core::{
    terminal::{CellPoint, SelectionKind, Terminal, TerminalSize},
    theme::Theme,
};

fn terminal(rows: u16) -> Terminal {
    Terminal::new(TerminalSize::new(40, rows), 100, Theme::dark())
}

/// What a shell that signals its commands writes around one.
fn run(terminal: &mut Terminal, command: &str, output: &str) {
    terminal.advance(format!("$ {command}\r\n\x1b]133;C\x07{output}\x1b]133;D;0\x07").as_bytes());
}

fn top(terminal: &Terminal) -> String {
    terminal.screen().rows[0].text()
}

#[test]
fn the_view_goes_from_a_command_to_the_one_before_and_back() {
    let mut terminal = terminal(5);
    run(&mut terminal, "one", "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\n");
    run(&mut terminal, "two", "g\r\nh\r\ni\r\nj\r\nk\r\nl\r\n");
    terminal.advance(b"$ ");

    assert!(terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ two");
    assert!(terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ one");
    // Nothing older: the view stays.
    assert!(!terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ one");
    assert!(terminal.jump_to_command(false));
    assert_eq!(top(&terminal), "$ two");
    // Past the last one, the live screen.
    assert!(terminal.jump_to_command(false));
    assert_eq!(terminal.screen().rows.last().unwrap().text(), "$");
}

#[test]
fn the_output_of_the_last_command_is_given_whole_and_alone() {
    let mut terminal = terminal(5);
    run(&mut terminal, "one", "first\r\n");
    run(&mut terminal, "two", "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\n");
    terminal.advance(b"$ ");
    assert_eq!(terminal.last_output().as_deref(), Some("a\nb\nc\nd\ne\nf"));
}

#[test]
fn an_output_without_a_last_line_break_or_without_anything() {
    let mut terminal = terminal(5);
    run(&mut terminal, "printf x", "x");
    assert_eq!(terminal.last_output().as_deref(), Some("x"));
    terminal.advance(b"\r\n");
    run(&mut terminal, "true", "");
    terminal.advance(b"$ ");
    assert_eq!(terminal.last_output(), None);
}

/// What zsh writes before its hooks, so that the prompt starts a line: a mark,
/// spaces up to the width, then back to the first column of where it got.
fn zsh_end_of_line(mark: char) -> String {
    format!(
        "\x1b[1m\x1b[7m{mark}\x1b[27m\x1b[1m\x1b[0m{}\r \r",
        " ".repeat(39)
    )
}

#[test]
fn the_mark_zsh_leaves_after_an_unended_output_is_not_of_the_output() {
    for output in ["three", "a\r\nthree", &"x".repeat(40), "100%"] {
        for mark in ['%', '#'] {
            let mut terminal = terminal(8);
            let written = format!("{output}{}", zsh_end_of_line(mark));
            run(&mut terminal, "printf", &written);
            terminal.advance(b"$ ");
            let wanted = output.replace('\r', "");
            assert_eq!(terminal.last_output(), Some(wanted), "{mark}");
        }
    }
}

#[test]
fn a_percent_sign_written_by_the_command_stays() {
    let mut terminal = terminal(8);
    // Ended by a line break: zsh wipes its mark.
    run(
        &mut terminal,
        "one",
        &format!("50%\r\n{}", zsh_end_of_line('%')),
    );
    terminal.advance(b"$ ");
    assert_eq!(terminal.last_output().as_deref(), Some("50%"));
    // Wrapped by itself, without the look of the mark of zsh.
    let full = format!("{}%", "y".repeat(39));
    run(
        &mut terminal,
        "two",
        &format!("{full}{}\r\n", " ".repeat(3)),
    );
    terminal.advance(b"$ ");
    assert_eq!(terminal.last_output(), Some(full));
}

#[test]
fn a_command_still_running_gives_what_it_wrote_so_far() {
    let mut terminal = terminal(5);
    terminal.advance(b"$ tail\r\n\x1b]133;C\x07first\r\nsecond\r\n");
    assert_eq!(terminal.last_output().as_deref(), Some("first\nsecond"));
}

#[test]
fn a_shell_that_signals_nothing_has_no_command_to_go_to() {
    let mut terminal = terminal(5);
    terminal.advance(b"$ one\r\na\r\n$ ");
    assert!(!terminal.jump_to_command(true));
    assert_eq!(terminal.last_output(), None);
}

#[test]
fn the_marks_left_on_the_lines_are_neither_copied_nor_searched() {
    let mut terminal = terminal(5);
    run(&mut terminal, "one", "a\r\n");
    terminal.start_selection(CellPoint::left(0, 0), SelectionKind::Characters);
    terminal.extend_selection(CellPoint {
        column: 39,
        row: 1,
        right_half: true,
    });
    assert_eq!(terminal.selected_text().unwrap().trim_end(), "$ one\na");
    assert_eq!(terminal.screen().rows[0].text(), "$ one");
}

#[test]
fn the_marks_follow_a_resize() {
    let mut terminal = terminal(5);
    run(
        &mut terminal,
        "one",
        "a line longer than the narrow screen\r\n",
    );
    run(&mut terminal, "two", "b\r\nc\r\nd\r\ne\r\nf\r\ng\r\n");
    terminal.advance(b"$ ");
    terminal.resize(TerminalSize::new(12, 5));
    assert!(terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ two");
    assert!(terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ one");
}

#[test]
fn a_command_gone_from_a_full_history_is_not_gone_to() {
    let mut terminal = Terminal::new(TerminalSize::new(40, 5), 8, Theme::dark());
    run(&mut terminal, "old", "x\r\n");
    run(&mut terminal, "new", &"y\r\n".repeat(10));
    terminal.advance(b"$ ");
    assert!(terminal.jump_to_command(true));
    assert_eq!(top(&terminal), "$ new");
    assert!(!terminal.jump_to_command(true));
}

/// The text of the command pointed out, if any.
fn pointed(terminal: &Terminal) -> Option<String> {
    let screen = terminal.screen();
    screen.chosen.map(|(row, _)| screen.rows[row].text())
}

#[test]
fn commands_in_view_are_gone_through_one_by_one() {
    let mut terminal = terminal(12);
    run(&mut terminal, "long", &"x\r\n".repeat(30));
    for command in ["one", "two", "three"] {
        run(&mut terminal, command, "out\r\n");
    }
    terminal.advance(b"$ ");
    for command in ["$ three", "$ two", "$ one", "$ long"] {
        assert!(terminal.jump_to_command(true));
        assert_eq!(pointed(&terminal).as_deref(), Some(command));
    }
    assert!(!terminal.jump_to_command(true));
    for command in ["$ one", "$ two", "$ three"] {
        assert!(terminal.jump_to_command(false));
        assert_eq!(pointed(&terminal).as_deref(), Some(command));
    }
    // Past the newest, the live screen and nothing pointed out.
    assert!(terminal.jump_to_command(false));
    assert_eq!(pointed(&terminal), None);
    assert!(!terminal.jump_to_command(false));
}

#[test]
fn typing_or_scrolling_forgets_the_command_pointed_out() {
    let mut terminal = terminal(12);
    for command in ["one", "two"] {
        run(&mut terminal, command, "out\r\n");
    }
    terminal.advance(b"$ ");
    assert!(terminal.jump_to_command(true));
    assert!(terminal.jump_to_command(true));
    terminal.scroll_to_bottom();
    assert_eq!(pointed(&terminal), None);
    assert!(terminal.jump_to_command(true));
    assert_eq!(pointed(&terminal).as_deref(), Some("$ two"));
    // So does a command being run.
    terminal.advance(b"three\r\n\x1b]133;C\x07");
    assert_eq!(pointed(&terminal), None);
}

/// What zsh writes after an output without a last line break: its mark, then
/// blanks up to the next row, where the prompt is drawn.
#[test]
fn a_command_after_an_unended_output_is_its_own_line() {
    let mut terminal = terminal(12);
    terminal.advance(b"$ one\r\n\x1b]133;C\x07three\x1b]133;D;0\x07%");
    terminal.advance(" ".repeat(39 - "three".len()).as_bytes());
    terminal.advance(b" \r \r");
    run(&mut terminal, "two", "b\r\n");
    terminal.advance(b"$ ");
    assert!(terminal.jump_to_command(true));
    assert_eq!(pointed(&terminal).as_deref(), Some("$ two"));
}

#[test]
fn the_command_and_output_pointed_out_are_the_ones_given() {
    let mut terminal = terminal(12);
    for command in ["one", "two"] {
        terminal.advance(format!("$ {command}\r\n\x1b]133;E;{command}\x07").as_bytes());
        terminal.advance(format!("\x1b]133;C\x07of {command}\r\n\x1b]133;D;0\x07").as_bytes());
    }
    terminal.advance(b"$ ");
    assert_eq!(terminal.command().as_deref(), Some("two"));
    assert!(terminal.jump_to_command(true));
    assert!(terminal.jump_to_command(true));
    assert_eq!(terminal.command().as_deref(), Some("one"));
    assert_eq!(terminal.last_output().as_deref(), Some("of one"));
}

/// zsh says what it runs: its right prompt and its continuation prompts are
/// not of the command.
#[test]
fn a_command_said_by_the_shell_is_given_as_typed() {
    let mut terminal = terminal(12);
    terminal.advance(b"> for i in 1; do     [main]\r\nfor> echo a\\b; done\r\n");
    terminal.advance(b"\x1b]133;E;for i in 1; do\\necho a\\\\b; done\x07\x1b]133;C\x07a\r\n");
    terminal.advance(b"\x1b]133;D;0\x07$ ");
    assert_eq!(
        terminal.command().as_deref(),
        Some("for i in 1; do\necho a\\b; done")
    );
    assert_eq!(terminal.last_output().as_deref(), Some("a"));
    // It is neither shown, copied nor searched.
    assert_eq!(terminal.screen().rows[1].text(), "for> echo a\\b; done");
    terminal.start_selection(CellPoint::left(0, 0), SelectionKind::Characters);
    terminal.extend_selection(CellPoint {
        column: 39,
        row: 2,
        right_half: true,
    });
    let copied = terminal.selected_text().unwrap();
    assert_eq!(
        copied.trim_end(),
        "> for i in 1; do     [main]\nfor> echo a\\b; done\na"
    );
    // The command is reached at its first line.
    assert!(terminal.jump_to_command(true));
    assert_eq!(
        pointed(&terminal).as_deref(),
        Some("> for i in 1; do     [main]")
    );
}

/// bash says where its prompt ends.
#[test]
fn a_command_is_read_from_the_end_of_the_prompt() {
    let mut terminal = terminal(12);
    terminal.advance(b"me@host:~$ \x1b]133;B\x07ls -l /tmp\r\n\x1b]133;C\x07x\r\n");
    terminal.advance(b"\x1b]133;D;0\x07me@host:~$ \x1b]133;B\x07");
    assert_eq!(terminal.command().as_deref(), Some("ls -l /tmp"));
    assert_eq!(terminal.last_output().as_deref(), Some("x"));
}

#[test]
fn a_command_nobody_delimits_is_not_guessed() {
    let mut terminal = terminal(12);
    run(&mut terminal, "one", "a\r\n");
    assert_eq!(terminal.command(), None);
}

/// Too long to be kept, it still marks the command.
#[test]
fn an_endless_command_keeps_the_marks() {
    let mut terminal = terminal(12);
    let long = "x".repeat(100_000);
    terminal.advance(format!("$ x\r\n\x1b]133;E;{long}\x07\x1b]133;C\x07o\r\n").as_bytes());
    assert_eq!(terminal.command(), None);
    assert_eq!(terminal.last_output().as_deref(), Some("o"));
}

#[test]
fn the_output_of_the_command_clicked_is_selected() {
    let mut terminal = terminal(12);
    run(&mut terminal, "one", "a\r\nb\r\n");
    run(&mut terminal, "two", "c\r\n");
    terminal.advance(b"$ ");
    // On the command, or on a line of its output.
    for row in [0, 2] {
        assert!(terminal.select_output_at(CellPoint::left(0, row)));
        assert_eq!(terminal.selected_text().unwrap().trim_end(), "a\nb");
    }
    assert!(terminal.select_output_at(CellPoint::left(5, 4)));
    assert_eq!(terminal.selected_text().unwrap().trim_end(), "c");
    // The prompt waiting wrote nothing.
    assert!(!terminal.select_output_at(CellPoint::left(0, 5)));
}

/// A prompt waiting with a command being typed, the cursor at its end.
fn typing(columns: u16, command: &str) -> Terminal {
    let mut terminal = Terminal::new(TerminalSize::new(columns, 6), 100, Theme::dark());
    terminal.advance(b"$ \x1b]133;B\x07");
    terminal.advance(command.as_bytes());
    terminal
}

fn click(terminal: &Terminal, column: u16, row: u16) -> Option<String> {
    let moves = terminal.cursor_moves(CellPoint::left(column, row))?;
    Some(String::from_utf8(moves).unwrap())
}

#[test]
fn a_click_in_the_command_typed_moves_the_cursor_there() {
    let terminal = typing(40, "echo abc");
    // From the column 10 to the column 7.
    assert_eq!(click(&terminal, 7, 0), Some("\x1b[D".repeat(3)));
    // In the prompt, its end is meant.
    assert_eq!(click(&terminal, 0, 0), Some("\x1b[D".repeat(8)));
    // Past the text, or where the cursor is, there is nothing to do.
    assert_eq!(click(&terminal, 30, 0), None);
    assert_eq!(click(&terminal, 10, 0), None);
    // Another line is not the command.
    assert_eq!(click(&terminal, 3, 2), None);
}

#[test]
fn a_click_crosses_wrapped_rows_and_wide_characters() {
    let mut terminal = typing(10, "0123456789ab");
    assert_eq!(click(&terminal, 2, 0), Some("\x1b[D".repeat(12)));
    terminal.advance(b"\r\x1b[1A\x1b[2C");
    assert_eq!(click(&terminal, 3, 1), Some("\x1b[C".repeat(11)));

    let terminal = typing(40, "a漢b");
    assert_eq!(click(&terminal, 3, 0), Some("\x1b[D".repeat(2)));
}

#[test]
fn the_keys_of_the_cursor_are_those_the_program_asked_for() {
    let mut terminal = typing(40, "ab");
    terminal.advance(b"\x1b[?1h");
    assert_eq!(click(&terminal, 2, 0), Some("\x1bOD".repeat(2)));
}

#[test]
fn a_click_types_nothing_away_from_a_prompt() {
    let mut terminal = typing(40, "cat");
    terminal.advance(b"\r\n\x1b]133;C\x07text");
    assert_eq!(click(&terminal, 1, 1), None);
    let mut silent = Terminal::new(TerminalSize::new(40, 6), 100, Theme::dark());
    silent.advance(b"$ abc");
    assert_eq!(click(&silent, 2, 0), None);
}

/// A command pasted or brought back from the history, edited as a whole.
#[test]
fn a_click_goes_to_another_line_of_the_command() {
    let terminal = typing(40, "for x\r\n  echo x\r\ndone");
    let back = |keys: usize| Some("\x1b[D".repeat(keys));
    // "for x", a line break, "  echo x", a line break, "done".
    assert_eq!(click(&terminal, 2, 0), back(19));
    assert_eq!(click(&terminal, 2, 1), back(11));
    // Past the end of a line, its end is meant.
    assert_eq!(click(&terminal, 30, 0), back(14));
    assert_eq!(click(&terminal, 0, 3), None);
}

#[test]
fn a_right_prompt_is_not_of_the_line() {
    let mut terminal = typing(40, "");
    terminal.advance(b"ab\x1b[20C\x1b]133;B;k=r\x07[main]\r\x1b[4C\r\ncd");
    assert_eq!(click(&terminal, 4, 0), Some("\x1b[D".repeat(3)));
}

/// What was entered before a continuation prompt cannot be edited any more.
#[test]
fn a_click_stays_in_the_line_of_a_continuation_prompt() {
    let mut terminal = typing(40, "for x in 1\r\n> \x1b]133;B;k=s\x07echo");
    assert_eq!(click(&terminal, 2, 1), Some("\x1b[D".repeat(4)));
    assert_eq!(click(&terminal, 3, 0), None);
    // Nor are these prompts part of the command.
    terminal.advance(b"\r\n> \x1b]133;B;k=s\x07done\r\n\x1b]133;C\x07");
    assert_eq!(
        terminal.command().as_deref(),
        Some("for x in 1\necho\ndone")
    );
}
