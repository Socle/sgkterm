// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What discoveries do to the inventory, and when they happen.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    dialog::{Dialog, Role, Target},
    discovery::{Access, DirectoryError, DirectoryKind, DiscoveredServer, Discovery, Gap, Part},
    i18n::Language,
    inventory::{DirectorySettings, Inventory, Schedule},
    ticket::{Held, TicketStatus},
};

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
const REALM: &str = "SGKTERM.TEST";

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

fn server(name: &str, access: Access) -> DiscoveredServer {
    DiscoveredServer {
        name: format!("{name}.sgkterm.test"),
        keys: vec![format!("ssh-ed25519 {name}")],
        groups: vec!["web".to_owned()],
        access,
    }
}

/// A discovery that read everything.
fn complete(names: &[&str]) -> Discovery {
    Discovery {
        servers: names
            .iter()
            .map(|name| server(name, Access::Verified))
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: DirectoryKind::FreeIpa,
    }
}

fn incomplete(names: &[&str]) -> Discovery {
    Discovery {
        gaps: vec![Gap::Cut(Part::Hosts)],
        ..complete(names)
    }
}

fn unread(names: &[&str]) -> Discovery {
    Discovery {
        servers: names
            .iter()
            .map(|name| server(name, Access::Unverified))
            .collect(),
        rules_read: false,
        gaps: vec![Gap::NoRules],
        kind: DirectoryKind::FreeIpa,
    }
}

fn roles(dialog: &Dialog) -> Vec<Role> {
    dialog.buttons.iter().map(|button| button.role).collect()
}

/// The short names of the servers of an inventory.
fn names(inventory: &Inventory) -> Vec<&str> {
    inventory
        .servers()
        .iter()
        .map(|server| server.name.split('.').next().unwrap())
        .collect()
}

fn short(names: &[String]) -> Vec<&str> {
    names
        .iter()
        .map(|name| name.split('.').next().unwrap())
        .collect()
}

const TEN: [&str; 10] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];

#[test]
fn a_first_discovery_fills_the_inventory() {
    let mut inventory = Inventory::default();
    let changes = inventory.apply(REALM, &complete(&["web2", "web1"]), now());
    assert_eq!(short(&changes.added), ["web1", "web2"]);
    assert!(changes.removed.is_empty() && changes.awaiting.is_empty());
    assert_eq!(names(&inventory), ["web1", "web2"]);
    assert_eq!(inventory.realm(), Some(REALM));
    assert_eq!(inventory.read_at(), Some(now()));
    // Nothing new the second time.
    let changes = inventory.apply(REALM, &complete(&["web1", "web2"]), now() + HOUR);
    assert!(changes.is_empty(), "{changes:?}");
}

#[test]
fn only_a_complete_discovery_removes_a_server() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    let changes = inventory.apply(REALM, &incomplete(&TEN[1..]), now() + HOUR);
    assert!(changes.is_empty(), "{changes:?}");
    assert_eq!(names(&inventory), TEN);
    // What it brings is taken all the same.
    let changes = inventory.apply(REALM, &incomplete(&["new"]), now() + HOUR);
    assert_eq!(short(&changes.added), ["new"]);
    assert_eq!(inventory.servers().len(), 11);

    let changes = inventory.apply(REALM, &complete(&TEN[1..]), now() + 2 * HOUR);
    assert_eq!(short(&changes.removed), ["a", "new"]);
    assert_eq!(names(&inventory), TEN[1..]);
    assert_eq!(short(&inventory.archived_names()), ["a", "new"]);
}

