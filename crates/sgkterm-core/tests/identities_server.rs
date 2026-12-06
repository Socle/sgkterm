// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Identities a server keeps for itself alone. Every name is invented.

use sgkterm_core::inventory::{
    Catalog, FolderId, Identity, IdentityScope, Inventory, NewServer, Organisation,
    OrganisationError, ServerId, ServerSettings,
};

fn account(name: &str, user: &str) -> Identity {
    Identity {
        name: name.to_owned(),
        user: Some(user.to_owned()),
        ..Identity::default()
    }
}

fn server(organisation: &mut Organisation, name: &str, folder: FolderId) -> ServerId {
    let id = organisation
        .add_server(NewServer {
            name: name.to_owned(),
            address: format!("{name}.example.test"),
            folder,
            ..NewServer::default()
        })
        .unwrap();
    ServerId::Manual(id)
}

fn names(organisation: &Organisation, id: &ServerId) -> Vec<(String, IdentityScope)> {
    let catalog = Catalog::new(&Inventory::default(), organisation);
    let entry = catalog.entry(id).unwrap();
    catalog
        .identities_for(entry)
        .into_iter()
        .map(|known| (known.identity.name, known.scope))
        .collect()
}

#[test]
fn a_server_sees_its_own_identity_first_and_its_neighbours_do_not() {
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, account("shared", "ops"))
        .unwrap();
    let web = server(&mut organisation, "web", folder);
    let db = server(&mut organisation, "db", folder);
    organisation
        .add_server_identity(&web, account("rescue", "root"))
        .unwrap();
    let seen = names(&organisation, &web);
    assert_eq!(
        seen.iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["rescue", "shared"]
    );
    assert_eq!(seen[0].1, IdentityScope::Server(web.clone()));
    assert_eq!(names(&organisation, &db).len(), 1);
}

#[test]
fn an_identity_of_a_server_hides_those_of_the_same_name_above() {
    let mut organisation = Organisation::default();
    organisation.add_identity(account("admin", "root")).unwrap();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, account("admin", "operator"))
        .unwrap();
    let web = server(&mut organisation, "web", folder);
    organisation
        .add_server_identity(&web, account("ADMIN", "special"))
        .unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    let known = catalog.identities_for(catalog.entry(&web).unwrap());
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].identity.user.as_deref(), Some("special"));
    // It serves as the default when named.
    organisation
        .set_settings(
            &web,
            ServerSettings {
                identity: Some("admin".to_owned()),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    let applied = catalog
        .effective_as(catalog.entry(&web).unwrap(), None)
        .unwrap();
    assert_eq!(applied.effective.user.unwrap().value, "special");
}

#[test]
fn a_name_is_free_for_each_server_and_unique_for_one() {
    let mut organisation = Organisation::default();
    let web = server(&mut organisation, "web", FolderId::ROOT);
    let db = server(&mut organisation, "db", FolderId::ROOT);
    organisation
        .add_server_identity(&web, account("rescue", "root"))
        .unwrap();
    organisation
        .add_server_identity(&db, account("rescue", "root"))
        .unwrap();
    assert!(matches!(
        organisation.add_server_identity(&web, account("Rescue", "root")),
        Err(OrganisationError::NameTaken(_))
    ));
    // Each has a number of its own, for what the vault keeps.
    let first = organisation
        .identity_id_in(&IdentityScope::Server(web.clone()), "rescue")
        .unwrap();
    let second = organisation
        .identity_id_in(&IdentityScope::Server(db.clone()), "rescue")
        .unwrap();
    assert_ne!(first, second);
}

#[test]
fn what_a_server_keeps_for_itself_follows_it_and_goes_with_it() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let b = organisation.add_folder(FolderId::ROOT, "b").unwrap();
    let web = server(&mut organisation, "web", a);
    organisation
        .add_server_identity(&web, account("rescue", "root"))
        .unwrap();
    let ServerId::Manual(number) = web.clone() else {
        unreachable!()
    };
    let held = organisation.identity_ids();
    // Moved, saved again from a form that does not know them: still there.
    organisation.place(std::slice::from_ref(&web), b).unwrap();
    organisation
        .update_server(
            number,
            NewServer {
                name: "web".to_owned(),
                address: "web.example.test".to_owned(),
                folder: b,
                ..NewServer::default()
            },
        )
        .unwrap();
    assert_eq!(names(&organisation, &web).len(), 1);
    assert_eq!(organisation.identity_ids(), held);
    // Removed, its identities go: nothing is left for the vault to keep.
    organisation.remove_server(number).unwrap();
    assert!(organisation.identity_ids().is_empty());
}

