// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The line typed so that a shell signals its commands, with real shells. A
//! shell the computer does not have is passed over.

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use sgkterm_core::{
    session::{LocalShell, SessionEvent, spawn_local},
    shell_marks::{self, Due, Opening},
    terminal::{CellPoint, Terminal, TerminalSize},
    theme::Theme,
};

/// What the shell writes until `wanted` appears, or for ten seconds.
fn answers(program: &str, arguments: &[&str], typed: &[&str], wanted: &str) -> String {
    let shell = LocalShell::command(program, arguments.iter().copied())
        .signalling_commands(std::env::temp_dir());
    let session = spawn_local(&shell, TerminalSize::new(80, 24)).expect("the shell starts");
    for line in typed {
        session.write(format!("{line}\r").into_bytes());
    }
    let mut heard = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => heard.extend(bytes),
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
        if String::from_utf8_lossy(&heard).contains(wanted) {
            break;
        }
    }
    String::from_utf8_lossy(&heard).into_owned()
}

#[test]
fn only_bash_and_zsh_are_typed_into() {
    for shell in ["/bin/bash", "/usr/local/bin/zsh\n", "bash"] {
        assert!(shell_marks::understood(shell), "{shell}");
    }
    for shell in ["/bin/sh", "/usr/bin/fish", "/bin/tcsh", "", "Router>"] {
        assert!(!shell_marks::understood(shell), "{shell}");
    }
}

#[test]
fn the_line_is_one_line_without_controls() {
    assert!(!shell_marks::LINE.chars().any(char::is_control));
    assert!(shell_marks::LINE.starts_with(' '));
}

