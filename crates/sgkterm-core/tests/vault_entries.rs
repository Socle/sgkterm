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
    Dialog::add_password(Language::English, &catalog, "")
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

#[test]
fn the_password_of_sudo_is_for_that_user_and_has_no_server() {
    assert_eq!(
        added(&[" alice ", "open sesame", "open sesame"]),
        Some((
            SecretId::Sudo("alice".to_owned()),
            Secret::from("open sesame")
        ))
    );
}

#[test]
fn the_account_proposed_is_already_typed() {
    let catalog = Catalog::new(&Inventory::default(), &Organisation::default());
    let dialog = Dialog::add_password(Language::English, &catalog, "bob");
    assert_eq!(dialog.fields[0].input.text(), "bob");
}

#[test]
fn what_cannot_be_kept_is_said_and_nothing_is_taken() {
    for texts in [
        ["", "pw", "pw"],
        ["al ice", "pw", "pw"],
        ["alice@web", "pw", "pw"],
        ["alice", "", ""],
        ["alice", "pw", "pq"],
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
fn the_passwords_are_hidden_and_the_dialog_says_what_it_is_for() {
    let dialog = add_password();
    let hidden: Vec<bool> = dialog.fields.iter().map(|f| f.input.masked).collect();
    assert_eq!(hidden, [false, true, true]);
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
