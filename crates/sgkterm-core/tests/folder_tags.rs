// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tags put on a folder: everything in it carries them, and they are taken off
//! there alone.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState},
    dialog::{Dialog, Target},
    discovery::{Access, DiscoveredServer, Discovery},
    i18n::Language,
    inventory::{
        Catalog, FolderId, Inventory, NewServer, Organisation, OrganisationError, Query, ServerId,
    },
    ssh::{Defaults, Delegation, SshConfig},
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

/// Folders `Prod/Web` and `Test`; manual servers `shop` in `Web` and `lab` in
/// `Test`; a discovered server `db1` of the group `databases`, in `Prod`.
struct World {
    inventory: Inventory,
    organisation: Organisation,
    prod: FolderId,
    web: FolderId,
    test: FolderId,
    shop: ServerId,
}

fn db() -> ServerId {
    ServerId::Discovered("db1.sgkterm.test".to_owned())
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

impl World {
    fn new() -> Self {
        let mut inventory = Inventory::default();
        let found = Discovery {
            servers: vec![DiscoveredServer {
                name: "db1.sgkterm.test".to_owned(),
                keys: Vec::new(),
                groups: vec!["databases".to_owned()],
                access: Access::Verified,
            }],
            rules_read: true,
            gaps: Vec::new(),
            kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
        };
        inventory.apply("SGKTERM.TEST", &found, now());
        let mut organisation = Organisation::default();
        let prod = organisation.add_folder(FolderId::ROOT, "Prod").unwrap();
        let web = organisation.add_folder(prod, "Web").unwrap();
        let test = organisation.add_folder(FolderId::ROOT, "Test").unwrap();
        let mut add = |name: &str, folder, tags: &[&str]| {
            let id = organisation
                .add_server(NewServer {
                    name: name.to_owned(),
                    address: format!("{name}.example.test"),
                    folder,
                    tags: words(tags),
                    ..NewServer::default()
                })
                .unwrap();
            ServerId::Manual(id)
        };
        let shop = add("shop", web, &["own"]);
        add("lab", test, &[]);
        organisation.place(&[db()], prod).unwrap();
        Self {
            inventory,
            organisation,
            prod,
            web,
            test,
            shop,
        }
    }

    /// With `critical` on `Prod` and `front` on `Web`.
    fn tagged() -> Self {
        let mut world = Self::new();
        let (prod, web) = (world.prod, world.web);
        world
            .organisation
            .set_folder_tags(prod, &words(&["critical"]))
            .unwrap();
        world
            .organisation
            .set_folder_tags(web, &words(&["front", "Critical"]))
            .unwrap();
        world
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.inventory, &self.organisation)
    }

    fn inherited(&self, server: &ServerId) -> Vec<String> {
        self.catalog().entry(server).unwrap().inherited.clone()
    }

    fn found(&self, query: &str) -> Vec<String> {
        let catalog = self.catalog();
        let query = Query::new(query, &catalog);
        let mut names: Vec<String> = catalog
            .entries()
            .iter()
            .filter(|entry| query.matches(entry))
            .map(|entry| entry.name.trim_end_matches(".sgkterm.test").to_owned())
            .collect();
        names.sort();
        names
    }

    fn defaults(&self) -> Defaults {
        Defaults {
            user: "local".to_owned(),
            home: "/home/test".into(),
            agent: None,
            config: SshConfig::default(),
            delegation: Delegation::Never,
            directory: self.inventory.keys(),
            directory_user: None,
            catalog: self.catalog(),
        }
    }

    fn browser(&self) -> Browser {
        let defaults = self.defaults();
        let state = BrowserState {
            inventory: &self.inventory,
            organisation: &self.organisation,
            defaults: &defaults,
            running: false,
            error: None,
            ticket: true,
        };
        Browser::new(Language::English, &state, now())
    }

    /// The form of a button, with the named server or folder chosen.
    fn form(&self, chosen: &str, action: BrowserAction) -> Dialog {
        let mut browser = self.browser();
        if let Some(row) = browser.rows().iter().position(|row| row.label == chosen) {
            browser.select_row(row);
        } else if let Some(line) = browser.listed().iter().position(|line| line.name == chosen) {
            browser.click_line(line);
        }
        browser
            .form(action, Language::English, &self.defaults())
            .expect("a form")
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = self.catalog();
        form.apply(Language::English, &catalog, &mut self.organisation)
    }
}

