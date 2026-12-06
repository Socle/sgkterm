// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Identities and the files given to someone else: they stay with their owner.
//! Every name is invented.

use std::collections::BTreeSet;

use sgkterm_core::{
    inventory::{
        Bundle, FolderId, Identity, Import, NewServer, Organisation, Selection, ServerSettings,
    },
    snippets::Snippets,
};

fn with_identities() -> Organisation {
    let mut organisation = Organisation::default();
    organisation
        .add_identity(Identity {
            name: "alice".to_owned(),
            user: Some("alice".to_owned()),
            key_file: Some("~/keys/alice".to_owned()),
            ..Identity::default()
        })
        .unwrap();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(
            folder,
            Identity {
                name: "local".to_owned(),
                user: Some("operator".to_owned()),
                ..Identity::default()
            },
        )
        .unwrap();
    let named = ServerSettings {
        identity: Some("alice".to_owned()),
        user: Some("carol".to_owned()),
        ..ServerSettings::default()
    };
    organisation
        .set_folder_settings(folder, named.clone())
        .unwrap();
    let web = organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder,
            settings: named,
            ..NewServer::default()
        })
        .unwrap();
    organisation
        .add_server_identity(
            &sgkterm_core::inventory::ServerId::Manual(web),
            Identity {
                name: "rescue".to_owned(),
                user: Some("root".to_owned()),
                ..Identity::default()
            },
        )
        .unwrap();
    organisation
}

#[test]
fn a_file_given_away_carries_no_identity_nor_the_name_of_one() {
    let organisation = with_identities();
    let snippets = Snippets::default();
    let everything = Selection::everything(&organisation, &snippets);
    let bundle = Bundle::of(&organisation, &snippets, &everything);
    let held = bundle.organisation;
    assert!(held.identities().is_empty());
    for folder in held.folders() {
        assert!(folder.identities.is_empty());
        assert_eq!(folder.settings.identity, None);
        // An account is an identity, so it goes no more than they do.
        assert_eq!(folder.settings.user, None);
    }
    for server in held.servers() {
        assert!(server.identities.is_empty());
        assert_eq!(server.settings.identity, None);
    }
}

#[test]
fn what_is_read_never_brings_an_identity_in() {
    // A file written by hand, or by a version that did carry them.
    let mut file = with_identities();
    file.add_identity(Identity {
        name: "sneaky".to_owned(),
        user: Some("root".to_owned()),
        ..Identity::default()
    })
    .unwrap();
    let bundle = Bundle {
        organisation: file,
        snippets: Snippets::default(),
    };
    for risky in [false, true] {
        let mut mine = Organisation::default();
        let mut snippets = Snippets::default();
        let import = Import {
            risky,
            ..Import::everything(&bundle)
        };
        bundle
            .merge(&import, &BTreeSet::new(), &mut mine, &mut snippets)
            .unwrap();
        assert!(mine.identities().is_empty(), "risky {risky}");
        for folder in mine.folders() {
            assert!(folder.identities.is_empty());
            assert_eq!(folder.settings.identity, None, "risky {risky}");
        }
        for server in mine.servers() {
            assert_eq!(server.settings.identity, None, "risky {risky}");
        }
    }
}

#[test]
fn what_is_read_leaves_the_identities_of_its_reader_alone() {
    let bundle = Bundle {
        organisation: with_identities(),
        snippets: Snippets::default(),
    };
    let mut mine = Organisation::default();
    mine.add_identity(Identity {
        name: "mine".to_owned(),
        ..Identity::default()
    })
    .unwrap();
    let mut snippets = Snippets::default();
    let import = Import::everything(&bundle);
    bundle
        .merge(&import, &BTreeSet::new(), &mut mine, &mut snippets)
        .unwrap();
    assert_eq!(mine.identities().len(), 1);
    assert_eq!(mine.identities()[0].name, "mine");
}
