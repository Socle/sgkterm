// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The organisation the user gives to the inventory: folders, manual servers,
//! tags and what is noted of discovered servers, kept in a file of its own.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    discovery::{Access, DiscoveredServer, Discovery},
    inventory::{
        AlertColour, FolderId, Inventory, Jump, LoadError, MethodGroup, NewServer, Organisation,
        OrganisationError, ServerId, ServerSettings,
    },
    recording::Record,
    settings::TicketDelegation,
};

const DAY: Duration = Duration::from_secs(24 * 3600);

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

fn manual(name: &str, folder: FolderId) -> NewServer {
    NewServer {
        name: name.to_owned(),
        address: format!("{name}.example.test"),
        folder,
        ..NewServer::default()
    }
}

fn discovered(name: &str) -> ServerId {
    ServerId::Discovered(format!("{name}.sgkterm.test"))
}

/// A discovery that read everything.
fn found(names: &[&str]) -> Discovery {
    Discovery {
        servers: names
            .iter()
            .map(|name| DiscoveredServer {
                name: format!("{name}.sgkterm.test"),
                keys: Vec::new(),
                groups: Vec::new(),
                access: Access::Verified,
            })
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
    }
}

#[test]
fn folders_form_a_tree_named_by_paths() {
    let mut organisation = Organisation::default();
    let production = organisation
        .add_folder(FolderId::ROOT, "  Production ")
        .unwrap();
    let web = organisation.add_folder(production, "Web").unwrap();
    assert_eq!(organisation.path(production), "Production");
    assert_eq!(organisation.path(web), "Production/Web");
    assert_eq!(organisation.path(FolderId::ROOT), "");
    assert_eq!(organisation.find_folder("production/WEB"), Some(web));
    assert_eq!(organisation.find_folder(""), Some(FolderId::ROOT));
    assert_eq!(organisation.find_folder("Production/Db"), None);
}

#[test]
fn a_folder_name_is_unique_among_its_neighbours() {
    let mut organisation = Organisation::default();
    let production = organisation
        .add_folder(FolderId::ROOT, "Production")
        .unwrap();
    assert_eq!(
        organisation.add_folder(FolderId::ROOT, "production"),
        Err(OrganisationError::NameTaken("production".to_owned()))
    );
    organisation.add_folder(production, "Production").unwrap();
    for wrong in ["", "  ", "a/b", "a\u{7}b", "a@b", "a,b", "a:b"] {
        assert!(matches!(
            organisation.add_folder(FolderId::ROOT, wrong),
            Err(OrganisationError::BadName(_))
        ));
    }
}

#[test]
fn the_folder_to_file_into_is_fixed() {
    let mut organisation = Organisation::default();
    let fixed = Err(OrganisationError::FixedFolder);
    assert_eq!(
        organisation.rename_folder(FolderId::UNSORTED, "Else"),
        fixed
    );
    assert_eq!(organisation.remove_folder(FolderId::UNSORTED), fixed);
    assert_eq!(organisation.remove_folder(FolderId::ROOT), fixed);
    assert_eq!(
        organisation.add_folder(FolderId::UNSORTED, "Below"),
        Err(OrganisationError::FixedFolder)
    );
    // It holds discovered servers only, and may carry settings.
    assert_eq!(
        organisation.add_server(manual("web", FolderId::UNSORTED)),
        Err(OrganisationError::FixedFolder)
    );
    let settings = ServerSettings {
        user: Some("admin".to_owned()),
        ..ServerSettings::default()
    };
    organisation
        .set_folder_settings(FolderId::UNSORTED, settings.clone())
        .unwrap();
    // The account becomes an identity, the one the folder opens with.
    assert_eq!(
        organisation.folder_settings(FolderId::UNSORTED),
        Some(&ServerSettings {
            identity: Some("admin".to_owned()),
            ..ServerSettings::default()
        })
    );
    assert_eq!(organisation.identities()[0].user.as_deref(), Some("admin"));
    assert_eq!(
        organisation.set_folder_settings(FolderId::ROOT, settings),
        Err(OrganisationError::FixedFolder)
    );
}

