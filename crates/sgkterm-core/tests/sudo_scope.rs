// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a password of `sudo` kept in the vault is offered: on every server, on
//! the servers carrying a tag, or nowhere. Every name is invented.

use std::{fs, path::PathBuf};

use sgkterm_core::{
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation, ServerId, SudoScope},
    password_prompt::{Asker, secret_ids},
    ssh::{Defaults, Delegation, SshConfig, destination},
    vault::SecretId,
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

    fn server(&mut self, name: &str, folder: FolderId, tags: &[&str]) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                ..NewServer::default()
            })
            .unwrap();
        let id = ServerId::Manual(id);
        let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
        self.organisation.set_tags(&id, &tags).unwrap();
        id
    }

    fn defaults(&self) -> Defaults {
        let home = self.home.path().to_path_buf();
        let config = SshConfig::load(&home.join(".ssh/config"), &home).unwrap();
        Defaults {
            user: "alice".to_owned(),
            home,
            agent: Some(PathBuf::from("/run/agent")),
            config,
            delegation: Delegation::Never,
            directory: Inventory::default().keys(),
            directory_user: None,
            catalog: Catalog::new(&Inventory::default(), &self.organisation),
        }
    }

    /// What `sudo` is offered on a server, and whether the session fills.
    fn offered(&self, server: &str) -> (bool, bool) {
        let opening = destination(&format!("alice@{server}"), "", "", &self.defaults()).unwrap();
        let hop = opening.route.last().unwrap();
        let ids = secret_ids(Asker::Sudo, hop);
        (
            ids.contains(&SecretId::Sudo("alice".to_owned())),
            opening.fill_passwords,
        )
    }
}

fn tags(names: &[&str]) -> SudoScope {
    SudoScope::Targets {
        tags: names.iter().map(|name| (*name).to_owned()).collect(),
        servers: Vec::new(),
    }
}

#[test]
fn a_password_without_a_scope_is_offered_as_it_always_was() {
    let mut world = World::new();
    world.server("web", FolderId::ROOT, &[]);
    // Nothing said, and nothing filled: as before.
    assert_eq!(world.offered("web"), (true, false));
    world.organisation.set_fill_everywhere(true);
    assert_eq!(world.offered("web"), (true, true));
}

#[test]
fn a_password_for_every_server_is_offered_and_filled_everywhere() {
    let mut world = World::new();
    world.server("web", FolderId::ROOT, &[]);
    world
        .organisation
        .set_sudo_scope("alice", SudoScope::Everywhere)
        .unwrap();
    assert_eq!(world.offered("web"), (true, true));
}

#[test]
fn a_disabled_password_is_offered_nowhere() {
    let mut world = World::new();
    world.server("web", FolderId::ROOT, &[]);
    world.organisation.set_fill_everywhere(true);
    world
        .organisation
        .set_sudo_scope("alice", SudoScope::Off)
        .unwrap();
    assert_eq!(world.offered("web"), (false, true));
}

#[test]
fn a_password_for_tags_goes_to_the_servers_that_carry_one() {
    let mut world = World::new();
    let prod = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    world
        .organisation
        .set_folder_tags(prod, &["Critical".to_owned()])
        .unwrap();
    world.server("own", FolderId::ROOT, &["web"]);
    world.server("inherited", prod, &[]);
    world.server("ruled", FolderId::ROOT, &[]);
    world.server("none", FolderId::ROOT, &["db"]);
    world
        .organisation
        .add_tag_rule(
            sgkterm_core::inventory::Criterion::Name("ruled*".to_owned()),
            &["batch".to_owned()],
        )
        .unwrap();
    world
        .organisation
        .set_sudo_scope("alice", tags(&["WEB", "critical", "batch"]))
        .unwrap();
    // Whatever the case, and wherever the tag comes from.
    for server in ["own", "inherited", "ruled"] {
        assert_eq!(world.offered(server), (true, true), "{server}");
    }
    assert_eq!(world.offered("none"), (false, false));
}

#[test]
fn a_server_that_is_not_in_the_inventory_has_no_tag() {
    let mut world = World::new();
    world
        .organisation
        .set_sudo_scope("alice", tags(&["web"]))
        .unwrap();
    assert_eq!(world.offered("stranger.example.test"), (false, false));
    world
        .organisation
        .set_sudo_scope("alice", SudoScope::Everywhere)
        .unwrap();
    assert_eq!(world.offered("stranger.example.test"), (true, true));
}

#[test]
fn a_folder_or_server_that_says_no_has_the_last_word() {
    let mut world = World::new();
    let id = world.server("web", FolderId::ROOT, &[]);
    world
        .organisation
        .set_sudo_scope("alice", SudoScope::Everywhere)
        .unwrap();
    let settings = sgkterm_core::inventory::ServerSettings {
        fill_passwords: Some(false),
        ..sgkterm_core::inventory::ServerSettings::default()
    };
    world.organisation.set_settings(&id, settings).unwrap();
    assert_eq!(world.offered("web"), (true, false));
}

