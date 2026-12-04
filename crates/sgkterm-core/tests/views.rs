// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searching by criteria, saved views, and acting on several servers at once.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState, Scope, Zone},
    dialog::{Dialog, Role, Target},
    discovery::{Access, DiscoveredServer, Discovery, Gap, Part},
    i18n::Language,
    inventory::{
        Catalog, FolderId, Inventory, LoadError, NewServer, Organisation, OrganisationError, Query,
        ServerId,
    },
    ssh::{Defaults, Delegation, SshConfig},
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

/// Discovered servers given as `(short name, group)`.
fn discovery(servers: &[(&str, &str)]) -> Discovery {
    Discovery {
        servers: servers
            .iter()
            .map(|(name, group)| DiscoveredServer {
                name: format!("{name}.sgkterm.test"),
                keys: Vec::new(),
                groups: vec![(*group).to_owned()],
                access: Access::Verified,
            })
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
    }
}

struct World {
    inventory: Inventory,
    organisation: Organisation,
}

impl World {
    /// Two discovered servers, one unverified; folders `Prod/Web servers` and
    /// `Test`, holding a manual server each.
    fn new() -> Self {
        let mut inventory = Inventory::default();
        // Both found before the rules could be read, then one of them verified.
        let mut unread = discovery(&[("db1", "databases"), ("web1", "front")]);
        unread.rules_read = false;
        for server in &mut unread.servers {
            server.access = Access::Unverified;
        }
        inventory.apply("SGKTERM.TEST", &unread, now());
        let mut partial = discovery(&[("db1", "databases")]);
        partial.gaps = vec![Gap::Cut(Part::Hosts)];
        inventory.apply("SGKTERM.TEST", &partial, now());
        let mut organisation = Organisation::default();
        let prod = organisation.add_folder(FolderId::ROOT, "Prod").unwrap();
        let web = organisation.add_folder(prod, "Web servers").unwrap();
        let test = organisation.add_folder(FolderId::ROOT, "Test").unwrap();
        for (name, folder, tag) in [("shop", web, "Critical"), ("lab", test, "spare")] {
            organisation
                .add_server(NewServer {
                    name: name.to_owned(),
                    address: format!("{name}.example.test"),
                    folder,
                    tags: vec![tag.to_owned()],
                    ..NewServer::default()
                })
                .unwrap();
        }
        Self {
            inventory,
            organisation,
        }
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.inventory, &self.organisation)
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
        Browser::new(Language::English, &self.state(&defaults), now())
    }

    fn state<'a>(&'a self, defaults: &'a Defaults) -> BrowserState<'a> {
        BrowserState {
            inventory: &self.inventory,
            organisation: &self.organisation,
            defaults,
            running: false,
            error: None,
            ticket: true,
        }
    }

    fn refresh(&self, browser: &mut Browser) {
        let defaults = self.defaults();
        browser.show(Language::English, &self.state(&defaults), now());
    }

    fn form(&self, browser: &Browser, action: BrowserAction) -> Dialog {
        browser
            .form(action, Language::English, &self.defaults())
            .expect("a form")
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = self.catalog();
        form.apply(Language::English, &catalog, &mut self.organisation)
    }
}

fn names(browser: &Browser) -> Vec<String> {
    browser
        .listed()
        .iter()
        .map(|line| line.name.trim_end_matches(".sgkterm.test").to_owned())
        .collect()
}

fn marked(browser: &Browser) -> Vec<String> {
    browser
        .listed()
        .iter()
        .filter(|line| line.marked)
        .map(|line| line.name.trim_end_matches(".sgkterm.test").to_owned())
        .collect()
}

fn search(browser: &mut Browser, text: &str) {
    browser.focus(Zone::Search);
    let field = browser.search_mut().unwrap();
    field.select_all();
    field.backspace();
    field.insert(text);
    browser.searched();
}

