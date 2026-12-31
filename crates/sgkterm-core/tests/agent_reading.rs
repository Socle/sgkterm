// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a shared pane gives an agent: command by command, what is new, and
//! what is searched.

use sgkterm_core::{
    terminal::{Readiness, Terminal, TerminalSize},
    theme::Theme,
};

fn terminal(rows: u16, history: usize) -> Terminal {
    Terminal::new(TerminalSize::new(40, rows), history, Theme::dark())
}

/// A command as a shell signalling them writes it, ended with a status.
fn run(terminal: &mut Terminal, command: &str, output: &str, status: Option<i32>) {
    let text = format!("\x1b]133;A\x07$ \x1b]133;B\x07{command}\r\n\x1b]133;C\x07{output}");
    terminal.advance(text.as_bytes());
    if let Some(status) = status {
        terminal.advance(format!("\x1b]133;D;{status}\x07").as_bytes());
    }
}

#[test]
fn each_command_comes_with_its_output_and_status() {
    let mut terminal = terminal(10, 100);
    run(&mut terminal, "true", "", Some(0));
    run(&mut terminal, "ls /nowhere", "no such file\r\n", Some(2));
    run(&mut terminal, "tail -f log", "one\r\n", None);
    let records = terminal.command_records(10);
    let seen: Vec<_> = records
        .iter()
        .map(|record| {
            (
                record.command.as_str(),
                record.output.as_str(),
                record.status,
                record.running,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("true", "", Some(0), false),
            ("ls /nowhere", "no such file", Some(2), false),
            ("tail -f log", "one", None, true),
        ]
    );
    assert_eq!(terminal.command_records(1).len(), 1);
    assert_eq!(terminal.command_records(1)[0].command, "tail -f log");
}

#[test]
fn a_shell_that_says_nothing_gives_no_record() {
    let mut terminal = terminal(5, 10);
    terminal.advance(b"$ ls\r\nfile\r\n$ ");
    assert!(terminal.command_records(10).is_empty());
}

#[test]
fn only_what_is_new_is_followed() {
    let mut terminal = terminal(4, 100);
    terminal.advance(b"one\r\ntwo\r\n");
    let first = terminal.follow(None, 500);
    assert_eq!((first.text.as_str(), first.lost), ("one\ntwo", false));
    let same = terminal.follow(first.position, 500);
    assert_eq!(same.text, "");
    assert_eq!(same.position, first.position);
    // A line being written waits for its end.
    terminal.advance(b"three\r\nfour");
    let next = terminal.follow(first.position, 500);
    assert_eq!((next.text.as_str(), next.lost), ("three", false));
    terminal.advance(b"\r\n");
    assert_eq!(terminal.follow(next.position, 500).text, "four");
}

#[test]
fn lines_gone_from_the_history_are_told() {
    let mut terminal = terminal(3, 5);
    terminal.advance(b"start\r\n");
    let first = terminal.follow(None, 500);
    for number in 0..50 {
        terminal.advance(format!("line {number}\r\n").as_bytes());
    }
    let next = terminal.follow(first.position, 500);
    assert!(next.lost);
    assert!(next.text.ends_with("line 49"));
}

#[test]
fn the_screen_of_a_full_screen_program_is_given_as_it_is() {
    let mut terminal = terminal(4, 100);
    terminal.advance(b"before\r\n\x1b[?1049h\x1b[Htop: 3 tasks");
    assert!(terminal.full_screen());
    assert_eq!(terminal.last_lines(500), "top: 3 tasks");
    assert!(terminal.command_records(5).is_empty());
}

#[test]
fn a_search_gives_the_lines_holding_the_words() {
    let mut terminal = terminal(4, 100);
    terminal.advance(b"ok\r\nError: disk\r\nfine\r\nanother error\r\n");
    assert_eq!(
        terminal.matching_lines("ERROR", 10),
        ["Error: disk", "another error"]
    );
    assert_eq!(terminal.matching_lines("error", 1), ["another error"]);
}

#[test]
fn a_command_runs_only_at_an_empty_prompt() {
    let mut terminal = terminal(6, 10);
    assert_eq!(terminal.readiness(), Readiness::Unfollowed);
    terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07");
    assert_eq!(terminal.readiness(), Readiness::Empty);
    terminal.advance(b"ls");
    assert_eq!(terminal.readiness(), Readiness::Typed);
    // Back to the start of the line, the text is still there.
    terminal.advance(b"\x08\x08");
    assert_eq!(terminal.readiness(), Readiness::Typed);
    terminal.advance(b"\x1b[K\r\n\x1b]133;C\x07");
    assert_eq!(terminal.readiness(), Readiness::Busy);
    terminal.advance(b"\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
    assert_eq!(terminal.readiness(), Readiness::Empty);
    terminal.advance(b"\x1b[?1049h");
    assert_eq!(terminal.readiness(), Readiness::Busy);
}

#[test]
fn a_long_output_is_given_by_its_end() {
    let mut terminal = terminal(5, 2000);
    let output: String = (0..800).map(|n| format!("line {n}\r\n")).collect();
    run(&mut terminal, "seq", &output, Some(0));
    let record = terminal.command_records(1).pop().expect("a record");
    assert_eq!(record.command, "seq");
    assert!(
        record.output.starts_with("[…]\nline 300\n"),
        "{}",
        &record.output[..40]
    );
    assert!(record.output.ends_with("line 799"));
}

#[test]
fn lines_are_counted_as_written_not_as_a_narrow_pane_wraps_them() {
    let mut terminal = terminal(10, 2000);
    // Each line takes three rows of the forty columns.
    let output: String = (0..60)
        .map(|number| format!("{number:02} {}\r\n", "x".repeat(100)))
        .collect();
    run(&mut terminal, "cat log", &output, None);
    let first = |text: &str| text.lines().next().map(|line| line[..2].to_owned());
    let last = terminal.last_lines(20);
    assert_eq!(last.lines().count(), 20);
    assert_eq!(first(&last).as_deref(), Some("40"));
    let followed = terminal.follow(None, 20);
    assert_eq!(followed.text.lines().count(), 20);
    assert_eq!(first(&followed.text).as_deref(), Some("40"));
}

#[test]
fn a_prompt_written_on_the_right_is_not_typed_text() {
    let mut terminal = terminal(6, 40);
    // As zsh draws it: after the mark, the cursor then put back.
    terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07\x1b7\x1b[1;30H[12:00]\x1b8");
    assert_eq!(terminal.readiness(), Readiness::Empty);
    terminal.advance(b"ls");
    assert_eq!(terminal.readiness(), Readiness::Typed);
}