#[test]
fn a_folder_moves_but_never_into_itself() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let b = organisation.add_folder(a, "b").unwrap();
    let c = organisation.add_folder(FolderId::ROOT, "c").unwrap();
    assert_eq!(
        organisation.move_folder(a, b),
        Err(OrganisationError::FolderCycle)
    );
    assert_eq!(
        organisation.move_folder(a, a),
        Err(OrganisationError::FolderCycle)
    );
    organisation.move_folder(b, c).unwrap();
    assert_eq!(organisation.path(b), "c/b");
    organisation.add_folder(a, "c").unwrap();
    assert_eq!(
        organisation.move_folder(c, a),
        Err(OrganisationError::NameTaken("c".to_owned()))
    );
}

#[test]
fn removing_a_folder_moves_its_content_up() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let b = organisation.add_folder(a, "b").unwrap();
    let c = organisation.add_folder(b, "c").unwrap();
    let server = organisation.add_server(manual("web", b)).unwrap();
    organisation.place(&[discovered("db")], b).unwrap();
    organisation.remove_folder(b).unwrap();
    assert_eq!(organisation.path(c), "a/c");
    assert_eq!(organisation.server(server).unwrap().folder, a);
    assert_eq!(organisation.folder_of(&discovered("db")), a);
}

#[test]
fn what_a_removed_folder_held_is_sorted_again_or_removed() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let b = organisation.add_folder(a, "b").unwrap();
    let c = organisation.add_folder(b, "c").unwrap();
    let web = organisation.add_server(manual("web", b)).unwrap();
    let below = organisation.add_server(manual("below", c)).unwrap();
    organisation.place(&[discovered("db")], b).unwrap();
    let mut removed = organisation.clone();

    organisation.remove_folder_with(b, false, false).unwrap();
    assert_eq!(organisation.server(web).unwrap().folder, FolderId::UNSORTED);
    assert_eq!(
        organisation.folder_of(&discovered("db")),
        FolderId::UNSORTED
    );
    // Folders inside keep what they hold, and move up.
    assert_eq!(organisation.server(below).unwrap().folder, c);
    assert_eq!(organisation.path(c), "a/c");
    // A server added by hand that waits there can be saved as it is.
    organisation
        .update_server(web, manual("web", FolderId::UNSORTED))
        .unwrap();

    // A server of the directory cannot be removed: it waits again.
    removed.remove_folder_with(b, true, false).unwrap();
    assert!(removed.server(web).is_none());
    assert_eq!(removed.folder_of(&discovered("db")), FolderId::UNSORTED);
    assert_eq!(removed.server(below).unwrap().folder, c);
}

#[test]
fn removing_a_folder_never_makes_two_of_a_name() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    organisation.add_server(manual("web", a)).unwrap();
    organisation
        .add_server(manual("web", FolderId::ROOT))
        .unwrap();
    let before = organisation.clone();
    assert_eq!(
        organisation.remove_folder(a),
        Err(OrganisationError::NameTaken("web".to_owned()))
    );
    assert_eq!(organisation, before);
}

#[test]
fn a_manual_server_is_added_changed_and_removed() {
    let mut organisation = Organisation::default();
    let id = organisation
        .add_server(NewServer {
            name: " Web server ".to_owned(),
            address: " 192.0.2.10 ".to_owned(),
            folder: FolderId::ROOT,
            tags: vec!["Web".to_owned(), " web ".to_owned(), "prod".to_owned()],
            ..NewServer::default()
        })
        .unwrap();
    let server = organisation.server(id).unwrap();
    assert_eq!(server.name, "Web server");
    assert_eq!(server.address, "192.0.2.10");
    // The case does not distinguish tags.
    assert_eq!(server.tags, ["prod", "Web"]);
    organisation
        .update_server(id, manual("web", FolderId::ROOT))
        .unwrap();
    assert_eq!(organisation.server(id).unwrap().address, "web.example.test");
    organisation.remove_server(id).unwrap();
    assert!(organisation.server(id).is_none());
    assert_eq!(
        organisation.remove_server(id),
        Err(OrganisationError::NoSuchServer)
    );
}

#[test]
fn identifiers_are_never_given_twice() {
    let mut organisation = Organisation::default();
    let first = organisation
        .add_server(manual("a", FolderId::ROOT))
        .unwrap();
    organisation.remove_server(first).unwrap();
    let second = organisation
        .add_server(manual("a", FolderId::ROOT))
        .unwrap();
    assert_ne!(first, second);
}

