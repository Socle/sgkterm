// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Adding a password to the vault: a login at a server, or the password of
//! `sudo` with the servers it is offered on. Every name is invented.

use sgkterm_core::{
    dialog::{Dialog, Target},
    i18n::Language,
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation, ServerId, SudoScope},
    vault::SecretId,
};

fn catalog() -> Catalog {
    let mut organisation = Organisation::default();
    for (name, tags) in [("web", vec!["front"]), ("db", vec!["Critical", "back"])] {
        let id = organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder: FolderId::ROOT,
                ..NewServer::default()
            })
            .unwrap();
        let tags: Vec<String> = tags.into_iter().map(str::to_owned).collect();
        organisation.set_tags(&ServerId::Manual(id), &tags).unwrap();
    }
    Catalog::new(&Inventory::default(), &organisation)
}

fn form() -> Dialog {
    Dialog::add_password(Language::English, &catalog())
}

fn type_into(form: &mut Dialog, rank: usize, text: &str) {
    form.focus(Target::Field(rank));
    form.field_mut().unwrap().insert(text);
    form.edited();
}

fn passwords(form: &mut Dialog) {
    type_into(form, 2, "s3cret-value");
    type_into(form, 3, "s3cret-value");
}

fn choose(form: &mut Dialog, rank: usize, option: &str) {
    for _ in 0..form.choices[rank].options.len() {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!("no option {option}: {:?}", form.choices[rank].options);
}

fn tag(form: &mut Dialog, text: &str) {
    form.focus(Target::Tags);
    form.field_mut().unwrap().insert(text);
    form.edited();
    form.submit();
}

#[test]
fn a_login_asks_for_a_server_and_no_scope() {
    let mut form = form();
    assert_eq!(
        form.widgets(),
        [
            Target::Field(0),
            Target::Choice(0),
            Target::Field(1),
            Target::Field(2),
            Target::Field(3)
        ]
    );
    type_into(&mut form, 0, "alice");
    passwords(&mut form);
    // Without a server, it is no login.
    assert!(form.kept_password(Language::English).is_none());
    assert!(form.error.is_some());
    type_into(&mut form, 1, "web.example.test:2222");
    let kept = form.kept_password(Language::English).expect("kept");
    assert!(matches!(kept.id, SecretId::Password(account) if account.starts_with("alice@")));
    assert_eq!(kept.scope, None);
}

#[test]
fn a_sudo_password_has_no_server_and_goes_everywhere_by_default() {
    let mut form = form();
    choose(&mut form, 0, "Answer sudo");
    assert_eq!(
        form.widgets(),
        [
            Target::Field(0),
            Target::Choice(0),
            Target::Choice(1),
            Target::Field(2),
            Target::Field(3)
        ]
    );
    type_into(&mut form, 0, "alice");
    passwords(&mut form);
    let kept = form.kept_password(Language::English).expect("kept");
    assert_eq!(kept.id, SecretId::Sudo("alice".to_owned()));
    assert_eq!(kept.scope, Some(SudoScope::Everywhere));
}

#[test]
fn a_sudo_password_for_tags_takes_existing_tags_only() {
    let mut form = form();
    choose(&mut form, 0, "Answer sudo");
    choose(&mut form, 1, "Chosen tags and servers");
    assert!(form.widgets().contains(&Target::Tags));
    type_into(&mut form, 0, "alice");
    passwords(&mut form);
    // At least one tag.
    assert!(form.kept_password(Language::English).is_none());
    // Only those that exist, in the spelling in use.
    tag(&mut form, "unknown");
    assert!(form.error.is_some());
    assert!(form.tags.as_ref().unwrap().chips.is_empty());
    // What is refused stays typed until it is let go of.
    assert!(form.dismiss_typing());
    tag(&mut form, "CRITICAL");
    tag(&mut form, "front");
    let kept = form.kept_password(Language::English).expect("kept");
    assert_eq!(kept.id, SecretId::Sudo("alice".to_owned()));
    assert_eq!(
        kept.scope,
        Some(SudoScope::Targets {
            tags: vec!["Critical".to_owned(), "front".to_owned()],
            servers: Vec::new()
        })
    );
}

#[test]
fn without_any_tag_in_use_a_sudo_password_can_only_go_everywhere() {
    let empty = Catalog::new(&Inventory::default(), &Organisation::default());
    let mut form = Dialog::add_password(Language::English, &empty);
    choose(&mut form, 0, "Answer sudo");
    assert_eq!(form.choices[1].options.len(), 1);
    assert!(!form.widgets().contains(&Target::Tags));
}

#[test]
fn the_account_is_checked_whatever_the_use() {
    for sudo in [false, true] {
        let mut form = form();
        if sudo {
            choose(&mut form, 0, "Answer sudo");
        }
        type_into(&mut form, 0, "al ice");
        passwords(&mut form);
        assert!(form.kept_password(Language::English).is_none());
        assert!(form.error.is_some());
    }
}

#[test]
fn another_scope_can_be_given_without_a_new_password() {
    let catalog = catalog();
    let mut form = Dialog::change_kept_sudo(Language::English, "alice", None, &catalog);
    assert_eq!(
        form.widgets(),
        [Target::Field(0), Target::Field(1), Target::Choice(0)]
    );
    // Nothing typed keeps the password; the scope is the one shown.
    let (secret, scope) = form.kept_sudo_change(Language::English).unwrap();
    assert!(secret.is_none());
    assert_eq!(scope, SudoScope::Everywhere);
    choose(&mut form, 0, "Not offered");
    let (_, scope) = form.kept_sudo_change(Language::English).unwrap();
    assert_eq!(scope, SudoScope::Off);
}

#[test]
fn the_tags_of_a_scope_are_shown_and_can_be_changed() {
    let catalog = catalog();
    let now = SudoScope::Targets {
        tags: vec!["front".to_owned()],
        servers: Vec::new(),
    };
    let mut form = Dialog::change_kept_sudo(Language::English, "alice", Some(&now), &catalog);
    assert!(form.widgets().contains(&Target::Tags));
    tag(&mut form, "back");
    type_into(&mut form, 0, "again-one");
    // Both fields must agree once a password is typed.
    assert!(form.kept_sudo_change(Language::English).is_none());
    type_into(&mut form, 1, "again-one");
    let (secret, scope) = form.kept_sudo_change(Language::English).unwrap();
    assert!(secret.is_some());
    assert_eq!(
        scope,
        SudoScope::Targets {
            tags: vec!["front".to_owned(), "back".to_owned()],
            servers: Vec::new()
        }
    );
}

#[test]
fn a_sudo_password_can_be_offered_on_chosen_servers() {
    let mut form = form();
    choose(&mut form, 0, "Answer sudo");
    choose(&mut form, 1, "Chosen tags and servers");
    type_into(&mut form, 0, "alice");
    passwords(&mut form);
    // A server is chosen by its name after an @; one that does not exist is
    // refused.
    tag(&mut form, "@nothing");
    assert!(form.error.is_some());
    assert!(form.dismiss_typing());
    tag(&mut form, "@DB");
    tag(&mut form, "front");
    let kept = form.kept_password(Language::English).expect("kept");
    assert_eq!(
        kept.scope,
        Some(SudoScope::Targets {
            tags: vec!["front".to_owned()],
            servers: vec![ServerId::Manual(3)],
        })
    );
}

#[test]
fn the_servers_of_a_scope_are_shown_when_it_is_changed() {
    let catalog = catalog();
    let now = SudoScope::Targets {
        tags: Vec::new(),
        servers: vec![ServerId::Manual(2)],
    };
    let mut form = Dialog::change_kept_sudo(Language::English, "alice", Some(&now), &catalog);
    let (_, scope) = form.kept_sudo_change(Language::English).unwrap();
    assert_eq!(scope, now);
}
