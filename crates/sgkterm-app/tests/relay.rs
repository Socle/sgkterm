// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The relay a client runs, against an application that answers every request.

#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    process::{Command, Stdio},
    thread,
};

/// Answers the requests of one connection, then goes away as a closed
/// application does.
fn application(listener: &UnixListener, requests: usize) {
    let (stream, _) = listener.accept().unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut lines = BufReader::new(stream).lines();
    for _ in 0..requests {
        lines.next().unwrap().unwrap();
        writeln!(writer, r#"{{"jsonrpc":"2.0","id":1,"result":{{}}}}"#).unwrap();
    }
}

#[test]
fn a_client_is_told_to_read_the_tools_again_after_a_restart() {
    // A short folder: the path of a socket is bounded.
    let folder = std::path::PathBuf::from(format!("/tmp/sgk-relay-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let socket = folder.join("sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut relay = Command::new(env!("CARGO_BIN_EXE_sgkterm-mcp"))
        .arg(&socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = relay.stdin.take().unwrap();
    let mut heard = BufReader::new(relay.stdout.take().unwrap()).lines();
    let mut next = move || heard.next().unwrap().unwrap();

    // The first run of the application: the greeting and one call.
    let first = thread::spawn(move || {
        application(&listener, 2);
        listener
    });
    writeln!(said, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize"}}"#).unwrap();
    assert!(next().contains("result"));
    writeln!(said, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}"#).unwrap();
    assert!(next().contains("result"));
    let listener = first.join().unwrap();

    // Restarted: greeted again, then the call, and the client is told.
    let second = thread::spawn(move || application(&listener, 2));
    writeln!(said, r#"{{"jsonrpc":"2.0","id":1,"method":"ping"}}"#).unwrap();
    assert!(next().contains("notifications/tools/list_changed"));
    assert!(next().contains("result"));
    second.join().unwrap();

    drop(said);
    relay.wait().unwrap();
    fs::remove_dir_all(folder).unwrap();
}
