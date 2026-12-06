// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Identities in `organisation.toml`: the version they need, what is read back,
//! what is refused. Every name is invented.

use std::fs;

use sgkterm_core::inventory::{
    FolderId, Identity, LoadError, MethodGroup, NewServer, Organisation, ServerSettings,
};

fn identity(name: &str, user: &str) -> Identity {
    Identity {
        name: name.to_owned(),
        user: Some(user.to_owned()),
        ..Identity::default()
    }
}

fn saved(organisation: &Organisation) -> String {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    organisation.save(&file).unwrap();
    fs::read_to_string(file).unwrap()
}

fn reloaded(organisation: &Organisation) -> Organisation {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    organisation.save(&file).unwrap();
    Organisation::load(&file).unwrap()
}

#[test]
fn without_identity_the_file_keeps_its_version() {
    let mut organisation = Organisation::default();
    organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    assert!(saved(&organisation).starts_with("version = 1\n"));
}

#[test]
fn any_identity_needs_version_13() {
    let mut global = Organisation::default();
    global.add_identity(identity("alice", "alice")).unwrap();
    assert!(saved(&global).starts_with("version = 13\n"));

    let mut local = Organisation::default();
    let folder = local.add_folder(FolderId::ROOT, "prod").unwrap();
    local
        .add_folder_identity(folder, identity("alice", "alice"))
        .unwrap();
    assert!(saved(&local).starts_with("version = 13\n"));

    let mut default_only = Organisation::default();
    let folder = default_only.add_folder(FolderId::ROOT, "prod").unwrap();
    default_only
        .set_folder_settings(
            folder,
            ServerSettings {
                identity: Some("gone".to_owned()),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    assert!(saved(&default_only).starts_with("version = 13\n"));
}

#[test]
fn identities_are_read_back_as_written() {
    let mut organisation = Organisation::default();
    organisation
        .add_identity(Identity {
            id: 0,
            name: "alice".to_owned(),
            user: Some("alice".to_owned()),
            methods: Some(vec![MethodGroup::Kerberos, MethodGroup::Password]),
            key_file: Some("~/keys/alice".to_owned()),
            colour: Some(sgkterm_core::inventory::AlertColour::Red),
            single_use: false,
            ..Identity::default()
        })
        .unwrap();
    organisation
        .add_identity(Identity {
            single_use: true,
            ..identity("rescue", "root")
        })
        .unwrap();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, identity("local", "operator"))
        .unwrap();
    organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                identity: Some("alice".to_owned()),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder,
            settings: ServerSettings {
                identity: Some("rescue".to_owned()),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let back = reloaded(&organisation);
    assert_eq!(back, organisation);
    assert_eq!(back.identities().len(), 2);
    assert_eq!(back.folder_identities(folder).unwrap().len(), 1);
}

#[test]
fn a_name_that_nothing_defines_is_kept() {
    let content = "version = 13\n[[folder]]\nid = 2\nname = \"a\"\nparent = 0\n\
                   [folder.settings]\nidentity = \"gone\"\n";
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    fs::write(&file, content).unwrap();
    let organisation = Organisation::load(&file).unwrap();
    assert_eq!(
        organisation
            .folder_settings(FolderId(2))
            .unwrap()
            .identity
            .as_deref(),
        Some("gone")
    );
}

#[test]
fn a_file_of_a_newer_version_is_refused_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    fs::write(&file, "version = 14\nsurprise = true\n").unwrap();
    assert_eq!(Organisation::load(&file), Err(LoadError::Newer));
}

#[test]
fn damaged_identities_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    let damaged = [
        // Twice the same name, whatever the case.
        "version = 13\n[[identity]]\nname = \"a\"\n[[identity]]\nname = \"A\"\n",
        // No name.
        "version = 13\n[[identity]]\nname = \"\"\n",
        // An account that cannot be used.
        "version = 13\n[[identity]]\nname = \"a\"\nuser = \"has space\"\n",
        // A surprise.
        "version = 13\n[[identity]]\nname = \"a\"\nsurprise = true\n",
        // A name that cannot stand in a setting.
        "version = 13\n[[folder]]\nid = 2\nname = \"f\"\nparent = 0\n\
         [folder.settings]\nidentity = \"a/b\"\n",
        // Twice the same name in a folder.
        "version = 13\n[[folder]]\nid = 2\nname = \"f\"\nparent = 0\n\
         [[folder.identity]]\nname = \"a\"\n[[folder.identity]]\nname = \"a\"\n",
    ];
    for content in damaged {
        fs::write(&file, content).unwrap();
        assert!(
            matches!(Organisation::load(&file), Err(LoadError::Damaged(_))),
            "{content:?}"
        );
    }
}

