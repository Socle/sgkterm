// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lists of what the vault keeps and of the keys of the user.

use std::{collections::BTreeMap, path::PathBuf};

use sgkterm_core::{
    i18n::Language,
    key_files::KeyInfo,
    panel::{Panel, VaultGroup, key_rows, vault_list},
    vault::SecretId,
};

fn panel(count: usize) -> Panel {
    let entries: Vec<_> = (0..count)
        .map(|rank| SecretId::Password(format!("user{rank}@server")))
        .collect();
    Panel::new(vault_list(Language::English, &entries, |_| None, &BTreeMap::new(), "").1)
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

fn kept() -> Vec<SecretId> {
    let inventory = |place: &str, account: &str| SecretId::Inventory {
        place: place.to_owned(),
        account: account.to_owned(),
    };
    vec![
        SecretId::Sudo("alice".to_owned()),
        SecretId::Passphrase(PathBuf::from("/home/test/.ssh/id")),
        inventory("manual:1", "bob"),
        SecretId::Password("carol@db.sgkterm.test:22\u{1b}".to_owned()),
        inventory("folder:2", "alice"),
    ]
}

fn named(place: &str) -> Option<String> {
    match place {
        "manual:1" => Some("web.sgkterm.test".to_owned()),
        "folder:2" => Some("Lab/Runners".to_owned()),
        _ => None,
    }
}

/// What a password is for comes first, the account under it, kind by kind.
#[test]
fn the_vault_lists_what_it_keeps_by_kind() {
    let (entries, rows) = vault_list(Language::English, &kept(), named, &BTreeMap::new(), "");
    let said: Vec<_> = rows
        .iter()
        .map(|row| (row.group, row.title.as_str(), row.detail.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            // Folders and servers are identities: one list, by name.
            (Some(VaultGroup::Servers), "db.sgkterm.test:22", "carol"),
            (Some(VaultGroup::Folders), "Lab/Runners", "alice"),
            (Some(VaultGroup::Servers), "web.sgkterm.test", "bob"),
            (
                Some(VaultGroup::Sudo),
                "alice",
                "As the folders and servers say"
            ),
            (Some(VaultGroup::Keys), "id", "/home/test/.ssh/id"),
        ]
    );
    // Each line still stands for its own secret.
    assert_eq!(entries[1], kept()[4]);
    assert_eq!(entries[2], kept()[2]);
}

#[test]
fn the_vault_is_searched_by_words() {
    let found = |query: &str| -> Vec<String> {
        let (entries, rows) =
            vault_list(Language::English, &kept(), named, &BTreeMap::new(), query);
        assert_eq!(entries.len(), rows.len());
        rows.into_iter().map(|row| row.title).collect()
    };
    assert_eq!(found("WEB bob"), ["web.sgkterm.test"]);
    assert_eq!(found("runners"), ["Lab/Runners"]);
    assert_eq!(found("sudo"), ["alice"]);
    assert!(found("nothing").is_empty());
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

#[test]
fn a_password_of_sudo_says_where_it_is_offered() {
    use sgkterm_core::inventory::SudoScope;
    let scopes = BTreeMap::from([(
        "alice".to_owned(),
        SudoScope::Targets {
            tags: vec!["db".to_owned(), "prod".to_owned()],
            servers: Vec::new(),
        },
    )]);
    let (_, rows) = vault_list(Language::English, &kept(), named, &scopes, "");
    let sudo = rows.iter().find(|row| row.group == Some(VaultGroup::Sudo));
    assert_eq!(sudo.unwrap().detail, "Tags and servers: db, prod");
    let off = BTreeMap::from([("alice".to_owned(), SudoScope::Off)]);
    let (_, rows) = vault_list(Language::English, &kept(), named, &off, "");
    let sudo = rows.iter().find(|row| row.group == Some(VaultGroup::Sudo));
    assert_eq!(sudo.unwrap().detail, "Not offered");
}