#[test]
fn removing_more_than_a_fifth_waits_for_a_confirmation() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    // Two of ten go at once; the third asks.
    let changes = inventory.apply(REALM, &complete(&TEN[2..]), now());
    assert_eq!(short(&changes.removed), ["a", "b"]);

    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    let mut found: Vec<&str> = TEN[3..].to_vec();
    found.push("new");
    let changes = inventory.apply(REALM, &complete(&found), now());
    assert_eq!(short(&changes.awaiting), ["a", "b", "c"]);
    assert_eq!(short(&changes.added), ["new"]);
    assert!(changes.removed.is_empty());
    assert_eq!(inventory.servers().len(), 11);
    assert_eq!(short(inventory.awaiting()), ["a", "b", "c"]);

    let mut kept = inventory.clone();
    kept.keep_awaiting();
    assert!(kept.awaiting().is_empty());
    assert_eq!(kept.servers().len(), 11);

    let removed = inventory.confirm_removals(now() + HOUR);
    assert_eq!(short(&removed), ["a", "b", "c"]);
    assert_eq!(inventory.servers().len(), 8);
    assert!(inventory.awaiting().is_empty());
}

#[test]
fn a_server_found_again_no_longer_awaits_removal() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&["a", "b"]), now());
    inventory.apply(REALM, &complete(&[]), now());
    assert_eq!(inventory.awaiting().len(), 2);
    inventory.apply(REALM, &complete(&["a", "b"]), now() + HOUR);
    assert!(inventory.awaiting().is_empty());
}

#[test]
fn removed_servers_are_kept_thirty_days_and_come_back() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    inventory.apply(REALM, &complete(&TEN[1..]), now());
    let changes = inventory.apply(REALM, &complete(&TEN), now() + 29 * DAY);
    assert_eq!(short(&changes.returned), ["a"]);
    assert!(changes.added.is_empty());
    assert!(inventory.archived_names().is_empty());

    inventory.apply(REALM, &complete(&TEN[1..]), now() + 30 * DAY);
    assert_eq!(inventory.archived_names().len(), 1);
    inventory.apply(REALM, &incomplete(&[]), now() + 61 * DAY);
    assert!(inventory.archived_names().is_empty());
    let changes = inventory.apply(REALM, &complete(&TEN), now() + 62 * DAY);
    assert_eq!(short(&changes.added), ["a"]);
}

#[test]
fn rules_never_read_bring_every_host_as_unverified() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &unread(&["a", "b"]), now());
    assert_eq!(names(&inventory), ["a", "b"]);
    assert!(
        inventory
            .servers()
            .iter()
            .all(|server| server.access == Access::Unverified)
    );
    // Once read, the rules decide.
    inventory.apply(REALM, &complete(&["a"]), now() + HOUR);
    assert_eq!(inventory.awaiting(), ["b.sgkterm.test"]);
    assert_eq!(inventory.servers()[0].access, Access::Verified);
}

#[test]
fn rules_that_stop_being_readable_bring_nothing_unverified() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&["a"]), now());
    let changes = inventory.apply(REALM, &unread(&["a", "b"]), now() + HOUR);
    assert!(changes.is_empty(), "{changes:?}");
    assert_eq!(names(&inventory), ["a"]);
    // What was verified stays so.
    assert_eq!(inventory.servers()[0].access, Access::Verified);
}

#[test]
fn keys_follow_the_directory_but_are_not_lost_to_a_partial_reading() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&["a"]), now());
    let mut hidden = incomplete(&["a"]);
    hidden.servers[0].keys.clear();
    inventory.apply(REALM, &hidden, now() + HOUR);
    assert_eq!(inventory.servers()[0].keys, ["ssh-ed25519 a"]);

    let mut renewed = incomplete(&["a"]);
    renewed.servers[0].keys = vec!["ssh-ed25519 renewed".to_owned()];
    inventory.apply(REALM, &renewed, now() + HOUR);
    assert_eq!(inventory.servers()[0].keys, ["ssh-ed25519 renewed"]);

    let mut removed = complete(&["a"]);
    removed.servers[0].keys.clear();
    inventory.apply(REALM, &removed, now() + 2 * HOUR);
    assert!(inventory.servers()[0].keys.is_empty());
}

