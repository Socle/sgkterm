// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Local sessions, with a real pseudo-terminal.

#![cfg(unix)]

use std::time::{Duration, Instant};

use sgkterm_core::{
    session::{LocalShell, Session, SessionEnd, SessionEvent, spawn_local},
    terminal::TerminalSize,
};

const PATIENCE: Duration = Duration::from_secs(20);

fn shell(script: &str) -> Session {
    let command = LocalShell::command("/bin/sh", ["-c", script]);
    spawn_local(&command, TerminalSize::new(80, 24)).expect("cannot start /bin/sh")
}

/// Reads the session until `done` is satisfied by the output or the session ends.
fn read_until(
    session: &Session,
    mut done: impl FnMut(&str) -> bool,
) -> (String, Option<SessionEnd>) {
    let deadline = Instant::now() + PATIENCE;
    let mut output = Vec::new();
    loop {
        assert!(
            Instant::now() < deadline,
            "timed out after {:?}",
            String::from_utf8_lossy(&output)
        );
        match session.events().try_recv() {
            Ok(SessionEvent::Output(bytes)) => {
                output.extend(bytes);
                if done(&String::from_utf8_lossy(&output)) {
                    return (String::from_utf8_lossy(&output).into_owned(), None);
                }
            }
            Ok(SessionEvent::Closed(end)) => {
                return (String::from_utf8_lossy(&output).into_owned(), Some(end));
            }
            Ok(other) => panic!("a local session sent {other:?}"),
            Err(error) if error.is_closed() => panic!("the session ended without a word"),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

#[test]
fn reads_the_output_then_the_exit_status() {
    let session = shell("printf hello; exit 3");
    let (output, end) = read_until(&session, |_| false);
    assert!(output.contains("hello"), "{output:?}");
    assert_eq!(end, Some(SessionEnd::Exited(Some(3))));
}

#[test]
fn sends_what_is_typed() {
    let session = shell("read line; echo \"got $((line * 7))\"");
    session.write(b"6\r".to_vec());
    let (output, end) = read_until(&session, |_| false);
    assert!(output.contains("got 42"), "{output:?}");
    assert_eq!(end, Some(SessionEnd::Exited(Some(0))));
}

#[test]
fn the_program_sees_the_size_and_its_changes() {
    let session = shell("stty size; read line; stty size");
    read_until(&session, |output| output.contains("24 80"));
    session.resize(TerminalSize::new(100, 30));
    session.write(b"\r".to_vec());
    let (output, _) = read_until(&session, |_| false);
    assert!(output.contains("30 100"), "{output:?}");
}

#[test]
fn describes_the_terminal_to_the_program() {
    let session = shell("echo \"$TERM $COLORTERM $TERM_PROGRAM\"");
    let (output, _) = read_until(&session, |_| false);
    assert!(
        output.contains("xterm-256color truecolor SGKterm"),
        "{output:?}"
    );
}

#[test]
fn closing_ends_the_program() {
    let session = shell("echo ready; exec sleep 600");
    read_until(&session, |output| output.contains("ready"));
    session.close();
    let (_, end) = read_until(&session, |_| false);
    assert!(matches!(end, Some(SessionEnd::Exited(_))), "{end:?}");
}

#[test]
fn a_program_left_in_the_background_does_not_hold_the_session() {
    let session = shell("sleep 30 & echo done");
    let (_, end) = read_until(&session, |_| false);
    assert_eq!(end, Some(SessionEnd::Exited(Some(0))));
}

#[test]
fn a_flood_waits_for_its_reader() {
    // 64 MiB would not fit in the queue: the program must wait.
    let session = shell("head -c 67108864 /dev/zero");
    std::thread::sleep(Duration::from_millis(500));
    assert!(session.events().len() <= session.events().capacity().unwrap());
    let mut received = 0;
    read_until(&session, |output| {
        received = output.len();
        received >= 1024 * 1024
    });
    drop(session);
}

#[test]
fn an_unknown_program_is_reported() {
    let command = LocalShell::command("/nonexistent/shell", [] as [&str; 0]);
    let error = spawn_local(&command, TerminalSize::new(80, 24))
        .err()
        .expect("a failure");
    assert!(error.to_string().contains("/nonexistent/shell"), "{error}");
}

#[test]
fn the_default_shell_is_the_users() {
    let session = spawn_local(&LocalShell::default(), TerminalSize::new(80, 24)).unwrap();
    session.write(b"echo marker-$((40 + 2))\r".to_vec());
    read_until(&session, |output| output.contains("marker-42"));
    session.close();
}

#[test]
fn leaving_a_shell_closes_its_tab_whatever_its_last_command_did() {
    // `exit` returns the status of the last command, which may have failed.
    for status in [0, 1, 127, 130] {
        assert!(
            SessionEnd::Exited(Some(status)).closes_tab(true),
            "{status}"
        );
    }
}

#[test]
fn an_end_the_user_must_read_keeps_its_tab() {
    use sgkterm_core::ssh::SshError;

    // A program that fails before anything was typed has something to say.
    assert!(!SessionEnd::Exited(Some(127)).closes_tab(false));
    assert!(SessionEnd::Exited(Some(0)).closes_tab(false));
    // Neither a signal nor a lost connection is a way of leaving.
    assert!(!SessionEnd::Exited(None).closes_tab(true));
    assert!(!SessionEnd::Failed(SshError::Cancelled).closes_tab(true));
}
