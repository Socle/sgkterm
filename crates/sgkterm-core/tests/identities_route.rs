// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a connection takes from the identity it is opened with: the account,
//! the methods, the key, the delegation, the agent. Every name is invented.

use std::{fs, path::PathBuf};

use sgkterm_core::{
    inventory::{
        Catalog, FolderId, Identity, Inventory, Jump, MethodGroup, NewServer, Organisation,
        ServerId, ServerSettings,
    },
    ssh::{
        Defaults, Delegation, Method, RouteError, SettingOrigin, SshConfig, applied, destination,
        destination_as,
    },
};

struct World {
    home: tempfile::TempDir,
    organisation: Organisation,
}

impl World {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        Self {
            home,
            organisation: Organisation::default(),
        }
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

    fn folder(&mut self, name: &str, settings: ServerSettings) -> FolderId {
        let folder = self.organisation.add_folder(FolderId::ROOT, name).unwrap();
        self.organisation
            .set_folder_settings(folder, settings)
            .unwrap();
        folder
    }

    fn defaults(&self) -> Defaults {
        let home = self.home.path().to_path_buf();
        let config = SshConfig::load(&home.join(".ssh/config"), &home).unwrap();
        Defaults {
            user: "local".to_owned(),
            home,
            agent: Some(PathBuf::from("/run/agent")),
            config,
            delegation: Delegation::Never,
            directory: Inventory::default().keys(),
            directory_user: None,
            catalog: Catalog::new(&Inventory::default(), &self.organisation),
        }
    }
}

fn alice() -> Identity {
    Identity {
        name: "alice".to_owned(),
        user: Some("alice".to_owned()),
        methods: Some(vec![MethodGroup::Keys, MethodGroup::Password]),
        key_file: Some("/keys/alice".to_owned()),
        ..Identity::default()
    }
}

fn rescue() -> Identity {
    Identity {
        name: "rescue".to_owned(),
        user: Some("root".to_owned()),
        methods: Some(vec![MethodGroup::Password]),
        single_use: true,
        ..Identity::default()
    }
}

fn default_is(name: &str) -> ServerSettings {
    ServerSettings {
        identity: Some(name.to_owned()),
        ..ServerSettings::default()
    }
}

#[test]
fn the_default_identity_shapes_the_connection() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let opening = destination("web", "", "", &world.defaults()).unwrap();
    let hop = opening.route.last().unwrap();
    assert_eq!(hop.user, "alice");
    assert_eq!(
        hop.methods,
        [
            Method::PublicKey,
            Method::KeyboardInteractive,
            Method::Password
        ]
    );
    assert_eq!(hop.chosen_key, Some(PathBuf::from("/keys/alice")));
    assert_eq!(opening.identity.as_deref(), Some("alice"));
    assert_eq!(opening.missing_identity, None);
}

#[test]
fn what_is_typed_wins_over_the_identity() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let opening = destination("bob@web", "", "", &world.defaults()).unwrap();
    assert_eq!(opening.route.last().unwrap().user, "bob");
    assert_eq!(opening.identity.as_deref(), Some("alice"));
}

#[test]
fn a_chosen_identity_replaces_the_default_and_the_others_are_listed() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    world.organisation.add_identity(rescue()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let defaults = world.defaults();
    let opening = destination_as("web", "", "", Some("rescue"), &defaults).unwrap();
    let hop = opening.route.last().unwrap();
    assert_eq!(hop.user, "root");
    assert_eq!(hop.methods, [Method::KeyboardInteractive, Method::Password]);
    assert_eq!(opening.identity.as_deref(), Some("rescue"));
    assert_eq!(opening.offered, ["alice"]);
    // Nothing is tried after a failure: the default stays what it was.
    let again = destination("web", "", "", &defaults).unwrap();
    assert_eq!(again.route.last().unwrap().user, "alice");
    assert_eq!(again.offered, ["rescue"]);
}

#[test]
fn an_identity_that_is_not_offered_is_refused() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    let folder = world.folder("prod", ServerSettings::default());
    world.server("web", folder, ServerSettings::default());
    assert_eq!(
        destination_as("web", "", "", Some("nobody"), &world.defaults()),
        Err(RouteError::UnknownIdentity("nobody".to_owned()))
    );
}

#[test]
fn a_destination_that_is_no_server_of_the_inventory_has_no_identity() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    let defaults = world.defaults();
    let opening = destination("other.example.test", "", "", &defaults).unwrap();
    assert_eq!(opening.identity, None);
    assert!(opening.offered.is_empty());
    assert_eq!(
        destination_as("other.example.test", "", "", Some("alice"), &defaults),
        Err(RouteError::UnknownIdentity("alice".to_owned()))
    );
}

#[test]
fn a_default_that_cannot_serve_is_reported_and_the_usual_settings_apply() {
    let mut world = World::new();
    world.organisation.add_identity(rescue()).unwrap();
    let folder = world.folder(
        "prod",
        ServerSettings {
            identity: Some("rescue".to_owned()),
            ..ServerSettings::default()
        },
    );
    world.server("web", folder, ServerSettings::default());
    let opening = destination("web", "", "", &world.defaults()).unwrap();
    // The account of the identity that cannot serve is not taken.
    assert_ne!(opening.route.last().unwrap().user, "root");
    assert_eq!(opening.identity, None);
    assert_eq!(opening.missing_identity.as_deref(), Some("rescue"));
}