#[test]
fn a_server_name_is_unique_in_its_folder_only() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    organisation.add_server(manual("db", a)).unwrap();
    let other = organisation
        .add_server(manual("db", FolderId::ROOT))
        .unwrap();
    assert_eq!(
        organisation.add_server(manual("DB", a)),
        Err(OrganisationError::NameTaken("DB".to_owned()))
    );
    assert_eq!(
        organisation.place(&[ServerId::Manual(other)], a),
        Err(OrganisationError::NameTaken("db".to_owned()))
    );
    // Saving a server as it is changes nothing and is not refused.
    organisation
        .update_server(other, manual("db", FolderId::ROOT))
        .unwrap();
}

#[test]
fn what_cannot_be_typed_as_a_destination_is_refused() {
    let mut organisation = Organisation::default();
    for name in ["", "a/b", "a@b", "a,b", "a:22", "-a", "a\nb"] {
        let server = NewServer {
            name: name.to_owned(),
            address: "host.test".to_owned(),
            ..NewServer::default()
        };
        assert!(
            matches!(
                organisation.add_server(server),
                Err(OrganisationError::BadName(_))
            ),
            "{name:?}"
        );
    }
    for address in ["", "a b", "a/b", "host:22", "-oProxyCommand=x", "a@b"] {
        let server = NewServer {
            name: "ok".to_owned(),
            address: address.to_owned(),
            ..NewServer::default()
        };
        assert!(
            matches!(
                organisation.add_server(server),
                Err(OrganisationError::BadAddress(_))
            ),
            "{address:?}"
        );
    }
    organisation
        .add_server(NewServer {
            name: "six".to_owned(),
            address: "2001:db8::1".to_owned(),
            ..NewServer::default()
        })
        .unwrap();
    for tag in ["a,b", "a|b", "a\tb"] {
        let server = NewServer {
            tags: vec![tag.to_owned()],
            ..manual("tagged", FolderId::ROOT)
        };
        assert_eq!(
            organisation.add_server(server),
            Err(OrganisationError::BadTag(tag.to_owned()))
        );
    }
    assert_eq!(
        organisation.add_server(manual("lost", FolderId(99))),
        Err(OrganisationError::NoSuchFolder)
    );
}

#[test]
fn settings_that_could_not_be_applied_are_refused() {
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    for user in ["", "-x", "a b"] {
        let settings = ServerSettings {
            user: Some(user.to_owned()),
            ..ServerSettings::default()
        };
        assert_eq!(
            organisation.set_folder_settings(folder, settings),
            Err(OrganisationError::BadAccount(user.to_owned()))
        );
    }
    let port = ServerSettings {
        port: Some(0),
        ..ServerSettings::default()
    };
    assert_eq!(
        organisation.set_folder_settings(folder, port),
        Err(OrganisationError::BadPort)
    );
    for jump in ["", "a b", "-x", "a,b", "@host"] {
        let settings = ServerSettings {
            jumps: Some(vec![Jump::Written(jump.to_owned())]),
            ..ServerSettings::default()
        };
        assert_eq!(
            organisation.set_folder_settings(folder, settings),
            Err(OrganisationError::BadJump(jump.to_owned())),
            "{jump:?}"
        );
    }
    let methods = ServerSettings {
        methods: Some(Vec::new()),
        ..ServerSettings::default()
    };
    assert_eq!(
        organisation.set_folder_settings(folder, methods),
        Err(OrganisationError::NoMethod)
    );
}

#[test]
fn a_discovered_server_is_filed_tagged_and_set_but_stays_the_directorys() {
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let web = discovered("web");
    assert_eq!(organisation.folder_of(&web), FolderId::UNSORTED);
    organisation
        .place(std::slice::from_ref(&web), folder)
        .unwrap();
    organisation
        .add_tag(std::slice::from_ref(&web), " critical ")
        .unwrap();
    organisation
        .add_tag(std::slice::from_ref(&web), "Critical")
        .unwrap();
    let settings = ServerSettings {
        port: Some(2222),
        ..ServerSettings::default()
    };
    organisation.set_settings(&web, settings.clone()).unwrap();
    // The name is that of the directory, whatever its case.
    let note = organisation.note("WEB.sgkterm.test").unwrap();
    assert_eq!(note.folder, folder);
    assert_eq!(note.tags, ["critical"]);
    assert_eq!(note.settings, settings);
    organisation
        .remove_tag(std::slice::from_ref(&web), "CRITICAL")
        .unwrap();
    assert!(
        organisation
            .note("web.sgkterm.test")
            .unwrap()
            .tags
            .is_empty()
    );
    organisation
        .place(std::slice::from_ref(&web), FolderId::UNSORTED)
        .unwrap();
    assert_eq!(organisation.folder_of(&web), FolderId::UNSORTED);
}

