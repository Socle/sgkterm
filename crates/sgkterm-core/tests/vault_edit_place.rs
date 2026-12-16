// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A line of the vault stands for an identity, a folder or a server: it opens
//! the form of that identity, folder or server, as the lists do, and not only
//! the password. Every name is invented.

use std::path::PathBuf;

use sgkterm_core::{
    dialog::Dialog,
    i18n::{Language, Text},
    inventory::{Catalog, FolderId, Identity, Inventory, NewServer, Organisation},
    ssh::{Defaults, Delegation, SshConfig},
};

fn defaults(organisation: &Organisation, home: &std::path::Path) -> Defaults {
    let config = SshConfig::load(&home.join(".ssh/config"), home).unwrap();
    Defaults {
        user: "alice".to_owned(),
        home: home.to_path_buf(),
        agent: Some(PathBuf::from("/run/agent")),
        config,
        delegation: Delegation::Never,
        directory: Inventory::default().keys(),
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), organisation),
    }
}

#[test]
fn a_line_of_an_identity_opens_the_whole_identity() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".ssh")).unwrap();
    let mut organisation = Organisation::default();
    organisation
        .add_identity(Identity {
            name: "ops".to_owned(),
            user: Some("alice".to_owned()),
            ..Identity::default()
        })
        .unwrap();
    let id = organisation.identity_ids()[0];
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    let server = organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder: FolderId::ROOT,
            ..NewServer::default()
        })
        .unwrap();
    let defaults = defaults(&organisation, home.path());
    let language = Language::English;

    let identity = Dialog::edit_place(language, &format!("identity:{id}"), &defaults).unwrap();
    assert_eq!(identity.title, language.text(Text::EditIdentity));
    // The name and the account are fields of the form, not only a password.
    assert!(identity.fields.len() > 2);

    let folder = Dialog::edit_place(language, &format!("folder:{}", folder.0), &defaults).unwrap();
    assert_eq!(folder.title, language.text(Text::EditFolder));

    let server = Dialog::edit_place(language, &format!("manual:{server}"), &defaults).unwrap();
    assert_eq!(server.title, language.text(Text::EditServer));

    // What is gone, or is no place, opens nothing.
    assert!(Dialog::edit_place(language, "identity:99", &defaults).is_none());
    assert!(Dialog::edit_place(language, "manual:99", &defaults).is_none());
    assert!(Dialog::edit_place(language, "elsewhere", &defaults).is_none());
}

#[test]
fn an_identity_made_from_the_vault_belongs_to_a_folder_or_a_server() {
    let language = Language::English;
    let empty = Catalog::new(&Inventory::default(), &Organisation::default());
    // Nothing to give it to.
    assert!(Dialog::add_linked_identity(language, &empty).is_none());

    let mut organisation = Organisation::default();
    organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder: FolderId::ROOT,
            ..NewServer::default()
        })
        .unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    let form = Dialog::add_linked_identity(language, &catalog).unwrap();
    let places = &form
        .choices
        .iter()
        .find(|choice| choice.label == language.text(Text::DefinedForLabel))
        .unwrap()
        .options;
    assert!(!places.contains(&language.text(Text::WholeOrganisation).to_owned()));
    assert_eq!(places.len(), 2);
    assert!(places.iter().any(|place| place.contains("web")));
    assert!(places.iter().any(|place| place.contains("prod")));
    // The password of the identity answers sudo too, and the form says so.
    assert!(form.body.join(" ").contains("sudo"));
}