fn chips(form: &Dialog) -> Vec<&str> {
    let tags = form.tags.as_ref().unwrap();
    tags.chips.iter().map(|chip| chip.name.as_str()).collect()
}

/// The tags shown that cannot be taken off, by what they are said to be.
fn kept(form: &Dialog) -> Vec<(String, Vec<String>)> {
    let tags = form.tags.as_ref().unwrap();
    tags.kept
        .iter()
        .map(|kept| (kept.label.clone(), kept.tags.clone()))
        .collect()
}

fn given(form: &Dialog) -> Vec<String> {
    kept(form)
        .into_iter()
        .filter(|(label, _)| label.contains("folder"))
        .flat_map(|(_, tags)| tags)
        .collect()
}

fn typed(form: &mut Dialog, text: &str) {
    form.focus(Target::Tags);
    form.field_mut().unwrap().insert(text);
    form.edited();
}

fn choose(form: &mut Dialog, label: &str, option: &str) {
    let rank = form
        .choices
        .iter()
        .position(|choice| choice.label == label)
        .unwrap();
    for _ in 0..form.choices[rank].options.len() {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!("no option {option}");
}

#[test]
fn everything_in_a_folder_carries_its_tags() {
    let world = World::tagged();
    // From every folder above, each once.
    assert_eq!(world.inherited(&world.shop), ["critical", "front"]);
    assert_eq!(world.inherited(&db()), ["critical"]);
    // What is the server's own stays apart.
    let catalog = world.catalog();
    assert_eq!(catalog.entry(&world.shop).unwrap().tags, ["own"]);
    assert_eq!(world.found("tag:critical"), ["db1", "shop"]);
    assert_eq!(world.found("tag:FRONT"), ["shop"]);
    assert_eq!(world.found("-tag:critical"), ["lab"]);
    assert_eq!(world.found("front"), ["shop"]);
}

#[test]
fn the_tags_of_a_folder_go_with_what_moves_in_and_out() {
    let mut world = World::tagged();
    world
        .organisation
        .place(&[world.shop.clone()], world.test)
        .unwrap();
    assert!(world.inherited(&world.shop).is_empty());
    world.organisation.place(&[db()], world.web).unwrap();
    assert_eq!(world.inherited(&db()), ["critical", "front"]);
    // A folder removed takes its own tags with it.
    world.organisation.remove_folder(world.web).unwrap();
    assert_eq!(world.inherited(&db()), ["critical"]);
}

#[test]
fn the_folder_discovered_servers_arrive_in_has_tags_too() {
    let mut world = World::new();
    world
        .organisation
        .place(&[db()], FolderId::UNSORTED)
        .unwrap();
    world
        .organisation
        .set_folder_tags(FolderId::UNSORTED, &words(&["new"]))
        .unwrap();
    assert_eq!(world.inherited(&db()), ["new"]);
    assert_eq!(
        world.organisation.folder_tags(FolderId::UNSORTED),
        Some(&words(&["new"])[..])
    );
}

#[test]
fn the_tags_of_folders_are_kept_and_checked() {
    let mut world = World::tagged();
    let web = world.web;
    assert_eq!(
        world.organisation.set_folder_tags(web, &words(&["a|b"])),
        Err(OrganisationError::BadTag("a|b".to_owned()))
    );
    for fixed in [FolderId::ROOT, FolderId(99)] {
        assert!(world.organisation.set_folder_tags(fixed, &[]).is_err());
    }
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    world.organisation.save(&file).unwrap();
    assert_eq!(Organisation::load(&file), Ok(world.organisation.clone()));
    // A file written before folders had tags reads as it is.
    fs::write(
        &file,
        "version = 1\n[[folder]]\nid = 2\nname = \"a\"\nparent = 0\n",
    )
    .unwrap();
    let older = Organisation::load(&file).unwrap();
    assert_eq!(older.folder_tags(FolderId(2)), Some(&[][..]));
}

#[test]
fn the_form_of_a_folder_takes_its_tags_and_shows_those_it_receives() {
    let mut world = World::tagged();
    let mut form = world.form("Web", BrowserAction::EditFolder);
    assert_eq!(chips(&form), ["Critical", "front"]);
    assert_eq!(given(&form), ["critical"]);
    // Under another folder, it receives other tags.
    choose(&mut form, "Parent folder", "Test");
    assert!(given(&form).is_empty());
    choose(&mut form, "Parent folder", "Prod");
    form.remove_chip(1);
    form.remove_chip(0);
    typed(&mut form, "back,");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.inherited(&world.shop), ["critical", "back"]);
    let before = world.organisation.clone();
    let mut form = world.form("Web", BrowserAction::EditFolder);
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation, before);

    let mut form = world.form("Prod", BrowserAction::NewFolder);
    assert_eq!(given(&form), ["critical"]);
    form.focus(Target::Field(0));
    form.field_mut().unwrap().insert("Db");
    typed(&mut form, "storage,");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let made = world.organisation.find_folder("Prod/Db").unwrap();
    assert_eq!(
        world.organisation.folder_tags(made),
        Some(&words(&["storage"])[..])
    );
}