#[test]
fn several_servers_move_together_or_not_at_all() {
    let mut organisation = Organisation::default();
    let a = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let web = organisation
        .add_server(manual("web", FolderId::ROOT))
        .unwrap();
    let before = organisation.clone();
    let ids = [discovered("db"), ServerId::Manual(web)];
    // A manual server cannot wait to be filed.
    assert_eq!(
        organisation.place(&ids, FolderId::UNSORTED),
        Err(OrganisationError::FixedFolder)
    );
    assert_eq!(organisation, before);
    assert_eq!(
        organisation.add_tag(&[discovered("db"), ServerId::Manual(99)], "x"),
        Err(OrganisationError::NoSuchServer)
    );
    assert_eq!(organisation, before);
    organisation.place(&ids, a).unwrap();
    assert_eq!(organisation.folder_of(&ids[0]), a);
    assert_eq!(organisation.folder_of(&ids[1]), a);
}

#[test]
fn removing_a_jump_host_keeps_the_way_it_led() {
    let mut organisation = Organisation::default();
    let gateway = organisation
        .add_server(NewServer {
            name: "gateway".to_owned(),
            address: "192.0.2.1".to_owned(),
            settings: ServerSettings {
                user: Some("jump".to_owned()),
                port: Some(2200),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let jump = Jump::Server {
        server: ServerId::Manual(gateway),
        user: None,
        port: None,
    };
    let folder = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        jumps: Some(vec![jump]),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(folder, settings).unwrap();
    organisation.remove_server(gateway).unwrap();
    assert_eq!(
        organisation.folder_settings(folder).unwrap().jumps,
        Some(vec![Jump::Written("jump@192.0.2.1:2200".to_owned())])
    );
}

/// An organisation using everything the file can hold.
fn full() -> Organisation {
    let mut organisation = Organisation::default();
    let production = organisation
        .add_folder(FolderId::ROOT, "Production")
        .unwrap();
    let settings = ServerSettings {
        user: Some("admin".to_owned()),
        port: Some(2222),
        jumps: Some(Vec::new()),
        key_file: Some(String::new()),
        methods: Some(vec![MethodGroup::Keys, MethodGroup::Password]),
        delegation: Some(TicketDelegation::TrustedServers),
        colour: Some(AlertColour::Red),
        sensitive: None,
        forward_agent: None,
        summary: None,
        script: None,
        env: None,
        fill_passwords: None,
        resume: None,
        record: None,
        proxy: None,
        ..ServerSettings::default()
    };
    organisation
        .set_folder_settings(production, settings.clone())
        .unwrap();
    organisation
        .set_folder_settings(FolderId::UNSORTED, settings.clone())
        .unwrap();
    let gateway = organisation
        .add_server(manual("gateway", production))
        .unwrap();
    organisation
        .add_server(NewServer {
            name: "linked".to_owned(),
            link: Some("linked".to_owned()),
            folder: production,
            tags: vec!["x".to_owned()],
            settings: ServerSettings {
                jumps: Some(vec![
                    Jump::Written("user@192.0.2.9:22".to_owned()),
                    Jump::Server {
                        server: ServerId::Manual(gateway),
                        user: Some("root".to_owned()),
                        port: None,
                    },
                    Jump::Server {
                        server: discovered("bastion"),
                        user: None,
                        port: Some(22),
                    },
                ]),
                colour: Some(AlertColour::Off),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    organisation
        .set_settings(&discovered("web"), settings)
        .unwrap();
    organisation
}

#[test]
fn the_organisation_is_kept_in_a_file_for_its_owner_only() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    assert_eq!(Organisation::load(&file), Ok(Organisation::default()));
    let organisation = full();
    organisation.save(&file).unwrap();
    assert_eq!(Organisation::load(&file), Ok(organisation));
    assert!(fs::read_to_string(&file).unwrap().contains("version = 1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_file_that_cannot_be_trusted_is_said_so() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let damaged = [
        "version = 1\n[[folder]\n",
        // An unknown part would be lost when writing.
        "version = 1\nsurprise = true\n",
        "next_id = 3\n",
        // A folder without a parent, a cycle, an identifier given twice.
        "version = 1\n[[folder]]\nid = 2\nname = \"a\"\nparent = 7\n",
        "version = 1\n[[folder]]\nid = 2\nname = \"a\"\nparent = 3\n\
         [[folder]]\nid = 3\nname = \"b\"\nparent = 2\n",
        "version = 1\n[[folder]]\nid = 2\nname = \"a\"\nparent = 0\n\
         [[folder]]\nid = 2\nname = \"b\"\nparent = 0\n",
        "version = 1\n[[server]]\nid = 2\nname = \"a\"\naddress = \"a\"\nfolder = 9\n",
        "version = 1\n[[server]]\nid = 2\nname = \"a\"\naddress = \"a b\"\nfolder = 0\n",
    ];
    for content in damaged {
        fs::write(&file, content).unwrap();
        assert!(
            matches!(Organisation::load(&file), Err(LoadError::Damaged(_))),
            "{content:?}"
        );
    }
    fs::write(&file, "version = 15\nsurprise = true\n").unwrap();
    assert_eq!(Organisation::load(&file), Err(LoadError::Newer));
    assert!(matches!(
        Organisation::load(folder.path()),
        Err(LoadError::Unreadable(_))
    ));
}

#[test]
fn a_file_without_a_sensitive_mark_stays_readable_by_the_previous_version() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    // As the previous version wrote it.
    let before = "version = 1\n[[folder]]\nid = 8\nname = \"a\"\nparent = 0\n";
    fs::write(&file, before).unwrap();
    let mut organisation = Organisation::load(&file).unwrap();
    let written = |organisation: &Organisation| {
        organisation.save(&file).unwrap();
        fs::read_to_string(&file).unwrap()
    };
    assert!(written(&organisation).starts_with("version = 1\n"));

    // A mark, even one saying no, is something it cannot read.
    for sensitive in [true, false] {
        let settings = ServerSettings {
            sensitive: Some(sensitive),
            ..ServerSettings::default()
        };
        organisation
            .set_folder_settings(FolderId(8), settings)
            .unwrap();
        let content = written(&organisation);
        assert!(content.starts_with("version = 2\n"), "{content}");
        assert_eq!(Organisation::load(&file).unwrap(), organisation);
    }

    organisation
        .set_folder_settings(FolderId(8), ServerSettings::default())
        .unwrap();
    assert!(written(&organisation).starts_with("version = 1\n"));
}

#[test]
fn lending_the_agent_raises_the_version_further() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    for (lent, sensitive) in [(true, None), (false, Some(true))] {
        let settings = ServerSettings {
            forward_agent: Some(lent),
            sensitive,
            ..ServerSettings::default()
        };
        organisation.set_folder_settings(marked, settings).unwrap();
        organisation.save(&file).unwrap();
        // Even saying no is something the previous versions cannot read.
        let content = fs::read_to_string(&file).unwrap();
        assert!(content.starts_with("version = 3\n"), "{content}");
        assert_eq!(Organisation::load(&file).unwrap(), organisation);
    }
}

#[test]
fn a_mark_on_a_server_or_on_what_waits_raises_the_version_too() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let marked = ServerSettings {
        sensitive: Some(true),
        ..ServerSettings::default()
    };
    let version = |organisation: &Organisation| {
        organisation.save(&file).unwrap();
        let content = fs::read_to_string(&file).unwrap();
        content.lines().next().unwrap().to_owned()
    };

    let mut on_server = Organisation::default();
    on_server
        .add_server(NewServer {
            settings: marked.clone(),
            ..manual("db", FolderId::ROOT)
        })
        .unwrap();
    assert_eq!(version(&on_server), "version = 2");

    let mut waiting = Organisation::default();
    waiting
        .set_folder_settings(FolderId::UNSORTED, marked.clone())
        .unwrap();
    assert_eq!(version(&waiting), "version = 2");

    let mut noted = Organisation::default();
    noted.set_settings(&discovered("a"), marked).unwrap();
    assert_eq!(version(&noted), "version = 2");
    assert_eq!(Organisation::load(&file).unwrap(), noted);
}

#[test]
fn identifiers_go_on_from_a_file_written_by_hand() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    fs::write(
        &file,
        "version = 1\n[[folder]]\nid = 8\nname = \"a\"\nparent = 0\n",
    )
    .unwrap();
    let mut organisation = Organisation::load(&file).unwrap();
    let added = organisation.add_folder(FolderId::ROOT, "b").unwrap();
    assert_eq!(added, FolderId(9));
}

#[test]
fn an_archived_server_keeps_what_was_noted_until_it_is_forgotten() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let mut inventory = Inventory::default();
    inventory.apply("SGKTERM.TEST", &found(&names), now());
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "kept").unwrap();
    organisation.place(&[discovered("a")], folder).unwrap();

    let gone = inventory.apply("SGKTERM.TEST", &found(&names[1..]), now() + DAY);
    organisation.forget(&gone.forgotten);
    assert_eq!(organisation.folder_of(&discovered("a")), folder);

    // Back within thirty days, it finds its place again.
    let back = inventory.apply("SGKTERM.TEST", &found(&names), now() + 20 * DAY);
    organisation.forget(&back.forgotten);
    assert_eq!(organisation.folder_of(&discovered("a")), folder);

    inventory.apply("SGKTERM.TEST", &found(&names[1..]), now() + 30 * DAY);
    let late = inventory.apply("SGKTERM.TEST", &found(&names[1..]), now() + 61 * DAY);
    assert_eq!(late.forgotten, ["a.sgkterm.test"]);
    // Forgetting alone is nothing to tell.
    assert!(late.is_empty());
    organisation.forget(&late.forgotten);
    assert!(organisation.note("a.sgkterm.test").is_none());
}