#[test]
fn scopes_are_kept_in_the_file_and_an_older_file_has_none() {
    let mut world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("organisation.toml");
    world.organisation.save(&file).unwrap();
    let before = fs::read_to_string(&file).unwrap();
    assert!(!before.contains("sudo"), "{before}");
    world
        .organisation
        .set_sudo_scope("alice", tags(&["web", "db"]))
        .unwrap();
    world
        .organisation
        .set_sudo_scope("bob", SudoScope::Off)
        .unwrap();
    world
        .organisation
        .set_sudo_scope("carol", SudoScope::Everywhere)
        .unwrap();
    world.organisation.save(&file).unwrap();
    let loaded = Organisation::load(&file).unwrap();
    assert_eq!(loaded.sudo_scope("alice"), Some(&tags(&["db", "web"])));
    assert_eq!(loaded.sudo_scope("bob"), Some(&SudoScope::Off));
    assert_eq!(loaded.sudo_scope("carol"), Some(&SudoScope::Everywhere));
    assert_eq!(loaded.sudo_scope("dave"), None);
    // Written in the version that holds it, so that an older one says so.
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("version = 15"), "{text}");
    // Removed, a scope leaves the file as it was.
    let mut loaded = loaded;
    for account in ["alice", "bob", "carol"] {
        loaded.remove_sudo_scope(account);
    }
    loaded.save(&file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn a_scope_needs_an_account_and_real_tags() {
    let mut world = World::new();
    let organisation = &mut world.organisation;
    assert!(
        organisation
            .set_sudo_scope("", SudoScope::Everywhere)
            .is_err()
    );
    assert!(
        organisation
            .set_sudo_scope(
                "alice",
                SudoScope::Targets {
                    tags: Vec::new(),
                    servers: Vec::new()
                }
            )
            .is_err()
    );
    assert!(
        organisation
            .set_sudo_scope("alice", tags(&["a,b"]))
            .is_err()
    );
    assert_eq!(organisation.sudo_scope("alice"), None);
}

#[test]
fn a_scope_whose_tags_are_all_gone_is_found() {
    let mut organisation = Organisation::default();
    let id = organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.sgkterm.test".to_owned(),
            folder: FolderId::ROOT,
            ..NewServer::default()
        })
        .unwrap();
    let web = ServerId::Manual(id);
    organisation.set_tags(&web, &["front".to_owned()]).unwrap();
    organisation
        .set_sudo_scope(
            "alice",
            SudoScope::Targets {
                tags: vec!["Front".to_owned(), "gone".to_owned()],
                servers: Vec::new(),
            },
        )
        .unwrap();
    organisation
        .set_sudo_scope(
            "bob",
            SudoScope::Targets {
                tags: vec!["gone".to_owned()],
                servers: Vec::new(),
            },
        )
        .unwrap();
    organisation
        .set_sudo_scope("carol", SudoScope::Everywhere)
        .unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    // One tag still carried is enough; the other kinds of scope are not tags.
    assert_eq!(catalog.sudo_unreachable(), ["bob"]);
    organisation.set_tags(&web, &[]).unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    assert_eq!(catalog.sudo_unreachable(), ["alice", "bob"]);
    // A tag rule or a folder still gives the tag.
    assert!(!catalog.tag_in_use("front"));
}

#[test]
fn a_password_for_servers_goes_to_those_servers_and_to_no_other() {
    let mut world = World::new();
    let web = world.server("web", FolderId::ROOT, &[]);
    world.server("db", FolderId::ROOT, &[]);
    world
        .organisation
        .set_sudo_scope(
            "alice",
            SudoScope::Targets {
                tags: Vec::new(),
                servers: vec![web],
            },
        )
        .unwrap();
    assert_eq!(world.offered("web"), (true, true));
    assert_eq!(world.offered("db"), (false, false));
}

#[test]
fn servers_and_tags_add_up() {
    let mut world = World::new();
    let web = world.server("web", FolderId::ROOT, &[]);
    world.server("db", FolderId::ROOT, &["critical"]);
    world.server("other", FolderId::ROOT, &[]);
    world
        .organisation
        .set_sudo_scope(
            "alice",
            SudoScope::Targets {
                tags: vec!["critical".to_owned()],
                servers: vec![web],
            },
        )
        .unwrap();
    assert!(world.offered("web").0);
    assert!(world.offered("db").0);
    assert!(!world.offered("other").0);
}

#[test]
fn a_scope_needs_a_tag_or_a_server_and_keeps_each_once() {
    let mut organisation = Organisation::default();
    assert!(
        organisation
            .set_sudo_scope(
                "alice",
                SudoScope::Targets {
                    tags: Vec::new(),
                    servers: Vec::new()
                }
            )
            .is_err()
    );
    let web = ServerId::Manual(2);
    organisation
        .set_sudo_scope(
            "alice",
            SudoScope::Targets {
                tags: Vec::new(),
                servers: vec![web.clone(), web.clone()],
            },
        )
        .unwrap();
    assert_eq!(
        organisation.sudo_scope("alice"),
        Some(&SudoScope::Targets {
            tags: Vec::new(),
            servers: vec![web]
        })
    );
}

#[test]
fn a_scope_whose_servers_are_all_gone_is_found_and_survives_the_file() {
    let mut organisation = Organisation::default();
    let id = organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.sgkterm.test".to_owned(),
            folder: FolderId::ROOT,
            ..NewServer::default()
        })
        .unwrap();
    let web = ServerId::Manual(id);
    organisation
        .set_sudo_scope(
            "alice",
            SudoScope::Targets {
                tags: Vec::new(),
                servers: vec![web.clone()],
            },
        )
        .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    organisation.save(&file).unwrap();
    let reloaded = Organisation::load(&file).unwrap();
    assert_eq!(
        reloaded.sudo_scope("alice"),
        organisation.sudo_scope("alice")
    );
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    assert!(catalog.sudo_unreachable().is_empty());
    organisation.remove_server(id).unwrap();
    let catalog = Catalog::new(&Inventory::default(), &organisation);
    assert_eq!(catalog.sudo_unreachable(), ["alice"]);
}
