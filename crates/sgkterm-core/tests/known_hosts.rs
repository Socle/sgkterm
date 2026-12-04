// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the known hosts files say of the key a server presents.

use std::{fs, path::PathBuf};

use russh::keys::{Algorithm, PublicKey};
use sgkterm_core::ssh::{HostKeyVerdict, KnownHosts};

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGu4atogfzpQlZDotFKmXIAH6jfHwHuVfqBNRTpiBhja";
const OTHER: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBGEMafFEgO6wJJBtQ9pSCBBfYYEF/2HWWrPMXSCApCMHFEH0jNdwnoh6osp8Nvz1ZphBAgWhbZhCn4hHBHOgsgU=";
/// `server.sgkterm.test` with `KEY`, hashed by `ssh-keygen -H`.
const HASHED: &str = "|1|VzjAtmrtWyiTywoM4zjsAaHANAY=|pu0Z4hvSCuU1fozbtwKWPt4dtRM= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGu4atogfzpQlZDotFKmXIAH6jfHwHuVfqBNRTpiBhja";
const HOST: &str = "server.sgkterm.test";

fn key(text: &str) -> PublicKey {
    PublicKey::from_openssh(text).unwrap()
}

struct Files {
    _folder: tempfile::TempDir,
    known: KnownHosts,
    user: PathBuf,
    own: PathBuf,
}

fn files(content: &str) -> Files {
    let folder = tempfile::tempdir().unwrap();
    let user = folder.path().join("known_hosts");
    let own = folder.path().join("sgkterm/known_hosts");
    fs::write(&user, content).unwrap();
    let known = KnownHosts {
        read: vec![user.clone(), folder.path().join("absent")],
        write: own.clone(),
    };
    Files {
        _folder: folder,
        known,
        user,
        own,
    }
}

fn verdict(content: &str, host: &str, port: u16, presented: &str) -> HostKeyVerdict {
    files(content)
        .known
        .check(host, port, &key(presented))
        .unwrap()
}

#[test]
fn a_server_without_an_entry_is_unknown() {
    let content = format!("other.sgkterm.test {KEY}\n");
    assert_eq!(verdict(&content, HOST, 22, KEY), HostKeyVerdict::Unknown);
}

#[test]
fn a_recorded_key_is_trusted() {
    let content = format!("# a comment\n\n{HOST},alias {KEY} comment here\n");
    assert_eq!(verdict(&content, HOST, 22, KEY), HostKeyVerdict::Trusted);
    assert_eq!(verdict(&content, "alias", 22, KEY), HostKeyVerdict::Trusted);
    assert_eq!(
        verdict(&content, "SERVER.SGKterm.Test", 22, KEY),
        HostKeyVerdict::Trusted
    );
}

#[test]
fn another_key_is_a_change_located_in_its_file() {
    let setup = files(&format!("# first\n{HOST} {KEY}\n"));
    let verdict = setup.known.check(HOST, 22, &key(OTHER)).unwrap();
    assert_eq!(
        verdict,
        HostKeyVerdict::Changed {
            file: setup.user.clone(),
            line: 2
        }
    );
}

#[test]
fn one_matching_entry_among_several_is_enough() {
    let content = format!("{HOST} {OTHER}\n{HOST} {KEY}\n");
    assert_eq!(verdict(&content, HOST, 22, KEY), HostKeyVerdict::Trusted);
}

#[test]
fn a_revoked_key_wins_over_a_recorded_one() {
    let content = format!("{HOST} {KEY}\n@revoked *.sgkterm.test {KEY}\n");
    assert!(matches!(
        verdict(&content, HOST, 22, KEY),
        HostKeyVerdict::Revoked { line: 2, .. }
    ));
    // A revocation of one key says nothing of the others.
    let only = format!("@revoked {HOST} {OTHER}\n");
    assert_eq!(verdict(&only, HOST, 22, KEY), HostKeyVerdict::Unknown);
}