#[test]
fn the_keys_of_the_inventory_are_found_by_name() {
    let mut inventory = Inventory::default();
    let mut found = complete(&["Web1"]);
    found.servers[0].name = "Web1.SGKterm.Test".to_owned();
    inventory.apply(REALM, &found, now());
    assert_eq!(
        inventory.keys().into_iter().collect::<Vec<_>>(),
        [(
            "web1.sgkterm.test".to_owned(),
            vec!["ssh-ed25519 Web1".to_owned()]
        )]
    );
}

#[test]
fn the_inventory_is_kept_in_a_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sgkterm/inventory.toml");
    assert_eq!(Inventory::load(&file).unwrap(), Inventory::default());
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    inventory.apply(REALM, &complete(&TEN[1..]), now());
    inventory.apply(REALM, &complete(&[]), now());
    inventory.save(&file).unwrap();
    assert_eq!(Inventory::load(&file).unwrap(), inventory);
    // A damaged file is said so: writing over it would lose the archive.
    fs::write(&file, "servers = 3").unwrap();
    assert!(Inventory::load(&file).is_err());

    let file = folder.path().join("directory.toml");
    assert_eq!(DirectorySettings::load(&file), DirectorySettings::default());
    let settings = DirectorySettings {
        realm: Some(REALM.to_owned()),
        server: Some("ldap.sgkterm.test".to_owned()),
        ..DirectorySettings::default()
    };
    settings.save(&file).unwrap();
    assert_eq!(DirectorySettings::load(&file), settings);
}

fn ticket(principal: &str, ends: SystemTime) -> TicketStatus {
    TicketStatus::Valid(Held {
        cache: "FILE:/tmp/ticket".to_owned(),
        principal: principal.to_owned(),
        starts: SystemTime::UNIX_EPOCH,
        ends,
        renewable_until: None,
    })
}

#[test]
fn a_discovery_follows_each_new_ticket_and_every_four_hours() {
    let mut schedule = Schedule::default();
    let first = ticket("alice@SGKTERM.TEST", now() + 10 * HOUR);
    assert!(!schedule.due(&TicketStatus::Absent, now()));
    // At the start, with a ticket.
    assert!(schedule.due(&first, now()));
    assert!(!schedule.due(&first, now() + HOUR));
    assert!(!schedule.due(&first, now() + 4 * HOUR - Duration::from_secs(1)));
    assert!(schedule.due(&first, now() + 4 * HOUR));
    let renewed = ticket("alice@SGKTERM.TEST", now() + 20 * HOUR);
    assert!(schedule.due(&renewed, now() + 5 * HOUR));
    let other = ticket("bob@SGKTERM.TEST", now() + 20 * HOUR);
    assert!(schedule.due(&other, now() + 5 * HOUR));
    // The same ticket coming back after an interruption is no news.
    assert!(!schedule.due(&TicketStatus::Absent, now() + 6 * HOUR));
    assert!(!schedule.due(&other, now() + 6 * HOUR));
}

/// An Active Directory read whole: it has no rules to read.
fn domain(names: &[&str]) -> Discovery {
    Discovery {
        servers: names
            .iter()
            .map(|name| server(name, Access::Unverified))
            .collect(),
        rules_read: false,
        gaps: Vec::new(),
        kind: DirectoryKind::ActiveDirectory,
    }
}

#[test]
fn an_active_directory_read_whole_removes_what_left_it() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &domain(&TEN), now());
    assert_eq!(inventory.kind(), DirectoryKind::ActiveDirectory);
    let changes = inventory.apply(REALM, &domain(&TEN[1..]), now());
    assert_eq!(short(&changes.removed), ["a"]);
    let cut = Discovery {
        gaps: vec![Gap::Cut(Part::Hosts)],
        ..domain(&TEN[2..])
    };
    assert!(inventory.apply(REALM, &cut, now()).removed.is_empty());
}

