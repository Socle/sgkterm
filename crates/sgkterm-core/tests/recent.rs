// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The destinations connected to lately.

use std::{fs, path::PathBuf};

use sgkterm_core::recent::{self, Destination};

struct Folder {
    folder: tempfile::TempDir,
}

impl Folder {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join("sgkterm/recent.toml")
    }

    /// Records servers one after another, and gives the list that results.
    fn record(&self, servers: &[&str]) -> Vec<String> {
        for server in servers {
            recent::record(&self.file(), Destination::new(server, "", "")).unwrap();
        }
        recent::load(&self.file())
            .into_iter()
            .map(|destination| destination.server)
            .collect()
    }
}

#[test]
fn nothing_is_recent_before_a_connection() {
    assert!(recent::load(&Folder::new().file()).is_empty());
}

#[test]
fn the_latest_destination_comes_first_and_only_once() {
    let folder = Folder::new();
    assert_eq!(folder.record(&["a", "b", "c"]), ["c", "b", "a"]);
    assert_eq!(folder.record(&["a"]), ["a", "c", "b"]);
}

#[test]
fn a_destination_keeps_how_it_was_last_reached() {
    let folder = Folder::new();
    folder.record(&["alice@db:2222"]);
    let again = Destination::new(" alice@db:2222 ", " bastion,inner ", " ~/.ssh/work ");
    recent::record(&folder.file(), again).unwrap();
    assert_eq!(
        recent::load(&folder.file()),
        [Destination {
            server: "alice@db:2222".to_owned(),
            jumps: "bastion,inner".to_owned(),
            key: "~/.ssh/work".to_owned(),
            identity: None,
        }]
    );
}

#[test]
fn only_twenty_destinations_are_kept() {
    let folder = Folder::new();
    let servers: Vec<String> = (1..=25).map(|number| format!("server-{number}")).collect();
    let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
    let kept = folder.record(&servers);
    assert_eq!(kept.len(), 20);
    assert_eq!(kept.first().map(String::as_str), Some("server-25"));
    assert_eq!(kept.last().map(String::as_str), Some("server-6"));
}

#[test]
fn a_destination_without_server_is_not_kept() {
    let folder = Folder::new();
    assert_eq!(folder.record(&["a", "  "]), ["a"]);
}

#[test]
fn a_destination_can_be_forgotten() {
    let folder = Folder::new();
    folder.record(&["a", "b", "c"]);
    recent::forget(&folder.file(), "b").unwrap();
    assert_eq!(folder.record(&[]), ["c", "a"]);
    // What is not there changes nothing.
    recent::forget(&folder.file(), "z").unwrap();
    assert_eq!(folder.record(&[]), ["c", "a"]);
}

#[test]
fn forgetting_what_cannot_be_written_is_said_so() {
    let folder = Folder::new();
    folder.record(&["a"]);
    // A folder where the new file would go stops the writing.
    fs::create_dir(folder.file().with_extension("toml.new")).unwrap();
    assert!(recent::forget(&folder.file(), "a").is_err());
    assert_eq!(folder.record(&[]), ["a"]);
}

#[test]
fn a_damaged_file_is_started_again() {
    let folder = Folder::new();
    folder.record(&["a"]);
    fs::write(folder.file(), "not a list").unwrap();
    assert!(recent::load(&folder.file()).is_empty());
    assert_eq!(folder.record(&["b"]), ["b"]);
}

#[test]
fn a_file_that_cannot_be_written_is_said_so() {
    let folder = Folder::new();
    fs::create_dir_all(folder.file()).unwrap();
    assert!(recent::record(&folder.file(), Destination::new("a", "", "")).is_err());
}

#[cfg(unix)]
#[test]
fn only_the_owner_reads_the_file() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new();
    folder.record(&["a"]);
    let mode = fs::metadata(folder.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