#[test]
fn the_chosen_identity_is_for_the_destination_alone() {
    let mut world = World::new();
    world.organisation.add_identity(rescue()).unwrap();
    world
        .organisation
        .add_identity(Identity {
            name: "gate".to_owned(),
            user: Some("gateuser".to_owned()),
            ..Identity::default()
        })
        .unwrap();
    let folder = world.folder("prod", ServerSettings::default());
    let gate = world.server("gate", folder, default_is("gate"));
    world.server(
        "web",
        folder,
        ServerSettings {
            jumps: Some(vec![Jump::Server {
                server: gate,
                user: None,
                port: None,
            }]),
            ..ServerSettings::default()
        },
    );
    let opening = destination_as("web", "", "", Some("rescue"), &world.defaults()).unwrap();
    let users: Vec<String> = opening.route.iter().map(|hop| hop.user.clone()).collect();
    assert_eq!(users, ["gateuser", "root"]);
}

#[test]
fn the_password_of_the_vault_is_looked_up_under_the_account_of_the_identity() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    world.organisation.add_identity(rescue()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let defaults = world.defaults();
    let accounts = |opening: &sgkterm_core::ssh::Opening| {
        opening
            .route
            .last()
            .unwrap()
            .shared
            .iter()
            // The identity keeps its own under no account.
            .filter(|place| !format!("{place:?}").contains("identity:"))
            .map(|place| format!("{place:?}"))
            .collect::<Vec<_>>()
    };
    let default = accounts(&destination("web", "", "", &defaults).unwrap());
    let chosen = accounts(&destination_as("web", "", "", Some("rescue"), &defaults).unwrap());
    assert!(
        default.iter().all(|place| place.contains("alice")),
        "{default:?}"
    );
    assert!(
        chosen.iter().all(|place| place.contains("root")),
        "{chosen:?}"
    );
}

#[test]
fn the_password_of_an_identity_is_looked_up_first_and_for_that_identity_alone() {
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    world.organisation.add_identity(rescue()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let defaults = world.defaults();
    let places = |opening: sgkterm_core::ssh::Opening| {
        opening
            .route
            .last()
            .unwrap()
            .shared
            .iter()
            .filter_map(|id| match id {
                SecretId::Inventory { place, .. } => Some(place.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let default = places(destination("web", "", "", &defaults).unwrap());
    let number = |name: &str| world.organisation.identity_id(None, name).unwrap();
    assert_eq!(
        default[0],
        format!("identity:{}", number("alice")),
        "{default:?}"
    );
    assert!(default.len() > 1, "the places of the inventory follow");
    let chosen = places(destination_as("web", "", "", Some("rescue"), &defaults).unwrap());
    assert_eq!(
        chosen[0],
        format!("identity:{}", number("rescue")),
        "{chosen:?}"
    );
    // Another account typed in the destination is not that of the identity.
    let other = places(destination("bob@web", "", "", &defaults).unwrap());
    assert!(
        other.iter().all(|place| !place.starts_with("identity:")),
        "{other:?}"
    );
    // A destination that names no server of the inventory has no identity.
    let typed = places(destination("someone@host.example.test", "", "", &defaults).unwrap());
    assert!(typed.iter().all(|place| !place.starts_with("identity:")));
}

#[test]
fn the_settings_of_a_server_say_that_they_come_from_the_identity() {
    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    let id = world.server("web", folder, ServerSettings::default());
    let defaults = world.defaults();
    let entry = defaults.catalog.entry(&id).unwrap();
    let shown = applied(entry, &defaults);
    assert_eq!(shown.user.value, "alice");
    assert_eq!(shown.user.origin, SettingOrigin::Identity);
    assert_eq!(shown.port.origin, SettingOrigin::Application);
}

#[test]
fn the_passwords_offered_to_sudo_follow_the_account_actually_opened() {
    use sgkterm_core::password_prompt::{Asker, secret_ids};
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    world.organisation.add_identity(alice()).unwrap();
    world.organisation.add_identity(rescue()).unwrap();
    let folder = world.folder("prod", default_is("alice"));
    world.server("web", folder, ServerSettings::default());
    let defaults = world.defaults();
    let ids = |choice: Option<&str>| {
        let opening = destination_as("web", "", "", choice, &defaults).unwrap();
        secret_ids(Asker::Sudo, opening.route.last().unwrap())
    };
    let by_default = ids(None);
    let rescued = ids(Some("rescue"));
    assert_eq!(by_default.last(), Some(&SecretId::Sudo("alice".to_owned())));
    assert_eq!(rescued.last(), Some(&SecretId::Sudo("root".to_owned())));
    assert!(matches!(&by_default[0], SecretId::Password(account) if account.starts_with("alice@")));
    assert!(matches!(&rescued[0], SecretId::Password(account) if account.starts_with("root@")));
}
