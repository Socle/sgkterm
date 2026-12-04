// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The private keys of the user: listing and creating them.

use std::{fs, path::Path};

use russh::keys::{self, HashAlg, PrivateKey, ssh_key::LineEnding};
use sgkterm_core::{
    key_files::{KeyError, generate, list},
    ssh::Secret,
};

fn fingerprint(file: &Path, passphrase: Option<&str>) -> String {
    keys::load_secret_key(file, passphrase)
        .unwrap()
        .public_key()
        .fingerprint(HashAlg::Sha256)
        .to_string()
}

#[test]
fn creates_an_ed25519_key_and_its_public_part() {
    let folder = tempfile::tempdir().unwrap();
    let ssh = folder.path().join(".ssh");
    let key = generate(&ssh, "id_new", "alice@laptop", None).unwrap();
    assert_eq!(key.file, ssh.join("id_new"));
    assert_eq!(key.algorithm, "ssh-ed25519");
    assert_eq!(key.comment, "alice@laptop");
    assert!(!key.encrypted);
    assert_eq!(key.fingerprint, fingerprint(&key.file, None));
    let public = fs::read_to_string(ssh.join("id_new.pub")).unwrap();
    assert_eq!(public, format!("{}\n", key.public));
    assert!(public.starts_with("ssh-ed25519 ") && public.contains("alice@laptop"));
}

#[test]
fn a_passphrase_protects_the_private_key() {
    let folder = tempfile::tempdir().unwrap();
    let passphrase = Secret::from("phrase");
    let key = generate(folder.path(), "locked", "", Some(&passphrase)).unwrap();
    assert!(key.encrypted);
    assert!(keys::load_secret_key(&key.file, None).is_err_or_encrypted());
    assert_eq!(key.fingerprint, fingerprint(&key.file, Some("phrase")));
}

trait Locked {
    fn is_err_or_encrypted(&self) -> bool;
}

impl Locked for Result<PrivateKey, keys::Error> {
    fn is_err_or_encrypted(&self) -> bool {
        self.as_ref().map_or(true, PrivateKey::is_encrypted)
    }
}

#[cfg(unix)]
#[test]
fn the_private_key_is_for_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;

    let folder = tempfile::tempdir().unwrap();
    let ssh = folder.path().join("new");
    let key = generate(&ssh, "id", "", None).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&key.file), 0o600);
    assert_eq!(mode(&ssh), 0o700);
}

#[test]
fn never_replaces_a_file() {
    let folder = tempfile::tempdir().unwrap();
    for existing in ["taken", "half.pub"] {
        fs::write(folder.path().join(existing), "precious").unwrap();
    }
    for name in ["taken", "half"] {
        assert_eq!(
            generate(folder.path(), name, "", None),
            Err(KeyError::Exists),
            "{name}"
        );
    }
    assert_eq!(
        fs::read_to_string(folder.path().join("taken")).unwrap(),
        "precious"
    );
    assert!(!folder.path().join("half").exists());
}

#[test]
fn a_name_is_a_file_name_of_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["", "..", "a/b", ".hidden", "x.pub", "  ", "a\nb"] {
        assert_eq!(
            generate(folder.path(), name, "", None),
            Err(KeyError::Name),
            "{name:?}"
        );
    }
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn a_comment_is_one_line() {
    let folder = tempfile::tempdir().unwrap();
    let key = generate(folder.path(), "id", "a\nb\u{1b}", None).unwrap();
    assert_eq!(key.comment, "ab");
}

#[test]
fn lists_the_private_keys_of_a_folder() {
    let folder = tempfile::tempdir().unwrap();
    generate(folder.path(), "b_plain", "me", None).unwrap();
    generate(folder.path(), "a_locked", "", Some(&Secret::from("p"))).unwrap();
    // A key without its public file is still a key.
    let lone = generate(folder.path(), "c_lone", "alone", None).unwrap();
    fs::remove_file(folder.path().join("c_lone.pub")).unwrap();
    for (name, content) in [
        ("known_hosts", "host ssh-ed25519 AAAA"),
        ("config", "Host x"),
        ("notes.pub", "ssh-ed25519 AAAA"),
    ] {
        fs::write(folder.path().join(name), content).unwrap();
    }
    fs::create_dir(folder.path().join("sub")).unwrap();

    let found = list(folder.path());
    let names: Vec<_> = found
        .iter()
        .map(|key| key.file.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["a_locked", "b_plain", "c_lone"]);
    assert_eq!(found[2].public, lone.public);
    assert!(found[0].encrypted && !found[1].encrypted);
    assert_eq!(found[1].comment, "me");
    assert!(list(&folder.path().join("absent")).is_empty());
}

#[test]
fn a_comment_changed_in_the_public_file_is_shown() {
    let folder = tempfile::tempdir().unwrap();
    let key = generate(folder.path(), "id", "old", None).unwrap();
    let text = PrivateKey::from_openssh(fs::read_to_string(&key.file).unwrap())
        .unwrap()
        .to_openssh(LineEnding::LF)
        .unwrap();
    fs::write(&key.file, text.as_bytes()).unwrap();
    let public = fs::read_to_string(folder.path().join("id.pub")).unwrap();
    fs::write(
        folder.path().join("id.pub"),
        public.replace("old", "renamed"),
    )
    .unwrap();
    assert_eq!(list(folder.path())[0].comment, "renamed");
}