fn row(browser: &Browser, label: &str) -> usize {
    browser
        .rows()
        .iter()
        .position(|row| row.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
}

fn actions(browser: &Browser) -> Vec<BrowserAction> {
    browser.buttons.iter().map(|button| button.action).collect()
}

fn fill(form: &mut Dialog, rank: usize, text: &str) {
    form.focus(Target::Field(rank));
    form.field_mut().unwrap().insert(text);
}

#[test]
fn words_look_everywhere_and_all_must_be_found() {
    let world = World::new();
    assert_eq!(world.found(""), ["db1", "lab", "shop", "web1"]);
    assert_eq!(world.found("EXAMPLE shop"), ["shop"]);
    assert_eq!(world.found("critical"), ["shop"]);
    assert_eq!(world.found("databases"), ["db1"]);
    assert_eq!(world.found("-example"), ["db1", "web1"]);
    assert_eq!(world.found("sgkterm -db"), ["web1"]);
}

#[test]
fn a_tag_is_one_of_the_user_or_a_group_of_the_directory() {
    let world = World::new();
    assert_eq!(world.found("tag:critical"), ["shop"]);
    assert_eq!(world.found("tag:Front"), ["web1"]);
    // The whole tag, not a part of it.
    assert!(world.found("tag:crit").is_empty());
    assert_eq!(world.found("-tag:critical -tag:front"), ["db1", "lab"]);
}

#[test]
fn a_folder_holds_its_folders() {
    let world = World::new();
    assert_eq!(world.found("folder:prod"), ["shop"]);
    assert_eq!(world.found("folder:\"Prod/Web servers\""), ["shop"]);
    assert_eq!(world.found("-folder:prod -folder:test"), ["db1", "web1"]);
    for unsorted in ["unsorted", "\"à classer\"", "\"por clasificar\""] {
        assert_eq!(world.found(&format!("folder:{unsorted}")), ["db1", "web1"]);
    }
    assert!(world.found("folder:nowhere").is_empty());
}

#[test]
fn the_origin_and_the_access_are_criteria() {
    let world = World::new();
    assert_eq!(world.found("source:manual"), ["lab", "shop"]);
    assert_eq!(world.found("source:discovered"), ["db1", "web1"]);
    assert_eq!(world.found("access:unverified"), ["web1"]);
    assert_eq!(world.found("-access:unverified source:discovered"), ["db1"]);
    assert!(world.found("source:elsewhere").is_empty());
}

#[test]
fn what_is_not_yet_typed_in_full_hides_nothing() {
    let world = World::new();
    for partial in ["tag:", "folder:", "-", "source:", "-tag:"] {
        assert_eq!(world.found(partial).len(), 4, "{partial}");
    }
    // Another word with a colon is looked for as it is.
    assert!(world.found("port:22").is_empty());
    // A quote left open groups what follows.
    assert_eq!(world.found("folder:\"prod/web servers"), ["shop"]);
}

#[test]
fn a_view_is_saved_replaced_and_removed() {
    let mut organisation = Organisation::default();
    let id = organisation.save_view(" Front ", " tag:front ").unwrap();
    let view = organisation.views().next().unwrap();
    assert_eq!(
        (view.name.as_str(), view.query.as_str()),
        ("Front", "tag:front")
    );
    // Saved under the same name, whatever its case, it is replaced.
    assert_eq!(organisation.save_view("FRONT", "tag:web"), Ok(id));
    assert_eq!(organisation.views().count(), 1);
    assert_eq!(
        organisation.save_view("", "tag:web"),
        Err(OrganisationError::BadName(String::new()))
    );
    assert_eq!(
        organisation.save_view("empty", "  "),
        Err(OrganisationError::BadQuery)
    );
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("organisation.toml");
    organisation.save(&file).unwrap();
    assert_eq!(Organisation::load(&file), Ok(organisation.clone()));
    organisation.remove_view(id).unwrap();
    assert_eq!(organisation.views().count(), 0);
    assert_eq!(
        organisation.remove_view(id),
        Err(OrganisationError::NoSuchView)
    );
    fs::write(
        &file,
        "version = 1\n[[view]]\nid = 2\nname = \"a\"\nquery = \"\"\n",
    )
    .unwrap();
    assert!(matches!(
        Organisation::load(&file),
        Err(LoadError::Damaged(_))
    ));
}

#[test]
fn a_view_follows_its_folder() {
    let mut world = World::new();
    let prod = world.organisation.find_folder("Prod").unwrap();
    let web = world.organisation.find_folder("Prod/Web servers").unwrap();
    let test = world.organisation.find_folder("Test").unwrap();
    world
        .organisation
        .save_view(
            "v",
            "tag:critical -folder:\"prod/web servers\" folder:Prod x",
        )
        .unwrap();
    let query = |organisation: &Organisation| organisation.views().next().unwrap().query.clone();
    world
        .organisation
        .rename_folder(prod, "Production")
        .unwrap();
    assert_eq!(
        query(&world.organisation),
        "tag:critical -folder:\"Production/Web servers\" folder:Production x"
    );
    world.organisation.move_folder(web, test).unwrap();
    assert_eq!(
        query(&world.organisation),
        "tag:critical -folder:\"Test/Web servers\" folder:Production x"
    );
    world
        .organisation
        .update_folder(web, FolderId::ROOT, "Web")
        .unwrap();
    assert_eq!(
        query(&world.organisation),
        "tag:critical -folder:Web folder:Production x"
    );
    // Removed, a folder leaves the view looking where its content went.
    world.organisation.move_folder(web, test).unwrap();
    world.organisation.remove_folder(web).unwrap();
    assert_eq!(
        query(&world.organisation),
        "tag:critical -folder:Test folder:Production x"
    );
    // At the top there is no folder to name: the criterion matches nothing.
    world.organisation.remove_folder(prod).unwrap();
    assert_eq!(
        query(&world.organisation),
        "tag:critical -folder:Test folder:Production x"
    );
}

#[test]
fn the_tree_shows_the_views_after_the_folders() {
    let mut world = World::new();
    world
        .organisation
        .save_view("Zed", "source:manual")
        .unwrap();
    world.organisation.save_view("front", "tag:front").unwrap();
    let mut browser = world.browser();
    let last: Vec<_> = browser.rows()[browser.rows().len() - 2..]
        .iter()
        .map(|row| (row.label.as_str(), row.count))
        .collect();
    assert_eq!(last, [("front", 1), ("Zed", 2)]);
    browser.select_row(row(&browser, "Zed"));
    assert!(matches!(browser.scope(), Scope::View(_)));
    assert_eq!(names(&browser), ["lab", "shop"]);
    search(&mut browser, "lab");
    assert_eq!(names(&browser), ["lab"]);
}

#[test]
fn a_view_follows_a_discovery() {
    let mut world = World::new();
    world.organisation.save_view("front", "tag:front").unwrap();
    let mut browser = world.browser();
    browser.select_row(row(&browser, "front"));
    assert_eq!(names(&browser), ["web1"]);
    let found = discovery(&[("db1", "databases"), ("web1", "front"), ("web2", "front")]);
    world.inventory.apply("SGKTERM.TEST", &found, now());
    world.refresh(&mut browser);
    assert_eq!(names(&browser), ["web1", "web2"]);
}

#[test]
fn what_is_listed_is_saved_as_a_view() {
    let mut world = World::new();
    let mut browser = world.browser();
    assert!(!actions(&browser).contains(&BrowserAction::SaveView));
    search(&mut browser, "tag:critical");
    assert!(actions(&browser).contains(&BrowserAction::SaveView));
    let mut form = world.form(&browser, BrowserAction::SaveView);
    assert!(form.body.join(" ").contains("tag:critical"));
    fill(&mut form, 0, "Critical");
    assert!(world.apply(&mut form), "{:?}", form.error);

    // From a folder, the view keeps it; from a view, what narrows it too.
    world.refresh(&mut browser);
    search(&mut browser, "");
    browser.select_row(row(&browser, "Web servers"));
    search(&mut browser, "shop");
    let mut form = world.form(&browser, BrowserAction::SaveView);
    fill(&mut form, 0, "In web");
    assert!(world.apply(&mut form), "{:?}", form.error);
    world.refresh(&mut browser);
    search(&mut browser, "");
    browser.select_row(row(&browser, "Critical"));
    search(&mut browser, "shop");
    let mut form = world.form(&browser, BrowserAction::SaveView);
    fill(&mut form, 0, "Both");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let saved: Vec<(&str, &str)> = world
        .organisation
        .views()
        .map(|view| (view.name.as_str(), view.query.as_str()))
        .collect();
    assert_eq!(
        saved,
        [
            ("Critical", "tag:critical"),
            ("In web", "folder:\"Prod/Web servers\" shop"),
            ("Both", "tag:critical shop"),
        ]
    );
}

#[test]
fn a_view_is_removed_once_confirmed() {
    let mut world = World::new();
    world.organisation.save_view("front", "tag:front").unwrap();
    let mut browser = world.browser();
    assert!(!actions(&browser).contains(&BrowserAction::DeleteView));
    browser.select_row(row(&browser, "front"));
    assert!(actions(&browser).contains(&BrowserAction::DeleteView));
    // A view is no folder.
    assert!(!actions(&browser).contains(&BrowserAction::EditFolder));
    let mut form = world.form(&browser, BrowserAction::DeleteView);
    assert_eq!(form.submit(), Some(Role::Cancel));
    assert!(form.body.join(" ").contains("front"));
    assert!(world.apply(&mut form));
    world.refresh(&mut browser);
    assert_eq!(browser.scope(), Scope::All);
}

#[test]
fn servers_are_marked_one_by_one_by_range_or_all_at_once() {
    let world = World::new();
    let mut browser = world.browser();
    assert_eq!(names(&browser), ["db1", "lab", "shop", "web1"]);
    assert!(marked(&browser).is_empty());
    browser.focus(Zone::List);
    browser.mark();
    browser.down();
    browser.down();
    browser.mark();
    assert_eq!(marked(&browser), ["db1", "shop"]);
    assert!(browser.status.join(" ").contains('2'));
    browser.mark();
    assert_eq!(marked(&browser), ["db1"]);
    // From the line chosen to the one clicked.
    browser.select_line(1);
    browser.mark_to(3);
    assert_eq!(marked(&browser), ["db1", "lab", "shop", "web1"]);
    assert!(browser.clear_marks());
    assert!(marked(&browser).is_empty());
    assert!(!browser.clear_marks());
    browser.click_line(2);
    browser.mark_line(2);
    assert_eq!(marked(&browser), ["shop"]);
    browser.mark_all();
    assert_eq!(marked(&browser).len(), 4);
}

#[test]
fn nothing_hidden_stays_marked() {
    let world = World::new();
    let mut browser = world.browser();
    browser.mark_all();
    search(&mut browser, "example");
    assert_eq!(marked(&browser), ["lab", "shop"]);
    search(&mut browser, "");
    assert_eq!(marked(&browser), ["lab", "shop"]);
}

#[test]
fn marked_servers_are_moved_tagged_and_removed_together() {
    let mut world = World::new();
    let mut browser = world.browser();
    browser.mark_line(0);
    browser.mark_line(1);
    browser.mark_line(2);
    let mut form = world.form(&browser, BrowserAction::Tags);
    form.focus(Target::Tags);
    form.field_mut().unwrap().insert("night,");
    form.edited();
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.found("tag:night"), ["db1", "lab", "shop"]);
    world.refresh(&mut browser);

    // Only the manual ones are removed.
    let mut form = world.form(&browser, BrowserAction::Delete);
    assert!(form.body.join(" ").contains('1'), "{:?}", form.body);
    let mut move_form = world.form(&browser, BrowserAction::Move);
    while move_form.choices[0].chosen_text() != "Test" {
        move_form.cycle_choice(0, true);
    }
    assert!(world.apply(&mut move_form), "{:?}", move_form.error);
    assert_eq!(world.found("folder:test"), ["db1", "lab", "shop"]);
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation.servers().count(), 0);
    assert!(
        world
            .organisation
            .note("db1.sgkterm.test")
            .is_some_and(|note| note.tags == ["night"])
    );
}

#[test]
fn the_buttons_follow_what_is_marked() {
    let world = World::new();
    let mut browser = world.browser();
    // A discovered server is chosen.
    assert!(actions(&browser).contains(&BrowserAction::Tags));
    assert!(actions(&browser).contains(&BrowserAction::SelectAll));
    assert!(!actions(&browser).contains(&BrowserAction::Delete));
    browser.mark_all();
    assert!(actions(&browser).contains(&BrowserAction::Delete));
    let ids: Vec<ServerId> = browser.acted_on();
    assert_eq!(ids.len(), 4);
    browser.clear_marks();
    assert_eq!(browser.acted_on().len(), 1);
}