#[test]
fn an_identity_in_use_is_renamed_where_it_is_named() {
    let mut organisation = Organisation::default();
    organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    organisation.add_identity(identity("free", "bob")).unwrap();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                identity: Some("ALICE".to_owned()),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    // Renamed, what names it follows.
    organisation
        .replace_identity("alice", identity("alice2", "alice"))
        .unwrap();
    assert_eq!(
        organisation
            .folder_settings(folder)
            .unwrap()
            .identity
            .as_deref(),
        Some("alice2")
    );
    organisation
        .replace_identity("alice2", identity("alice", "alice"))
        .unwrap();
    // Same name: only what it sets changes; the case of the name too.
    organisation
        .replace_identity("alice", identity("Alice", "alice3"))
        .unwrap();
    // Unused: free to be renamed.
    organisation
        .replace_identity("free", identity("freed", "bob"))
        .unwrap();
    assert!(organisation.identities().iter().any(|i| i.name == "freed"));
}

#[test]
fn an_identity_keeps_its_number_whatever_it_is_called() {
    let mut organisation = Organisation::default();
    organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, identity("local", "operator"))
        .unwrap();
    let first = organisation.identity_id(None, "alice").unwrap();
    let second = organisation.identity_id(Some(folder), "local").unwrap();
    assert_ne!(first, second);
    // Renamed, and its account changed: still the same one.
    organisation
        .replace_identity("alice", identity("alice2", "someone"))
        .unwrap();
    assert_eq!(organisation.identity_id(None, "alice2"), Some(first));
    // A number is never given again after one is removed.
    organisation.remove_identity("alice2").unwrap();
    organisation
        .add_identity(identity("again", "alice"))
        .unwrap();
    let again = organisation.identity_id(None, "again").unwrap();
    assert!(!organisation.identity_ids().is_empty());
    assert_ne!(again, second);
}

#[test]
fn a_file_without_numbers_is_numbered_when_read() {
    let text = "version = 13\nnext_id = 100\n\n[[identity]]\nname = \"alice\"\n\n[[identity]]\nname = \"bob\"\n";
    let organisation = read(text).unwrap();
    let ids = organisation.identity_ids();
    assert_eq!(ids.len(), 2);
    assert!(ids.iter().all(|&id| id != 0));
    assert_ne!(ids[0], ids[1]);
    // Two of one number would share a password.
    let twice = "version = 13\nnext_id = 100\n\n[[identity]]\nid = 3\nname = \"alice\"\n\n[[identity]]\nid = 3\nname = \"bob\"\n";
    assert!(read(twice).is_err());
}

fn read(text: &str) -> Result<Organisation, sgkterm_core::inventory::LoadError> {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    std::fs::write(&file, text).unwrap();
    Organisation::load(&file)
}

/// What a file written before identities says of an account, a key and the
/// ways of signing in becomes identities, read once, saved as such.
#[test]
fn what_an_older_file_says_of_the_account_becomes_identities() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    fs::write(
        &file,
        "version = 12\nnext_id = 10\n\
         [[folder]]\nid = 3\nname = \"prod\"\nparent = 0\n\
         [folder.settings]\nuser = \"alice\"\nmethods = [\"keys\", \"password\"]\n\
         [[server]]\nid = 5\nname = \"web\"\naddress = \"web.example.test\"\nfolder = 3\n\
         [server.settings]\nuser = \"alice\"\nmethods = [\"keys\", \"password\"]\n\
         [[server]]\nid = 6\nname = \"db\"\naddress = \"db.example.test\"\nfolder = 3\n\
         [server.settings]\nuser = \"dba\"\nkey_file = \"~/keys/dba\"\n",
    )
    .unwrap();
    let organisation = Organisation::load(&file).unwrap();
    let folder = organisation.find_folder("prod").unwrap();
    let held = organisation.folder_identities(folder).unwrap();
    // The same account and ways are one identity, not three: that of the folder
    // serves the server that signs in alike.
    assert_eq!(
        held.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
        ["alice"]
    );
    assert!(held.iter().all(|identity| identity.id != 0));
    // What only a server signs in with stays with that server.
    let db = organisation.servers().find(|s| s.name == "db").unwrap();
    assert_eq!(db.identities.len(), 1);
    assert_eq!(db.identities[0].user.as_deref(), Some("dba"));
    assert_eq!(db.identities[0].key_file.as_deref(), Some("~/keys/dba"));
    assert_ne!(db.identities[0].id, 0);
    let settings = organisation.folder_settings(folder).unwrap();
    assert_eq!(
        (settings.user.as_deref(), settings.methods.as_ref()),
        (None, None)
    );
    assert_eq!(settings.identity.as_deref(), Some("alice"));
    let defaults: Vec<_> = organisation
        .servers()
        .map(|server| server.settings.identity.clone())
        .collect();
    assert_eq!(defaults, [Some("alice".to_owned()), Some("dba".to_owned())]);
    // Written again, it holds no account of the old kind and reads back alike.
    let written = saved(&organisation);
    assert!(written.starts_with("version = 13\n"), "{written}");
    assert_eq!(reloaded(&organisation), organisation);
}

