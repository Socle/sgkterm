// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log of the application: what happened to it, never what the user did nor
//! with which server.

use std::{
    fs,
    time::{Duration, UNIX_EPOCH},
};

use sgkterm_core::{
    discovery::DirectoryError,
    edition::Edition,
    journal::{Event, Journal},
    ssh::SshError,
};

fn at(seconds: u64) -> std::time::SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

#[test]
fn each_event_is_a_dated_line() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Journal::in_folder(&folder.path().join("logs"));
    journal
        .note(
            &Event::Started {
                version: "1.2.3",
                edition: Edition::Trial,
            },
            at(0),
        )
        .unwrap();
    // Past the leap day of a leap year, to the second.
    journal.note(&Event::Stopped, at(1_709_251_199)).unwrap();
    journal.note(&Event::Stopped, at(4_102_444_800)).unwrap();
    let text = fs::read_to_string(journal.file()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            "1970-01-01T00:00:00Z started SGKterm Dev 1.2.3",
            "2024-02-29T23:59:59Z stopped",
            "2100-01-01T00:00:00Z stopped",
        ]
    );
}

#[test]
fn a_failure_is_told_by_its_kind_alone() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Journal::in_folder(folder.path());
    let secret = "db.example.test".to_owned();
    let events = [
        Event::session_failed(&SshError::Unreachable {
            server: secret.clone(),
            reason: secret.clone(),
        }),
        Event::session_failed(&SshError::ConnectionLost {
            server: secret.clone(),
        }),
        Event::directory_failed(&DirectoryError::Refused {
            server: secret.clone(),
            reason: secret.clone(),
        }),
        Event::FileRefused {
            file: "organisation.toml",
        },
        Event::Crashed {
            place: "src/main.rs:12".to_owned(),
        },
    ];
    for event in &events {
        journal.note(event, at(0)).unwrap();
    }
    let text = fs::read_to_string(journal.file()).unwrap();
    assert!(!text.contains(&secret), "{text}");
    for said in [
        "session failed: unreachable",
        "session failed: connection-lost",
        "directory failed: refused",
        "file left alone: organisation.toml",
        "crashed at src/main.rs:12",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
}

#[test]
fn the_log_stays_small() {
    let folder = tempfile::tempdir().unwrap();
    let journal = Journal::in_folder(folder.path());
    for rank in 0..30_000 {
        journal.note(&Event::Stopped, at(rank)).unwrap();
    }
    let sizes: Vec<u64> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .collect();
    // The current file and the one before it.
    assert_eq!(sizes.len(), 2, "{sizes:?}");
    assert!(sizes.iter().all(|&size| size <= 256 * 1024), "{sizes:?}");
    let last = fs::read_to_string(journal.file()).unwrap();
    assert!(
        last.ends_with("1970-01-01T08:19:59Z stopped\n"),
        "{last:.200}"
    );
}

#[test]
fn each_edition_keeps_its_log_apart() {
    let home = std::path::Path::new("/home/test");
    assert_eq!(
        Edition::Published.log_dir("macos", home, None),
        home.join("Library/Logs/SGKterm")
    );
    assert_eq!(
        Edition::Trial.log_dir("macos", home, None),
        home.join("Library/Logs/SGKterm Dev")
    );
    assert_eq!(
        Edition::Published.log_dir("linux", home, None),
        home.join(".local/state/sgkterm")
    );
    assert_eq!(
        Edition::Trial.log_dir("linux", home, Some(std::path::Path::new("/state"))),
        std::path::PathBuf::from("/state/sgkterm-dev")
    );
}