#[test]
fn a_server_cannot_take_off_what_its_folders_give() {
    for action in [BrowserAction::Tags, BrowserAction::EditServer] {
        let mut world = World::tagged();
        let mut form = world.form("shop", action);
        assert_eq!(chips(&form), ["own"], "{action:?}");
        assert_eq!(given(&form), ["critical", "front"]);
        // Already carried through a folder, it is not given twice.
        typed(&mut form, "FRONT");
        // Nor is it proposed.
        assert!(form.tag_suggestions().is_empty());
        assert_eq!(form.submit(), None);
        assert_eq!(chips(&form), ["own"]);
        assert!(form.error.as_deref().unwrap().contains("FRONT"));
        form.dismiss_typing();
        form.remove_chip(0);
        assert!(world.apply(&mut form), "{:?}", form.error);
        assert_eq!(world.inherited(&world.shop), ["critical", "front"]);
    }
    // A discovered server shows its groups apart from the tags of its folders.
    let world = World::tagged();
    let form = world.form("db1.sgkterm.test", BrowserAction::Tags);
    let kept = kept(&form);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(kept[0].1, ["databases"]);
    assert_eq!(kept[1].1, ["critical"]);
}

#[test]
fn a_tag_only_some_of_the_selection_receives_can_be_given_to_all() {
    let mut world = World::tagged();
    let mut browser = world.browser();
    browser.mark_all();
    let mut form = browser
        .form(BrowserAction::Tags, Language::English, &world.defaults())
        .unwrap();
    typed(&mut form, "critical,");
    assert_eq!(chips(&form), ["own", "critical"]);
    assert!(form.error.is_none(), "{:?}", form.error);
    assert!(world.apply(&mut form));
    assert_eq!(world.found("tag:critical"), ["db1", "lab", "shop"]);
}

#[test]
fn a_new_server_shows_what_the_chosen_folder_will_give_it() {
    let world = World::tagged();
    let mut form = world.form("Test", BrowserAction::NewServer);
    assert!(given(&form).is_empty());
    choose(&mut form, "Folder", "Prod/Web");
    assert_eq!(given(&form), ["critical", "front"]);
    choose(&mut form, "Folder", "Prod");
    assert_eq!(given(&form), ["critical"]);
}

#[test]
fn the_tags_of_folders_are_listed_and_proposed() {
    let world = World::tagged();
    let browser = world.browser();
    let line = browser
        .listed()
        .into_iter()
        .find(|line| line.name == "shop")
        .unwrap();
    for tag in ["own", "critical", "front"] {
        assert!(line.detail.contains(tag), "{tag} not in {}", line.detail);
    }
    assert_eq!(line.detail.to_lowercase().matches("critical").count(), 1);
    let mut form = world.form("lab", BrowserAction::Tags);
    form.focus(Target::Tags);
    assert_eq!(form.tag_suggestions(), ["critical", "front", "own"]);
    for language in Language::ALL {
        let mut browser = world.browser();
        browser.click_line(0);
        let form = browser
            .form(BrowserAction::Tags, language, &world.defaults())
            .unwrap();
        assert_eq!(form.tags.unwrap().kept.len(), 2);
    }
}