#[test]
fn a_realm_that_turns_out_to_be_a_domain_welcomes_its_computers() {
    let mut inventory = Inventory::default();
    // Rules were read once, by the other kind of reading.
    inventory.apply(REALM, &complete(&TEN), now());
    let more = [&TEN[..], &["z"]].concat();
    let changes = inventory.apply(REALM, &domain(&more), now());
    assert_eq!(short(&changes.added), ["z"]);
}

#[test]
fn the_kind_of_directory_is_kept_only_where_it_is_not_freeipa() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("inventory.toml");
    let mut inventory = Inventory::default();
    assert_eq!(inventory.kind(), DirectoryKind::FreeIpa);
    // The previous versions of SGKterm read the file as long as it says no more
    // than they know.
    inventory.apply(REALM, &complete(&TEN), now());
    inventory.save(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("kind"));
    inventory.apply(REALM, &domain(&TEN), now());
    inventory.save(&file).unwrap();
    let read = Inventory::load(&file).unwrap();
    assert_eq!(read.kind(), DirectoryKind::ActiveDirectory);
}

#[test]
fn where_the_inventory_stands_names_the_kind_read() {
    let mut inventory = Inventory::default();
    for language in Language::ALL {
        inventory.apply(REALM, &complete(&TEN), now());
        let said = language.inventory_status(false, true, &inventory, now());
        assert!(said.contains("FreeIPA"), "{said}");
        inventory.apply(REALM, &domain(&TEN), now());
        let said = language.inventory_status(false, true, &inventory, now());
        assert!(said.contains("Active Directory"), "{said}");
    }
}

#[test]
fn the_directory_chosen_is_kept_in_a_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("directory.toml");
    DirectorySettings::default().save(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
    let chosen = DirectorySettings {
        kind: Some(DirectoryKind::ActiveDirectory),
        windows: true,
        ..DirectorySettings::default()
    };
    chosen.save(&file).unwrap();
    assert_eq!(DirectorySettings::load(&file), chosen);
}

#[test]
fn the_kind_and_windows_computers_can_be_chosen() {
    let mut dialog =
        Dialog::directory_settings(Language::English, &DirectorySettings::default(), None);
    let offered = |dialog: &Dialog, label: &str| {
        let choice = dialog.choices.iter().find(|c| c.label.starts_with(label));
        let choice = choice.expect(label);
        (choice.options.clone(), choice.chosen)
    };
    assert_eq!(
        offered(&dialog, "Kind of directory"),
        (
            ["Recognised", "FreeIPA", "Active Directory"]
                .map(str::to_owned)
                .to_vec(),
            0
        )
    );
    assert_eq!(offered(&dialog, "Windows computers").1, 0);
    dialog.pick(0, 2);
    dialog.pick(1, 1);
    assert_eq!(
        dialog.directory_form(),
        DirectorySettings {
            kind: Some(DirectoryKind::ActiveDirectory),
            windows: true,
            ..DirectorySettings::default()
        }
    );
    let again = Dialog::directory_settings(Language::English, &dialog.directory_form(), None);
    assert_eq!(offered(&again, "Kind of directory").1, 2);
    assert_eq!(offered(&again, "Windows computers").1, 1);
}

#[test]
fn the_realm_and_directory_can_be_chosen() {
    let settings = DirectorySettings {
        realm: Some(REALM.to_owned()),
        ..DirectorySettings::default()
    };
    for language in Language::ALL {
        let plain = Dialog::directory_settings(language, &settings, None);
        let read = Dialog::directory_settings(language, &settings, Some("OTHER.TEST"));
        // It says what it is for, and what was read last.
        assert!(!plain.body.is_empty());
        // No kind of directory is taken for granted.
        assert!(!plain.title.contains("FreeIPA"), "{}", plain.title);
        let explained = plain.body.join(" ");
        assert!(explained.contains("FreeIPA"), "{explained}");
        assert!(explained.contains("Active Directory"), "{explained}");
        assert!(read.body.join(" ").contains("OTHER.TEST"));
    }
    let mut dialog = Dialog::directory_settings(Language::English, &settings, None);
    assert_eq!(roles(&dialog), [Role::Accept, Role::Cancel]);
    assert_eq!(dialog.fields[0].input.text(), REALM);
    dialog.focus(Target::Field(1));
    dialog
        .field_mut()
        .unwrap()
        .insert(" ldap.sgkterm.test:1389 ");
    assert_eq!(
        dialog.directory_form(),
        DirectorySettings {
            realm: Some(REALM.to_owned()),
            server: Some("ldap.sgkterm.test:1389".to_owned()),
            ..DirectorySettings::default()
        }
    );
}

