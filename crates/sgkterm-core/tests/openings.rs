// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the session of a pane comes from, and how many open at a time.

use sgkterm_core::{
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation, ServerId},
    openings::Openings,
    origin::{Gone, Origin},
    recent::Destination,
};

#[test]
fn four_sessions_open_at_a_time() {
    let mut openings = Openings::default();
    for pane in 1..=6 {
        openings.queue(pane);
    }
    assert_eq!(openings.start(), [1, 2, 3, 4]);
    assert_eq!(openings.start(), [0; 0]);
    assert!(openings.is_waiting(&5));
    assert!(!openings.is_waiting(&1));

    // One opened, failed or closed lets the next one in.
    openings.settled(&2);
    assert_eq!(openings.start(), [5]);
    // A pane closed before its turn never starts.
    openings.settled(&6);
    openings.settled(&1);
    assert_eq!(openings.start(), [0; 0]);
    // Settling twice, or what was never queued, frees nothing more.
    openings.settled(&1);
    openings.settled(&99);
    for pane in 7..=9 {
        openings.queue(pane);
    }
    assert_eq!(openings.start(), [7]);
}

fn manual(name: &str, folder: FolderId) -> NewServer {
    NewServer {
        name: name.to_owned(),
        address: format!("{name}.example.test"),
        folder,
        ..NewServer::default()
    }
}

fn catalog(organisation: &Organisation) -> Catalog {
    Catalog::new(&Inventory::default(), organisation)
}

fn remote(typed: &str, server: Option<ServerId>) -> Origin {
    Origin::Remote {
        typed: Destination::new(typed, "bastion", "~/key"),
        server,
    }
}

fn reopened(origin: &Origin, organisation: &Organisation) -> String {
    origin
        .destination(&catalog(organisation))
        .unwrap()
        .unwrap()
        .server
}

#[test]
fn a_local_terminal_has_no_destination() {
    let destination = Origin::Local.destination(&Catalog::default());
    assert_eq!(destination, Ok(None));
}

#[test]
fn a_typed_destination_is_opened_as_typed() {
    let origin = remote("alice@host.example.test:2222", None);
    let destination = origin.destination(&Catalog::default()).unwrap().unwrap();
    assert_eq!(
        destination,
        Destination::new("alice@host.example.test:2222", "bastion", "~/key")
    );
}

#[test]
fn a_server_of_the_inventory_is_followed_when_renamed_or_moved() {
    let mut organisation = Organisation::default();
    let id = ServerId::Manual(
        organisation
            .add_server(manual("web", FolderId::ROOT))
            .unwrap(),
    );
    let origin = remote("web", Some(id.clone()));
    assert_eq!(reopened(&origin, &organisation), "web");

    let folder = organisation.add_folder(FolderId::ROOT, "Front").unwrap();
    let mut renamed = manual("site", folder);
    renamed.address = "web.example.test".to_owned();
    let ServerId::Manual(number) = id else {
        unreachable!()
    };
    organisation.update_server(number, renamed).unwrap();
    assert_eq!(reopened(&origin, &organisation), "site");

    // The account and port typed beside the name stay.
    let origin = remote("bob@web:2200", Some(id.clone()));
    assert_eq!(reopened(&origin, &organisation), "bob@site:2200");
    // A name now borne twice is written with its folder.
    organisation
        .add_server(manual("site", FolderId::ROOT))
        .unwrap();
    assert_eq!(reopened(&origin, &organisation), "bob@Front/site:2200");
}

#[test]
fn a_server_gone_from_the_inventory_is_said_gone() {
    let mut organisation = Organisation::default();
    let number = organisation
        .add_server(manual("web", FolderId::ROOT))
        .unwrap();
    let origin = remote("web", Some(ServerId::Manual(number)));
    organisation.remove_server(number).unwrap();
    assert_eq!(
        origin.destination(&catalog(&organisation)),
        Err(Gone("web".to_owned()))
    );
}
