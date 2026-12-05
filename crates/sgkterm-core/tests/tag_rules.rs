// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rules giving tags to servers by group or by name. Every name is invented.

use std::{fs, time::SystemTime};

use sgkterm_core::{
    discovery::{Access, DiscoveredServer, Discovery},
    inventory::{
        Catalog, Criterion, Inventory, NewServer, Organisation, OrganisationError, Query, ServerId,
    },
};

fn inventory(servers: &[(&str, &[&str])]) -> Inventory {
    let found = Discovery {
        servers: servers
            .iter()
            .map(|(name, groups)| DiscoveredServer {
                name: (*name).to_owned(),
                keys: vec![format!("ssh-ed25519 {name}")],
                groups: groups.iter().map(|group| (*group).to_owned()).collect(),
                access: Access::Verified,
            })
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
    };
    let mut inventory = Inventory::default();
    inventory.apply("SGKTERM.TEST", &found, SystemTime::UNIX_EPOCH);
    inventory
}

fn ruled(catalog: &Catalog, id: &ServerId) -> Vec<String> {
    catalog.entry(id).unwrap().ruled.clone()
}

fn discovered(name: &str) -> ServerId {
    ServerId::Discovered(name.to_owned())
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn every_rule_fitting_a_server_gives_it_its_tags() {
    let found = inventory(&[
        ("web1.sgkterm.test", &["front"]),
        ("db1.sgkterm.test", &["storage"]),
    ]);
    let mut organisation = Organisation::default();
    organisation
        .add_tag_rule(
            Criterion::Groups(words(&["front", "edge"])),
            &words(&["public", "web"]),
        )
        .unwrap();
    organisation
        .add_tag_rule(Criterion::Name("web*".to_owned()), &words(&["Web", "http"]))
        .unwrap();
    let manual = organisation
        .add_server(NewServer {
            name: "web-lab".to_owned(),
            address: "lab.sgkterm.test".to_owned(),
            ..NewServer::default()
        })
        .unwrap();
    let catalog = Catalog::new(&found, &organisation);

    assert_eq!(
        ruled(&catalog, &discovered("web1.sgkterm.test")),
        ["http", "public", "web"]
    );
    assert_eq!(ruled(&catalog, &ServerId::Manual(manual)), ["http", "Web"]);
    assert!(ruled(&catalog, &discovered("db1.sgkterm.test")).is_empty());
}

#[test]
fn tags_of_a_rule_follow_it_and_the_groups() {
    let name = "web1.sgkterm.test";
    let found = inventory(&[(name, &["front"])]);
    let mut organisation = Organisation::default();
    let rule = organisation
        .add_tag_rule(Criterion::Group("front".to_owned()), &words(&["public"]))
        .unwrap();
    let id = discovered(name);

    let left = inventory(&[(name, &[])]);
    assert!(ruled(&Catalog::new(&left, &organisation), &id).is_empty());

    organisation
        .update_tag_rule(rule, Criterion::Group("front".to_owned()), &words(&["dmz"]))
        .unwrap();
    assert_eq!(ruled(&Catalog::new(&found, &organisation), &id), ["dmz"]);

    organisation.remove_tag_rules(&[rule]).unwrap();
    assert!(ruled(&Catalog::new(&found, &organisation), &id).is_empty());
    assert_eq!(
        organisation.remove_tag_rules(&[rule]),
        Err(OrganisationError::NoSuchRule)
    );
}

#[test]
fn a_tag_of_a_rule_is_searched_like_the_others() {
    let found = inventory(&[("web1.sgkterm.test", &["front"])]);
    let mut organisation = Organisation::default();
    organisation
        .add_tag_rule(Criterion::Group("front".to_owned()), &words(&["public"]))
        .unwrap();
    let catalog = Catalog::new(&found, &organisation);
    let entry = catalog.entry(&discovered("web1.sgkterm.test")).unwrap();

    for text in ["tag:public", "publi"] {
        assert!(Query::new(text, &catalog).matches(entry), "{text}");
    }
}

#[test]
fn a_rule_needs_a_criterion_and_tags() {
    let mut organisation = Organisation::default();
    let group = Criterion::Group("front".to_owned());
    assert_eq!(
        organisation.add_tag_rule(group.clone(), &[]),
        Err(OrganisationError::NoTag)
    );
    assert_eq!(
        organisation.add_tag_rule(group, &words(&["a|b"])),
        Err(OrganisationError::BadTag("a|b".to_owned()))
    );
    assert_eq!(
        organisation.add_tag_rule(Criterion::Name(" ".to_owned()), &words(&["a"])),
        Err(OrganisationError::BadPattern)
    );
}

#[test]
fn only_a_file_holding_tag_rules_needs_the_new_version() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    let mut organisation = Organisation::default();
    let rule = organisation
        .add_tag_rule(Criterion::Group("front".to_owned()), &words(&["public"]))
        .unwrap();
    organisation.save(&file).unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with("version = 11\n")
    );
    assert_eq!(Organisation::load(&file).unwrap(), organisation);

    organisation.remove_tag_rules(&[rule]).unwrap();
    organisation.save(&file).unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with("version = 1\n")
    );
}