/// A file written while identities were being made carried what was dropped
/// since: the list of those offered, the delegation and the agent of one.
#[test]
fn a_file_of_the_first_identities_is_still_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    fs::write(
        &file,
        "version = 13\nnext_id = 10\n\
         [[identity]]\nid = 1\nname = \"alice\"\nuser = \"alice\"\n\
         delegation = \"never\"\nforward_agent = true\n\
         [[folder]]\nid = 3\nname = \"prod\"\nparent = 0\n\
         [folder.settings]\nidentity = \"alice\"\nidentities = [\"alice\"]\n",
    )
    .unwrap();
    let organisation = Organisation::load(&file).unwrap();
    assert_eq!(organisation.identities().len(), 1);
    let folder = organisation.find_folder("prod").unwrap();
    let settings = organisation.folder_settings(folder).unwrap();
    assert_eq!(settings.identity.as_deref(), Some("alice"));
    // What the identity lent goes to the place that names it.
    assert_eq!(settings.forward_agent, Some(true));
    assert_eq!(
        settings.delegation,
        Some(sgkterm_core::settings::TicketDelegation::Never)
    );
    // Written again, what is dropped is gone and the file reads back alike.
    let written = saved(&organisation);
    assert!(!written.contains("identities ="), "{written}");
    assert_eq!(written.matches("forward_agent").count(), 1, "{written}");
    assert_eq!(reloaded(&organisation), organisation);
}

/// An account that no name can be made of still reads: it is made into one.
#[test]
fn an_account_a_name_cannot_hold_is_renamed_when_migrated() {
    let long = "x".repeat(100);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    fs::write(
        &file,
        format!(
            "version = 12\nnext_id = 10\n\
             [[folder]]\nid = 3\nname = \"prod\"\nparent = 0\n\
             [folder.settings]\nuser = \"alice@EXAMPLE.COM\"\n\
             [[server]]\nid = 5\nname = \"web\"\naddress = \"web.example.test\"\nfolder = 3\n\
             [server.settings]\nuser = \"{long}\"\n\
             [[server]]\nid = 6\nname = \"db\"\naddress = \"db.example.test\"\nfolder = 3\n\
             [server.settings]\nuser = \"DOMAIN/bob\"\n"
        ),
    )
    .unwrap();
    let organisation = Organisation::load(&file).expect("the file is read");
    let folder = organisation.find_folder("prod").unwrap();
    let held = organisation.folder_identities(folder).unwrap();
    assert_eq!(held[0].name, "alice_EXAMPLE.COM");
    assert_eq!(held[0].user.as_deref(), Some("alice@EXAMPLE.COM"));
    let web = organisation.servers().find(|s| s.name == "web").unwrap();
    assert!(web.identities[0].name.chars().count() <= 64);
    let db = organisation.servers().find(|s| s.name == "db").unwrap();
    assert_eq!(db.identities[0].name, "DOMAIN_bob");
    // Saved, it reads back.
    assert_eq!(reloaded(&organisation), organisation);
}

/// No number is given twice, even once the identity that bore it is gone.
#[test]
fn a_number_is_never_given_twice() {
    let mut organisation = Organisation::default();
    organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    organisation.add_identity(identity("bob", "bob")).unwrap();
    let last = organisation.identity_id(None, "bob").unwrap();
    organisation.remove_identity("bob").unwrap();
    organisation
        .add_identity(identity("carol", "carol"))
        .unwrap();
    assert!(organisation.identity_id(None, "carol").unwrap() > last);
    // Nor after the file is saved and read, with all of them gone.
    organisation.remove_identity("alice").unwrap();
    organisation.remove_identity("carol").unwrap();
    let mut again = reloaded(&organisation);
    again.add_identity(identity("dave", "dave")).unwrap();
    assert!(again.identity_id(None, "dave").unwrap() > last + 1);
}