#[test]
fn losing_the_list_of_discovered_servers_loses_nothing_noted() {
    let mut organisation = Organisation::default();
    organisation.add_tag(&[discovered("a")], "kept").unwrap();
    // A list read anew knows nothing yet, and forgets nothing.
    let changes = Inventory::default().apply("SGKTERM.TEST", &found(&["b"]), now());
    organisation.forget(&changes.forgotten);
    assert!(organisation.note("a.sgkterm.test").is_some());
}

#[test]
fn the_inventory_of_an_earlier_version_is_read_as_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("inventory.toml");
    let written = "realm = \"SGKTERM.TEST\"\nreader = \"alice@SGKTERM.TEST\"\n\
                   read_at = 1900000000\nrules_read_once = true\nawaiting = []\narchived = []\n\
                   \n[[servers]]\nname = \"web.sgkterm.test\"\naccess = \"verified\"\n\
                   keys = [\"ssh-ed25519 AAAA\"]\ngroups = [\"web\"]\n";
    fs::write(&file, written).unwrap();
    let inventory = Inventory::load(&file).unwrap();
    assert_eq!(inventory.servers().len(), 1);
    inventory.save(&file).unwrap();
    assert_eq!(Inventory::load(&file).unwrap(), inventory);
    assert!(!fs::read_to_string(&file).unwrap().contains("folder"));
}

