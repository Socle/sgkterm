// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Named identities: how a server or a folder says which ones a connection may
//! use, which one is the default, and which one wins. Every name is invented.

use sgkterm_core::{
    discovery::{Access, DirectoryKind, DiscoveredServer, Discovery},
    inventory::{
        Catalog, Entry, FolderId, Identity, IdentityScope, Inventory, MethodGroup, NewServer,
        Organisation, OrganisationError, ServerId, ServerSettings, Source,
    },
};

/// An organisation, to which servers and folders are added.
struct World {
    inventory: Inventory,
    organisation: Organisation,
}

impl World {
    fn new() -> Self {
        Self {
            inventory: Inventory::default(),
            organisation: Organisation::default(),
        }
    }

    fn folder(&mut self, parent: FolderId, name: &str, settings: ServerSettings) -> FolderId {
        let folder = self.organisation.add_folder(parent, name).unwrap();
        self.organisation
            .set_folder_settings(folder, settings)
            .unwrap();
        folder
    }

    fn server(&mut self, name: &str, folder: FolderId, settings: ServerSettings) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                settings,
                ..NewServer::default()
            })
            .unwrap();
        ServerId::Manual(id)
    }

    fn discover(&mut self, name: &str) -> ServerId {
        let discovery = Discovery {
            servers: vec![DiscoveredServer {
                name: format!("{name}.sgkterm.test"),
                keys: Vec::new(),
                groups: Vec::new(),
                access: Access::Verified,
            }],
            rules_read: true,
            gaps: Vec::new(),
            kind: DirectoryKind::FreeIpa,
        };
        self.inventory
            .apply("SGKTERM.TEST", &discovery, std::time::SystemTime::now());
        ServerId::Discovered(format!("{name}.sgkterm.test"))
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.inventory, &self.organisation)
    }
}

fn identity(name: &str) -> Identity {
    Identity {
        name: name.to_owned(),
        ..Identity::default()
    }
}

fn account(name: &str, user: &str) -> Identity {
    Identity {
        user: Some(user.to_owned()),
        ..identity(name)
    }
}

fn default_is(name: &str) -> ServerSettings {
    ServerSettings {
        identity: Some(name.to_owned()),
        ..ServerSettings::default()
    }
}

fn entry<'a>(catalog: &'a Catalog, id: &ServerId) -> &'a Entry {
    catalog.entry(id).unwrap()
}

fn names(catalog: &Catalog, id: &ServerId) -> Vec<String> {
    catalog
        .identities_for(entry(catalog, id))
        .into_iter()
        .map(|known| known.identity.name)
        .collect()
}

#[test]
fn without_identity_nothing_changes() {
    let mut world = World::new();
    let folder = world.folder(
        FolderId::ROOT,
        "prod",
        ServerSettings {
            port: Some(2200),
            ..ServerSettings::default()
        },
    );
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let entry = entry(&catalog, &id);
    let applied = catalog.effective_as(entry, None).unwrap();
    assert_eq!(applied.effective, catalog.effective(entry));
    assert_eq!(applied.identity, None);
    assert_eq!(applied.missing, None);
    assert!(catalog.identities_for(entry).is_empty());
}

#[test]
fn the_default_identity_gives_the_account_the_methods_and_the_key() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(Identity {
            user: Some("alice".to_owned()),
            methods: Some(vec![MethodGroup::Keys, MethodGroup::Password]),
            key_file: Some("~/keys/alice".to_owned()),
            ..identity("alice")
        })
        .unwrap();
    let folder = world.folder(
        FolderId::ROOT,
        "prod",
        ServerSettings {
            identity: Some("alice".to_owned()),
            ..ServerSettings::default()
        },
    );
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let applied = catalog.effective_as(entry(&catalog, &id), None).unwrap();
    let effective = applied.effective;
    let user = effective.user.unwrap();
    assert_eq!(
        (user.value.as_str(), user.from),
        ("alice", Source::Identity)
    );
    assert_eq!(
        effective.methods.unwrap().value,
        [MethodGroup::Keys, MethodGroup::Password]
    );
    assert_eq!(effective.key_file.unwrap().value, "~/keys/alice");
    let used = applied.identity.unwrap();
    assert_eq!(used.identity.name, "alice");
    assert_eq!(used.scope, IdentityScope::Global);
}