#[test]
fn changes_are_told_in_every_language() {
    let mut inventory = Inventory::default();
    inventory.apply(REALM, &complete(&TEN), now());
    let removed = inventory.apply(REALM, &complete(&TEN[1..]), now());
    let awaiting = inventory.apply(REALM, &complete(&TEN[5..]), now());
    let added = inventory.apply(REALM, &complete(&["z"]), now());
    for language in Language::ALL {
        let said = language.inventory_changes(&removed).unwrap();
        assert!(said.contains("a.sgkterm.test"), "{said}");
        let said = language.inventory_changes(&awaiting).unwrap();
        assert!(said.contains('4'), "{said}");
        // Arrivals alone disturb nobody.
        let arrivals = sgkterm_core::inventory::Changes {
            awaiting: Vec::new(),
            ..added.clone()
        };
        assert_eq!(language.inventory_changes(&arrivals), None);
    }
}

#[test]
fn every_failure_of_the_directory_is_explained_in_every_language() {
    let (server, reason) = ("ldap.sgkterm.test".to_owned(), "because\u{1b}".to_owned());
    let failures = [
        DirectoryError::NotFound {
            realm: REALM.to_owned(),
        },
        DirectoryError::Unreachable {
            server: server.clone(),
            reason: reason.clone(),
        },
        DirectoryError::Refused {
            server: server.clone(),
            reason: reason.clone(),
        },
        DirectoryError::Failed {
            server: server.clone(),
            reason,
        },
        DirectoryError::Unsupported { server },
    ];
    for language in Language::ALL {
        let said: std::collections::BTreeSet<_> = failures
            .iter()
            .map(|failure| language.directory_error(failure))
            .collect();
        assert_eq!(said.len(), failures.len());
        assert!(said.iter().all(|text| !text.contains('\u{1b}')));
        let many: Vec<String> = (0..12).map(|rank| format!("server-{rank:02}")).collect();
        let waiting = language.awaiting_removal(&many);
        assert!(
            waiting.contains("server-07") && !waiting.contains("server-08"),
            "{waiting}"
        );
        assert!(waiting.contains("+4"), "{waiting}");
    }
}

#[test]
fn the_account_that_read_the_directory_stays_that_of_its_servers() {
    let account = |inventory: &Inventory, ticket| inventory.account_for(ticket);
    let mut read = Inventory::default();
    assert_eq!(account(&read, None), None);
    assert_eq!(
        account(&read, Some("alice@OTHER.TEST")),
        Some("alice".to_owned())
    );
    read.apply(REALM, &complete(&["a"]), now());
    read.read_by("carol@SGKTERM.TEST");
    // Without a ticket, or with that of another realm.
    for ticket in [None, Some("alice@OTHER.TEST")] {
        assert_eq!(account(&read, ticket), Some("carol".to_owned()));
    }
    // A ticket of the realm of the inventory speaks for itself.
    assert_eq!(
        account(&read, Some("dave@sgkterm.test")),
        Some("dave".to_owned())
    );
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("inventory.toml");
    read.save(&file).unwrap();
    assert_eq!(Inventory::load(&file).unwrap(), read);
    // A file written before accounts were kept still reads.
    let older: String = fs::read_to_string(&file)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("reader"))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&file, older).unwrap();
    assert_eq!(account(&Inventory::load(&file).unwrap(), None), None);
}