#[test]
fn a_discovered_server_keeps_identities_in_its_note() {
    let mut organisation = Organisation::default();
    let web = ServerId::Discovered("web.sgkterm.test".to_owned());
    organisation
        .add_server_identity(&web, account("rescue", "root"))
        .unwrap();
    assert_eq!(
        organisation.server_identities(&web).unwrap()[0].name,
        "rescue"
    );
    organisation
        .replace_server_identity(&web, "rescue", account("last", "root"))
        .unwrap();
    organisation.remove_server_identity(&web, "last").unwrap();
    assert!(organisation.server_identities(&web).unwrap().is_empty());
}

#[test]
fn identities_of_servers_are_saved_and_read_back_but_never_given_away() {
    let mut organisation = Organisation::default();
    let web = server(&mut organisation, "web", FolderId::ROOT);
    organisation
        .add_server_identity(&web, account("rescue", "root"))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    organisation.save(&file).unwrap();
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("version = 13\n"), "{written}");
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
}

#[test]
fn a_renamed_identity_stays_the_default_of_what_reached_it() {
    let mut organisation = Organisation::default();
    organisation.add_identity(account("admin", "root")).unwrap();
    let plain = organisation.add_folder(FolderId::ROOT, "plain").unwrap();
    let own = organisation.add_folder(FolderId::ROOT, "own").unwrap();
    organisation
        .add_folder_identity(own, account("admin", "operator"))
        .unwrap();
    let named = |name: &str| ServerSettings {
        identity: Some(name.to_owned()),
        ..ServerSettings::default()
    };
    organisation
        .set_folder_settings(plain, named("admin"))
        .unwrap();
    organisation
        .set_folder_settings(own, named("admin"))
        .unwrap();
    let web = server(&mut organisation, "web", plain);
    organisation.set_settings(&web, named("Admin")).unwrap();
    let default = |organisation: &Organisation, folder| {
        organisation
            .folder_settings(folder)
            .unwrap()
            .identity
            .clone()
    };
    // The global one: what reaches it follows, what a folder hides does not.
    organisation
        .replace_identity("admin", account("root-access", "root"))
        .unwrap();
    assert_eq!(
        default(&organisation, plain).as_deref(),
        Some("root-access")
    );
    assert_eq!(default(&organisation, own).as_deref(), Some("admin"));
    let ServerId::Manual(number) = web else {
        unreachable!()
    };
    assert_eq!(
        organisation
            .server(number)
            .unwrap()
            .settings
            .identity
            .as_deref(),
        Some("root-access")
    );
    // The one of a folder: the same, from where it is defined.
    organisation
        .replace_folder_identity(own, "admin", account("operator", "operator"))
        .unwrap();
    assert_eq!(default(&organisation, own).as_deref(), Some("operator"));
}

#[test]
fn a_password_kept_for_an_account_goes_to_the_identity_that_stands_for_it() {
    use sgkterm_core::vault::SecretId;
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, account("ops", "lbo"))
        .unwrap();
    let web = server(&mut organisation, "web", folder);
    organisation
        .add_server_identity(&web, account("web admin", "admin"))
        .unwrap();
    let ServerId::Manual(number) = web.clone() else {
        unreachable!()
    };
    let kept = |place: String, user: &str| SecretId::Inventory {
        place,
        account: user.to_owned(),
    };
    let entries = [
        kept(format!("manual:{number}"), "admin"),
        kept(format!("manual:{number}"), "someone-else"),
        kept(format!("folder:{}", folder.0), "lbo"),
        kept(format!("folder:{}", folder.0), "nobody"),
        SecretId::Sudo("admin".to_owned()),
    ];
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    let moves = catalog.legacy_moves(&entries);
    let server_id = organisation
        .identity_id_in(&IdentityScope::Server(web), "web admin")
        .unwrap();
    let folder_id = organisation.identity_id(Some(folder), "ops").unwrap();
    assert_eq!(
        moves,
        [
            (
                entries[0].clone(),
                kept(format!("identity:{server_id}"), "")
            ),
            (
                entries[2].clone(),
                kept(format!("identity:{folder_id}"), "")
            ),
        ]
    );
}