#[test]
fn what_an_identity_leaves_empty_follows_the_usual_chain() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(Identity {
            methods: Some(vec![MethodGroup::Password]),
            ..identity("by-password")
        })
        .unwrap();
    let folder = world.folder(
        FolderId::ROOT,
        "prod",
        ServerSettings {
            identity: Some("by-password".to_owned()),
            port: Some(2222),
            ..ServerSettings::default()
        },
    );
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let effective = catalog
        .effective_as(entry(&catalog, &id), None)
        .unwrap()
        .effective;
    // The account is not the identity's, so the usual chain gives it.
    assert!(
        effective
            .user
            .is_none_or(|user| user.from != Source::Identity)
    );
    assert_eq!(effective.port.unwrap().value, 2222);
    assert_eq!(effective.methods.unwrap().from, Source::Identity);
}

#[test]
fn the_default_of_the_nearest_place_wins() {
    let mut world = World::new();
    for name in ["top", "low", "own"] {
        world
            .organisation
            .add_identity(account(name, name))
            .unwrap();
    }
    let top = world.folder(FolderId::ROOT, "top", default_is("top"));
    let low = world.folder(top, "low", default_is("low"));
    let plain = world.server("plain", top, ServerSettings::default());
    let inherited = world.server("inherited", low, ServerSettings::default());
    let own = world.server("own", low, default_is("own"));
    let catalog = world.catalog();
    let used = |id: &ServerId| {
        catalog
            .effective_as(entry(&catalog, id), None)
            .unwrap()
            .identity
            .unwrap()
            .identity
            .name
    };
    assert_eq!(used(&plain), "top");
    assert_eq!(used(&inherited), "low");
    assert_eq!(used(&own), "own");
}

#[test]
fn a_chosen_identity_wins_over_the_default_and_may_be_single_use() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(account("alice", "alice"))
        .unwrap();
    world
        .organisation
        .add_identity(Identity {
            single_use: true,
            ..account("rescue", "root")
        })
        .unwrap();
    let folder = world.folder(FolderId::ROOT, "prod", default_is("alice"));
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let applied = catalog
        .effective_as(entry(&catalog, &id), Some("rescue"))
        .unwrap();
    assert_eq!(applied.effective.user.unwrap().value, "root");
    assert_eq!(applied.identity.unwrap().identity.name, "rescue");
    // Names are looked up without regard to case.
    let applied = catalog
        .effective_as(entry(&catalog, &id), Some("RESCUE"))
        .unwrap();
    assert_eq!(applied.effective.user.unwrap().value, "root");
}

#[test]
fn a_single_use_identity_is_never_the_default() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(Identity {
            single_use: true,
            ..account("rescue", "root")
        })
        .unwrap();
    let folder = world.folder(FolderId::ROOT, "prod", default_is("rescue"));
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let entry = entry(&catalog, &id);
    let applied = catalog.effective_as(entry, None).unwrap();
    assert_eq!(applied.identity, None);
    assert_eq!(applied.missing.as_deref(), Some("rescue"));
    assert_eq!(applied.effective, catalog.effective(entry));
}

#[test]
fn a_default_that_does_not_exist_is_reported_and_the_implicit_identity_serves() {
    let mut world = World::new();
    let folder = world.folder(
        FolderId::ROOT,
        "prod",
        ServerSettings {
            identity: Some("gone".to_owned()),
            ..ServerSettings::default()
        },
    );
    let id = world.server("web", folder, ServerSettings::default());
    let catalog = world.catalog();
    let entry = entry(&catalog, &id);
    let applied = catalog.effective_as(entry, None).unwrap();
    assert_eq!(applied.missing.as_deref(), Some("gone"));
    assert_eq!(applied.identity, None);
    assert_eq!(applied.effective, catalog.effective(entry));
}

#[test]
fn a_local_identity_hides_the_global_one_of_the_same_name() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(account("admin", "root"))
        .unwrap();
    let special = world.folder(FolderId::ROOT, "special", default_is("admin"));
    let deeper = world.folder(special, "deeper", ServerSettings::default());
    let deepest = world.folder(deeper, "deepest", ServerSettings::default());
    let elsewhere = world.folder(FolderId::ROOT, "elsewhere", default_is("admin"));
    world
        .organisation
        .add_folder_identity(special, account("admin", "operator"))
        .unwrap();
    world
        .organisation
        .add_folder_identity(deepest, account("admin", "deepuser"))
        .unwrap();
    let in_special = world.server("a", special, ServerSettings::default());
    let in_deeper = world.server("b", deeper, default_is("admin"));
    let in_deepest = world.server("c", deepest, default_is("admin"));
    let in_elsewhere = world.server("d", elsewhere, ServerSettings::default());
    let catalog = world.catalog();
    let seen = |id: &ServerId| {
        let applied = catalog.effective_as(entry(&catalog, id), None).unwrap();
        (
            applied.effective.user.unwrap().value,
            applied.identity.unwrap().scope,
        )
    };
    assert_eq!(
        seen(&in_special),
        ("operator".to_owned(), IdentityScope::Folder(special))
    );
    assert_eq!(
        seen(&in_deeper),
        ("operator".to_owned(), IdentityScope::Folder(special))
    );
    assert_eq!(
        seen(&in_deepest),
        ("deepuser".to_owned(), IdentityScope::Folder(deepest))
    );
    assert_eq!(
        seen(&in_elsewhere),
        ("root".to_owned(), IdentityScope::Global)
    );
    // One name, once, in the list of what is offered.
    assert_eq!(names(&catalog, &in_deepest), ["admin"]);
}