#[test]
fn a_name_cannot_disguise_itself() {
    let mut organisation = Organisation::default();
    // Characters reversing the reading order, quotes in a path, endless names.
    for name in ["a\u{202e}b", "a\u{2066}b", &"x".repeat(501)] {
        assert!(matches!(
            organisation.add_folder(FolderId::ROOT, name),
            Err(OrganisationError::BadName(_))
        ));
        assert!(matches!(
            organisation.add_server(manual(name, FolderId::ROOT)),
            Err(OrganisationError::BadName(_) | OrganisationError::BadAddress(_))
        ));
        assert!(matches!(
            organisation.save_view(name, "x"),
            Err(OrganisationError::BadName(_))
        ));
        assert!(matches!(
            organisation.add_tag(&[discovered("a")], name),
            Err(OrganisationError::BadTag(_))
        ));
    }
    // A quote would break the criterion naming the folder.
    assert!(matches!(
        organisation.add_folder(FolderId::ROOT, "a\"b"),
        Err(OrganisationError::BadName(_))
    ));
}

#[test]
fn a_summary_setting_raises_the_version_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    for summary in [true, false] {
        let settings = ServerSettings {
            summary: Some(summary),
            ..ServerSettings::default()
        };
        organisation.set_folder_settings(marked, settings).unwrap();
        organisation.save(&file).unwrap();
        let content = fs::read_to_string(&file).unwrap();
        assert!(content.starts_with("version = 4\n"), "{content}");
        assert_eq!(Organisation::load(&file).unwrap(), organisation);
    }
}