/// What a shell run apart, with its own empty history, writes when given
/// those lines.
fn run(program: &str, arguments: &[&str], variables: &[(&str, &Path)], input: &str) -> String {
    let home = tempfile::tempdir().expect("a folder");
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", "/usr/bin:/bin")
        .env("HISTFILE", "/dev/null")
        .envs(variables.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().expect("the shell starts");
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(input.as_bytes()).expect("written");
    drop(stdin);
    let output = child.wait_with_output().expect("the shell ends");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn the_line_takes_itself_out_of_the_history_of_bash() {
    let line = shell_marks::LINE;
    for control in ["", "ignorespace"] {
        let input = format!("set -o history\nHISTCONTROL={control}\necho mine\n{line}\nhistory\n");
        let heard = run("/bin/bash", &["--norc", "--noprofile"], &[], &input);
        assert!(heard.contains("  echo mine"), "{control}: {heard}");
        assert!(!heard.contains("_sgk"), "{control}: {heard}");
    }
}

#[test]
fn zsh_signals_its_commands_without_anything_typed() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    shell_marks::write_zsh_start(folder.path()).expect("written");
    let theirs = tempfile::tempdir().expect("a folder");
    std::fs::write(theirs.path().join(".zshrc"), "print theirs-$ZDOTDIR\n").expect("written");
    let heard = run(
        zsh,
        &["-i"],
        &[
            ("ZDOTDIR", folder.path()),
            (shell_marks::ZSH_THEIRS, theirs.path()),
        ],
        "false\nfc -l 1\n",
    );
    // Their own files are read, from where they were.
    let read = format!("theirs-{}", theirs.path().display());
    assert!(heard.contains(&read), "{heard:?}");
    assert!(heard.contains("\x1b]133;C\x07"), "{heard:?}");
    assert!(heard.contains("\x1b]133;D;1\x07"), "{heard:?}");
    assert!(!heard.contains("_sgk"), "{heard:?}");
}

#[test]
fn bash_signals_the_end_of_a_command_where_it_can() {
    let Some(bash) = ["/opt/homebrew/bin/bash", "/usr/bin/bash", "/bin/bash"]
        .into_iter()
        .find(|path| Path::new(path).exists())
    else {
        return;
    };
    let heard = answers(
        bash,
        &["--norc", "--noprofile", "-i"],
        &["false"],
        "\x1b]133;D;1\x07",
    );
    assert!(heard.contains("\x1b]133;D;1\x07"), "{heard:?}");
    // The bash of Linux is recent enough to say when a command starts too.
    if cfg!(target_os = "linux") {
        assert!(heard.contains("\x1b]133;C\x07"), "{heard:?}");
    }
}

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

#[test]
fn the_line_is_typed_once_the_shell_is_quiet_and_its_echo_is_not_shown() {
    let start = Instant::now();
    let mut opening = Opening::new(start);
    assert_eq!(
        opening.output(b"welcome\r\n$ ".to_vec(), start),
        b"welcome\r\n$ "
    );
    assert_eq!(opening.due(after(start, 100)), Due::Nothing);
    assert_eq!(opening.due(after(start, 600)), Due::Type);
    assert!(
        opening
            .output(b" if [ -n".to_vec(), after(start, 610))
            .is_empty()
    );
    assert!(
        opening
            .output(b" ...; fi\r\n\x1b]133;s".to_vec(), after(start, 620))
            .is_empty()
    );
    assert!(!opening.done());
    let shown = opening.output(b"gk\x07$ ".to_vec(), after(start, 630));
    assert_eq!(shown, b"\r\x1b[2K$ ");
    assert!(opening.done());
    assert_eq!(opening.output(b"x".to_vec(), after(start, 700)), b"x");
}

#[test]
fn a_silent_shell_is_typed_into_and_a_line_that_never_ends_is_shown() {
    let start = Instant::now();
    let mut opening = Opening::new(start);
    assert_eq!(opening.due(after(start, 5_000)), Due::Nothing);
    assert_eq!(opening.due(after(start, 6_000)), Due::Type);
    assert!(
        opening
            .output(b"what?".to_vec(), after(start, 6_100))
            .is_empty()
    );
    assert_eq!(
        opening.due(after(start, 9_000)),
        Due::Show(b"what?".to_vec())
    );
    assert!(opening.done());
    assert_eq!(opening.deadline(), None);
}

/// With the shell macOS gives: what it writes is read by a terminal.
#[test]
fn a_terminal_finds_the_output_of_a_command_of_zsh() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    shell_marks::write_zsh_start(folder.path()).expect("written");
    // Their files are not read: the folder stands for the home.
    let shell = LocalShell::command(
        "/usr/bin/env",
        [
            "-i".to_owned(),
            "TERM=xterm-256color".to_owned(),
            "PATH=/usr/bin:/bin".to_owned(),
            format!("HOME={}", folder.path().display()),
            format!("ZDOTDIR={}", folder.path().display()),
            // Not the prompt of this machine, however long its name is.
            "PS1=$ ".to_owned(),
            zsh.to_owned(),
            "-d".to_owned(),
            "-i".to_owned(),
        ],
    );
    let session = spawn_local(&shell, TerminalSize::new(80, 24)).expect("the shell starts");
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    // The last one ends without a line break, which zsh marks in its own way.
    for line in ["printf 'one\\ntwo\\n'", "printf three"] {
        session.write(format!("{line}\r").into_bytes());
        let wanted = if line.ends_with("three") {
            "three"
        } else {
            "one\ntwo"
        };
        let end = Instant::now() + Duration::from_secs(10);
        while terminal.last_output().as_deref() != Some(wanted) && Instant::now() < end {
            match session.events().try_recv() {
                Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        // The output is whole before the command has ended: what zsh adds
        // after it comes with the next prompt.
        let settled = Instant::now() + Duration::from_secs(1);
        while Instant::now() < settled {
            match session.events().try_recv() {
                Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        assert_eq!(terminal.last_output().as_deref(), Some(wanted));
    }
    // One command at a time, the one after an unended output too.
    session.write(b"true\r".to_vec());
    let end = Instant::now() + Duration::from_secs(10);
    while terminal.last_output().is_some() && Instant::now() < end {
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    for command in ["true", "printf three", "printf 'one\\ntwo\\n'"] {
        assert!(terminal.jump_to_command(true));
        let screen = terminal.screen();
        let (row, _) = screen.chosen.expect("a command pointed out");
        let pointed = screen.rows[row].text();
        assert!(pointed.ends_with(command), "{pointed:?} is not {command}");
        assert_eq!(terminal.command().as_deref(), Some(command));
    }
}

/// The bash of Linux, with the line typed: a terminal reads back what was run.
#[test]
fn a_terminal_finds_the_command_run_in_bash() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let shell = LocalShell::command("/usr/bin/bash", ["--norc", "--noprofile", "-i"])
        .signalling_commands(std::env::temp_dir());
    let session = spawn_local(&shell, TerminalSize::new(80, 24)).expect("the shell starts");
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    let command = "echo 'a  b' | tr a c";
    session.write(format!("{command}\r").into_bytes());
    let end = Instant::now() + Duration::from_secs(10);
    while (terminal.command().is_none() || terminal.last_output().is_none()) && Instant::now() < end
    {
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    assert_eq!(terminal.command().as_deref(), Some(command));
    assert_eq!(terminal.last_output().as_deref(), Some("c  b"));
}

/// The way of servers: zsh is given the line, and says what it then runs.
#[test]
fn the_line_makes_zsh_say_what_it_runs() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let line = shell_marks::LINE;
    // The second command is written on two lines.
    let input = format!("{line}\necho 'a\\b'\necho 'c\nd'\n");
    let heard = run(zsh, &["-f", "-i"], &[], &input);
    assert!(heard.contains("\x1b]133;E;echo 'c\\nd'\x07"), "{heard:?}");
    assert!(
        heard.contains("\x1b]133;E;echo 'a\\\\b'\x07\x1b]133;C\x07"),
        "{heard:?}"
    );
}

/// Types three letters at a prompt of that shell and clicks on the first: the
/// cursor is to go back over them.
fn clicked_back(shell: &LocalShell) {
    let session = spawn_local(shell, TerminalSize::new(80, 24)).expect("the shell starts");
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    session.write(b"true\r".to_vec());
    session.write(b"abc".to_vec());
    let end = Instant::now() + Duration::from_secs(10);
    let back = loop {
        let typed = terminal.cursor().and_then(|cursor| {
            let row = u16::try_from(cursor.row).ok()?;
            let column = u16::try_from(cursor.column.checked_sub(3)?).ok()?;
            let text = terminal.screen().rows[cursor.row].text();
            text.ends_with("abc").then(|| CellPoint::left(column, row))
        });
        let moves = typed.and_then(|point| terminal.cursor_moves(point));
        if moves.is_some() || Instant::now() > end {
            break moves;
        }
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let back = String::from_utf8(back.expect("a move")).expect("text");
    assert_eq!(back.matches('D').count(), 3, "{back:?}");
}

#[test]
fn a_click_moves_the_cursor_of_zsh() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    shell_marks::write_zsh_start(folder.path()).expect("written");
    clicked_back(&LocalShell::command(
        "/usr/bin/env",
        [
            "-i".to_owned(),
            "TERM=xterm-256color".to_owned(),
            "PATH=/usr/bin:/bin".to_owned(),
            format!("HOME={}", folder.path().display()),
            format!("ZDOTDIR={}", folder.path().display()),
            // Not the prompt of this machine, however long its name is.
            "PS1=$ ".to_owned(),
            zsh.to_owned(),
            "-d".to_owned(),
            "-i".to_owned(),
        ],
    ));
}

#[test]
fn a_click_moves_the_cursor_of_bash() {
    if !cfg!(target_os = "linux") {
        return;
    }
    clicked_back(
        &LocalShell::command("/usr/bin/bash", ["--norc", "--noprofile", "-i"])
            .signalling_commands(std::env::temp_dir()),
    );
}

/// Feeds the terminal until `ready` or for ten seconds.
fn heed(
    session: &sgkterm_core::session::Session,
    terminal: &mut Terminal,
    ready: impl Fn(&Terminal) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ready(terminal) && Instant::now() < end {
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => drop(terminal.advance(&bytes)),
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Pastes a command of two lines, clicks in the first and types there: the
/// shell is to have run what that says.
fn edited_by_a_click(shell: &LocalShell) {
    let session = spawn_local(shell, TerminalSize::new(80, 24)).expect("the shell starts");
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    session.write(b"true\r".to_vec());
    heed(&session, &mut terminal, |terminal| {
        terminal.command().is_some()
    });
    session.write(b"\x1b[200~echo a\necho b\x1b[201~".to_vec());
    let shown = |terminal: &Terminal, end: &str| {
        let screen = terminal.screen();
        screen.rows.iter().position(|row| row.text().contains(end))
    };
    heed(&session, &mut terminal, |terminal| {
        shown(terminal, "echo b").is_some()
    });
    let row = shown(&terminal, "echo a").expect("the first line");
    let column = terminal.screen().rows[row]
        .text()
        .find("echo a")
        .expect("there")
        + 5;
    let point = CellPoint::left(column as u16, row as u16);
    let moves = terminal.cursor_moves(point).expect("a move");
    session.write(moves);
    session.write(b"X\r".to_vec());
    let wanted = "echo Xa\necho b";
    heed(&session, &mut terminal, |terminal| {
        terminal.command().as_deref() == Some(wanted)
            && terminal.last_output().as_deref() == Some("Xa\nb")
    });
    assert_eq!(terminal.last_output().as_deref(), Some("Xa\nb"));
    assert_eq!(terminal.command().as_deref(), Some(wanted));
}

#[test]
fn a_click_edits_an_earlier_line_in_zsh() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    shell_marks::write_zsh_start(folder.path()).expect("written");
    let home = tempfile::tempdir().expect("a folder");
    // A right prompt, as many have: it is not of the command.
    std::fs::write(home.path().join(".zshrc"), "RPROMPT='[right]'\n").expect("written");
    edited_by_a_click(&LocalShell::command(
        "/usr/bin/env",
        [
            "-i".to_owned(),
            "TERM=xterm-256color".to_owned(),
            "PATH=/usr/bin:/bin".to_owned(),
            format!("HOME={}", home.path().display()),
            format!("ZDOTDIR={}", folder.path().display()),
            format!("{}={}", shell_marks::ZSH_THEIRS, home.path().display()),
            // Not the prompt of this machine, however long its name is.
            "PS1=$ ".to_owned(),
            zsh.to_owned(),
            "-d".to_owned(),
            "-i".to_owned(),
        ],
    ));
}

#[test]
fn a_click_edits_an_earlier_line_in_bash() {
    if !cfg!(target_os = "linux") {
        return;
    }
    edited_by_a_click(
        &LocalShell::command("/usr/bin/bash", ["--norc", "--noprofile", "-i"])
            .signalling_commands(std::env::temp_dir()),
    );
}

/// A long prompt, as a machine with a long name has, sends what is typed to the
/// next line: a click still goes back over it.
#[test]
fn a_click_moves_the_cursor_of_zsh_across_the_end_of_a_line() {
    let zsh = "/bin/zsh";
    if !Path::new(zsh).exists() {
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    shell_marks::write_zsh_start(folder.path()).expect("written");
    let shell = LocalShell::command(
        "/usr/bin/env",
        [
            "-i".to_owned(),
            "TERM=xterm-256color".to_owned(),
            "PATH=/usr/bin:/bin".to_owned(),
            format!("HOME={}", folder.path().display()),
            format!("ZDOTDIR={}", folder.path().display()),
            format!("PS1={}%% ", "x".repeat(75)),
            zsh.to_owned(),
            "-d".to_owned(),
            "-i".to_owned(),
        ],
    );
    let session = spawn_local(&shell, TerminalSize::new(80, 24)).expect("the shell starts");
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    session.write(b"true\r".to_vec());
    heed(&session, &mut terminal, |terminal| {
        terminal.command().is_some()
    });
    session.write(b"abcdef".to_vec());
    // The `a`, three columns before the end of the line of the prompt.
    let typed = |terminal: &Terminal| {
        let rows = terminal.screen().rows;
        rows.iter().enumerate().find_map(|(row, line)| {
            let column = line.text().find("% abc")? + 2;
            let next = rows.get(row + 1)?.text();
            next.starts_with("def")
                .then(|| CellPoint::left(column as u16, row as u16))
        })
    };
    heed(&session, &mut terminal, |terminal| {
        typed(terminal).is_some()
    });
    let point = typed(&terminal).expect("typed on two lines");
    let back = terminal.cursor_moves(point).expect("a move");
    assert_eq!(String::from_utf8_lossy(&back).matches('D').count(), 6);
}