#[test]
fn a_discovered_server_takes_the_identities_of_its_folder() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(account("alice", "alice"))
        .unwrap();
    let id = world.discover("db");
    world
        .organisation
        .set_folder_settings(FolderId::UNSORTED, default_is("alice"))
        .unwrap();
    let catalog = world.catalog();
    let applied = catalog.effective_as(entry(&catalog, &id), None).unwrap();
    assert_eq!(applied.effective.user.unwrap().value, "alice");
}

#[test]
fn identities_are_kept_checked() {
    let mut world = World::new();
    let organisation = &mut world.organisation;
    for bad in ["", "   ", "a/b", "a\nb"] {
        assert!(
            matches!(
                organisation.add_identity(identity(bad)),
                Err(OrganisationError::BadName(_))
            ),
            "{bad:?}"
        );
    }
    assert_eq!(
        organisation.add_identity(account("x", "has space")),
        Err(OrganisationError::BadAccount("has space".to_owned()))
    );
    assert_eq!(
        organisation.add_identity(Identity {
            key_file: Some("bad\0file".to_owned()),
            ..identity("x")
        }),
        Err(OrganisationError::BadKeyFile)
    );
    organisation.add_identity(identity("  Admin ")).unwrap();
    assert_eq!(organisation.identities()[0].name, "Admin");
    assert_eq!(
        organisation.add_identity(identity("admin")),
        Err(OrganisationError::NameTaken("admin".to_owned()))
    );
    // The same name may exist in a folder: it hides the global one.
    let folder = organisation.add_folder(FolderId::ROOT, "prod").unwrap();
    organisation
        .add_folder_identity(folder, identity("admin"))
        .unwrap();
    assert_eq!(
        organisation.add_folder_identity(folder, identity("ADMIN")),
        Err(OrganisationError::NameTaken("ADMIN".to_owned()))
    );
    assert_eq!(
        organisation.add_folder_identity(FolderId(999), identity("x")),
        Err(OrganisationError::NoSuchFolder)
    );
}

#[test]
fn an_identity_is_replaced_and_removed_by_name() {
    let mut world = World::new();
    let organisation = &mut world.organisation;
    organisation
        .add_identity(account("alice", "alice"))
        .unwrap();
    organisation
        .replace_identity("Alice", account("alice", "alice2"))
        .unwrap();
    assert_eq!(organisation.identities().len(), 1);
    assert_eq!(organisation.identities()[0].user.as_deref(), Some("alice2"));
    assert_eq!(
        organisation.replace_identity("nobody", identity("x")),
        Err(OrganisationError::NoSuchIdentity)
    );
    organisation.add_identity(identity("bob")).unwrap();
    // A rename may not take a name held by another.
    assert_eq!(
        organisation.replace_identity("alice", identity("BOB")),
        Err(OrganisationError::NameTaken("BOB".to_owned()))
    );
    organisation.remove_identity("ALICE").unwrap();
    assert_eq!(organisation.identities().len(), 1);
    assert_eq!(
        organisation.remove_identity("alice"),
        Err(OrganisationError::NoSuchIdentity)
    );
}

#[test]
fn removing_an_identity_leaves_what_names_it_to_be_reported() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(account("alice", "alice"))
        .unwrap();
    let folder = world.folder(FolderId::ROOT, "prod", default_is("alice"));
    let id = world.server("web", folder, ServerSettings::default());
    world.organisation.remove_identity("alice").unwrap();
    let catalog = world.catalog();
    let applied = catalog.effective_as(entry(&catalog, &id), None).unwrap();
    assert_eq!(applied.missing.as_deref(), Some("alice"));
    assert_eq!(applied.identity, None);
}

#[test]
fn a_folder_removed_takes_its_local_identities() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "prod", ServerSettings::default());
    world
        .organisation
        .add_folder_identity(folder, identity("local"))
        .unwrap();
    assert_eq!(
        world.organisation.folder_identities(folder).unwrap().len(),
        1
    );
    world.organisation.remove_folder(folder).unwrap();
    assert!(world.organisation.folder_identities(folder).is_none());
}