#[test]
fn certificate_authorities_are_not_taken_as_keys() {
    let content = format!("@cert-authority {HOST} {OTHER}\n");
    assert_eq!(verdict(&content, HOST, 22, KEY), HostKeyVerdict::Unknown);
}

#[test]
fn reads_hashed_names() {
    assert_eq!(verdict(HASHED, HOST, 22, KEY), HostKeyVerdict::Trusted);
    assert_eq!(
        verdict(HASHED, "other.sgkterm.test", 22, KEY),
        HostKeyVerdict::Unknown
    );
    assert!(matches!(
        verdict(HASHED, HOST, 22, OTHER),
        HostKeyVerdict::Changed { .. }
    ));
}

#[test]
fn reads_patterns_and_their_exceptions() {
    let content = format!("*.sgkterm.test,!bad.sgkterm.test,web?.example {KEY}\n");
    for host in [HOST, "web1.example"] {
        assert_eq!(verdict(&content, host, 22, KEY), HostKeyVerdict::Trusted);
    }
    for host in ["bad.sgkterm.test", "web12.example", "sgkterm.test"] {
        assert_eq!(verdict(&content, host, 22, KEY), HostKeyVerdict::Unknown);
    }
}

#[test]
fn another_port_has_its_own_entry() {
    let content = format!("[{HOST}]:2222 {KEY}\n");
    assert_eq!(verdict(&content, HOST, 2222, KEY), HostKeyVerdict::Trusted);
    assert_eq!(verdict(&content, HOST, 22, KEY), HostKeyVerdict::Unknown);
}

#[test]
fn an_accepted_key_is_recorded_in_the_file_of_sgkterm_only() {
    let setup = files("something.else ssh-ed25519 invalid");
    let presented = key(KEY);
    setup.known.record(HOST, 2222, &presented).unwrap();
    setup.known.record("second", 22, &presented).unwrap();
    assert_eq!(
        fs::read_to_string(&setup.own).unwrap(),
        format!("[{HOST}]:2222 {KEY}\nsecond {KEY}\n")
    );
    assert_eq!(
        fs::read_to_string(&setup.user).unwrap(),
        "something.else ssh-ed25519 invalid"
    );
    let verdict = setup.known.check(HOST, 2222, &presented).unwrap();
    assert_eq!(verdict, HostKeyVerdict::Trusted);
}

#[cfg(unix)]
#[test]
fn the_file_of_sgkterm_is_private() {
    use std::os::unix::fs::PermissionsExt;

    let setup = files("");
    setup.known.record(HOST, 22, &key(KEY)).unwrap();
    let mode = fs::metadata(&setup.own).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_record_starts_on_its_own_line() {
    let setup = files("");
    fs::create_dir_all(setup.own.parent().unwrap()).unwrap();
    fs::write(&setup.own, format!("first {KEY}")).unwrap();
    setup.known.record("second", 22, &key(KEY)).unwrap();
    for host in ["first", "second"] {
        let verdict = setup.known.check(host, 22, &key(KEY)).unwrap();
        assert_eq!(verdict, HostKeyVerdict::Trusted);
    }
}

#[test]
fn an_unreadable_file_is_an_error_not_an_unknown_server() {
    let folder = tempfile::tempdir().unwrap();
    let known = KnownHosts {
        read: vec![folder.path().to_path_buf()],
        write: folder.path().join("own"),
    };
    let error = known.check(HOST, 22, &key(KEY)).unwrap_err();
    assert!(error.to_string().contains(folder.path().to_str().unwrap()));
}

#[test]
fn lists_the_algorithms_recorded_for_a_server() {
    let content = format!("{HOST} {OTHER}\n{HOST} {KEY}\n{HOST} {KEY}\n");
    let algorithms = files(&content).known.algorithms(HOST, 22).unwrap();
    assert_eq!(algorithms, [key(OTHER).algorithm(), Algorithm::Ed25519]);
}