#[test]
fn an_opening_script_raises_the_version_once_more_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        script: Some("cd /srv".to_owned()),
        env: None,
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(marked, settings).unwrap();
    organisation.save(&file).unwrap();
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with("version = 5\n"), "{content}");
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
}

#[test]
fn resuming_with_tmux_raises_the_version_once_more_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        resume: Some(false),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(marked, settings).unwrap();
    organisation.save(&file).unwrap();
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with("version = 6\n"), "{content}");
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
}

#[test]
fn recording_raises_the_version_once_more_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        record: Some(Record::Replay),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(marked, settings).unwrap();
    organisation.save(&file).unwrap();
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with("version = 7\n"), "{content}");
    assert!(content.contains("record = \"replay\""), "{content}");
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
}

#[test]
fn a_proxy_raises_the_version_once_more_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        proxy: Some("socks5://alice@proxy.example.test:1080".to_owned()),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(marked, settings).unwrap();
    organisation.save(&file).unwrap();
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with("version = 8\n"), "{content}");
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
}

#[test]
fn an_agent_raises_the_version_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let settings = ServerSettings {
        agent: Some("~/.ssh/proton-pass-ssh-agent.sock".to_owned()),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(marked, settings).unwrap();
    organisation.save(&file).unwrap();
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with("version = 14\n"), "{content}");
    assert!(content.contains("agent = \"~/.ssh/proton-pass-ssh-agent.sock\""));
    assert_eq!(Organisation::load(&file).unwrap(), organisation);
    // Without it, the file stays in the version it needs.
    let mut plain = Organisation::default();
    plain.add_folder(FolderId::ROOT, "a").unwrap();
    plain.save(&file).unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with("version = 1\n")
    );
}

#[test]
fn a_proxy_that_cannot_be_used_is_refused_and_none_cuts_the_one_above() {
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    let with = |proxy: &str| ServerSettings {
        proxy: Some(proxy.to_owned()),
        ..ServerSettings::default()
    };
    for bad in [
        "proxy.example.test",
        "socks5://alice:secret@proxy.example.test",
        "ftp://proxy.example.test",
    ] {
        assert!(
            organisation.set_folder_settings(folder, with(bad)).is_err(),
            "{bad}"
        );
    }
    assert!(organisation.set_folder_settings(folder, with("")).is_ok());
    assert!(
        organisation
            .set_folder_settings(folder, with("http://proxy.example.test:8080"))
            .is_ok()
    );
}

#[test]
fn a_script_with_a_control_character_is_refused() {
    let mut organisation = Organisation::default();
    let marked = organisation.add_folder(FolderId::ROOT, "a").unwrap();
    for bad in ["ls\r", "a\u{1b}[2J"] {
        let settings = ServerSettings {
            script: Some(bad.to_owned()),
            env: None,
            ..ServerSettings::default()
        };
        assert!(
            organisation.set_folder_settings(marked, settings).is_err(),
            "{bad:?}"
        );
    }
}

/// An earlier build would not know the setting: the file says it is newer, only
/// while the setting is on.
#[test]
fn filling_everywhere_is_kept_and_raises_the_version_only_while_on() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    assert!(!organisation.fills_everywhere());
    organisation.set_fill_everywhere(true);
    organisation.save(&file).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("version = 9\n"), "{written}");
    assert!(Organisation::load(&file).unwrap().fills_everywhere());
    organisation.set_fill_everywhere(false);
    organisation.save(&file).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("version = 1\n"), "{written}");
}
