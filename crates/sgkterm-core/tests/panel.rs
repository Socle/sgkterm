// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lists of what the vault keeps and of the keys of the user.

use std::path::PathBuf;

use sgkterm_core::{
    i18n::Language,
    key_files::KeyInfo,
    panel::{Panel, key_rows, vault_rows},
    vault::SecretId,
};

fn panel(count: usize) -> Panel {
    let entries: Vec<_> = (0..count)
        .map(|rank| SecretId::Password(format!("user{rank}@server")))
        .collect();
    Panel::new(vault_rows(Language::English, &entries))
}

#[test]
fn the_selection_goes_round() {
    let mut list = panel(3);
    assert_eq!(list.selected(), Some(0));
    list.previous();
    assert_eq!(list.selected(), Some(2));
    list.next();
    list.next();
    assert_eq!(list.selected(), Some(1));
    list.select(2);
    list.select(9);
    assert_eq!(list.selected(), Some(2));
}

#[test]
fn an_empty_list_selects_nothing() {
    let mut list = panel(0);
    list.next();
    list.previous();
    assert_eq!(list.selected(), None);
    assert_eq!(list.request_removal(), None);
    assert!(!list.armed());
}

#[test]
fn removing_takes_two_requests_on_the_same_row() {
    let mut list = panel(2);
    assert_eq!(list.request_removal(), None);
    assert!(list.armed());
    list.next();
    assert!(!list.armed());
    assert_eq!(list.request_removal(), None);
    assert_eq!(list.request_removal(), Some(1));
    assert!(!list.armed());
    list.request_removal();
    list.withdraw();
    assert!(!list.armed());
}

#[test]
fn the_selection_stays_within_new_rows() {
    let mut list = panel(3);
    list.select(2);
    list.request_removal();
    list.replace(panel(2).rows);
    assert_eq!((list.selected(), list.armed()), (Some(1), false));
    list.replace(Vec::new());
    assert_eq!(list.selected(), None);
}

#[test]
fn the_entries_of_the_vault_say_what_they_are() {
    let entries = [
        SecretId::Password("alice@server\u{1b}".to_owned()),
        SecretId::Passphrase(PathBuf::from("/home/test/.ssh/id")),
    ];
    let rows = vault_rows(Language::French, &entries);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].detail.as_str()),
        ("alice@server", "Mot de passe")
    );
    assert_eq!(rows[1].title, "/home/test/.ssh/id");
    assert_eq!(rows[1].detail, "Phrase secrète");
}

#[test]
fn the_keys_show_their_name_and_identity() {
    let key = |encrypted, comment: &str| KeyInfo {
        file: PathBuf::from("/home/test/.ssh/id_work"),
        algorithm: "ssh-ed25519".to_owned(),
        fingerprint: "SHA256:abc".to_owned(),
        comment: comment.to_owned(),
        encrypted,
        public: "ssh-ed25519 AAAA me".to_owned(),
    };
    let rows = key_rows(Language::English, &[key(true, "me"), key(false, "")]);
    assert_eq!(rows[0].title, "id_work");
    assert_eq!(rows[0].detail, "ssh-ed25519 · me · protected\nSHA256:abc");
    assert_eq!(rows[1].detail, "ssh-ed25519 · unprotected\nSHA256:abc");
}
