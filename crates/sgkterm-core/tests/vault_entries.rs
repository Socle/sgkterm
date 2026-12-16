// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing a password into the vault by hand.

use sgkterm_core::{
    dialog::Dialog,
    i18n::Language,
    inventory::{Catalog, Inventory, Organisation},
    ssh::Secret,
    vault::SecretId,
};

fn add_password() -> Dialog {
    let catalog = Catalog::new(&Inventory::default(), &Organisation::default());
    Dialog::add_password(Language::English, &catalog)
}

fn typed(mut dialog: Dialog, texts: &[&str]) -> Dialog {
    for (field, text) in dialog.fields.iter_mut().zip(texts) {
        field.input.preset(text);
    }
    dialog
}

fn added(texts: &[&str]) -> Option<(SecretId, Secret)> {
    let kept = typed(add_password(), texts).kept_password(Language::English)?;
    Some((kept.id, kept.secret))
}

/// The same, for the password of `sudo`.
fn added_for_sudo(texts: &[&str]) -> Option<(SecretId, Secret)> {
    let mut dialog = typed(add_password(), texts);
    dialog.cycle_choice(0, true);
    let kept = dialog.kept_password(Language::English)?;
    Some((kept.id, kept.secret))
}

#[test]
fn the_password_of_sudo_is_for_that_user_and_has_no_server() {
    assert_eq!(
        added_for_sudo(&[" alice ", "", "open sesame", "open sesame"]),
        Some((
            SecretId::Sudo("alice".to_owned()),
            Secret::from("open sesame")
        ))
    );
}

#[test]
fn with_a_server_it_is_named_as_a_session_names_it() {
    for (server, account) in [
        ("web.example.test", "alice@web.example.test"),
        (" web.example.test:22 ", "alice@web.example.test"),
        ("web.example.test:2222", "alice@web.example.test:2222"),
    ] {
        let (id, _) = added(&["alice", server, "pw", "pw"]).unwrap();
        assert_eq!(id, SecretId::Password(account.to_owned()));
    }
}

#[test]
fn what_cannot_be_kept_is_said_and_nothing_is_taken() {
    for texts in [
        ["", "", "pw", "pw"],
        ["al ice", "web.example.test", "pw", "pw"],
        ["alice@web", "web.example.test", "pw", "pw"],
        ["alice", "not a server", "pw", "pw"],
        // A login needs its server.
        ["alice", "", "pw", "pw"],
        ["alice", "web.example.test", "", ""],
        ["alice", "web.example.test", "pw", "pq"],
    ] {
        let mut dialog = typed(add_password(), &texts);
        assert!(
            dialog.kept_password(Language::English).is_none(),
            "{texts:?}"
        );
        assert!(dialog.error.is_some(), "{texts:?}");
    }
}

#[test]
fn the_passwords_are_hidden_and_the_dialog_says_what_each_choice_does() {
    let dialog = add_password();
    let hidden: Vec<bool> = dialog.fields.iter().map(|f| f.input.masked).collect();
    assert_eq!(hidden, [false, false, true, true]);
    assert!(dialog.body.join(" ").contains("sudo"));
}

#[test]
fn a_kept_password_can_be_changed() {
    let id = SecretId::Sudo("alice".to_owned());
    let mut dialog = typed(
        Dialog::change_kept_password(Language::English, &id),
        &["new one", "new one"],
    );
    assert!(dialog.body.join(" ").contains("alice"));
    assert_eq!(
        dialog.new_kept_value(Language::English),
        Some(Secret::from("new one"))
    );
    let mut wrong = typed(
        Dialog::change_kept_password(Language::English, &id),
        &["new one", "other"],
    );
    assert_eq!(wrong.new_kept_value(Language::English), None);
    assert!(wrong.error.is_some());
}
