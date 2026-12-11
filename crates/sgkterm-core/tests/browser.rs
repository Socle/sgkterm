// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The screen of the inventory: its folders, its list, its keyboard, and the
//! forms that change it.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    arrangement::Shape,
    browser::{Browser, BrowserAction, BrowserState, Fold, Scope, TileKind, Zone},
    dialog::{Dialog, Role, Target},
    discovery::{Access, DiscoveredServer, Discovery, Gap},
    i18n::{Language, Text},
    inventory::Criterion,
    inventory::{
        AlertColour, AlertLabel, Catalog, FolderId, Group, Inventory, Jump, MethodGroup, NewServer,
        Organisation, ServerId, ServerSettings,
    },
    origin::Origin,
    recent::Destination,
    settings::TicketDelegation,
    ssh::{Defaults, Delegation, SshConfig},
    workspaces::Workspaces,
};

const REALM: &str = "SGKTERM.TEST";
const HOUR: Duration = Duration::from_secs(3600);

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

fn discovery(names: &[&str], access: Access) -> Discovery {
    Discovery {
        servers: names
            .iter()
            .map(|name| DiscoveredServer {
                name: format!("{name}.sgkterm.test"),
                keys: Vec::new(),
                groups: vec!["web".to_owned()],
                access,
            })
            .collect(),
        rules_read: access == Access::Verified,
        gaps: match access {
            Access::Verified => Vec::new(),
            Access::Unverified => vec![Gap::NoRules],
        },
        kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
    }
}

/// Everything the screen is drawn from.
struct World {
    home: tempfile::TempDir,
    inventory: Inventory,
    organisation: Organisation,
    running: bool,
    ticket: bool,
    error: Option<String>,
}

impl World {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        Self {
            home,
            inventory: Inventory::default(),
            organisation: Organisation::default(),
            running: false,
            ticket: true,
            error: None,
        }
    }

    fn discovered(names: &[&str]) -> Self {
        let mut world = Self::new();
        world.discover(names);
        world
    }

    fn discover(&mut self, names: &[&str]) {
        let discovery = discovery(names, Access::Verified);
        self.inventory.apply(REALM, &discovery, now());
    }

    fn folder(&mut self, parent: FolderId, name: &str) -> FolderId {
        self.organisation.add_folder(parent, name).unwrap()
    }

    fn server(&mut self, name: &str, folder: FolderId) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                ..NewServer::default()
            })
            .unwrap();
        ServerId::Manual(id)
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.inventory, &self.organisation)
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
            directory: self.inventory.keys(),
            directory_user: Some("realmuser".to_owned()),
            catalog: self.catalog(),
        }
    }

    fn state<'a>(&'a self, defaults: &'a Defaults) -> BrowserState<'a> {
        BrowserState {
            inventory: &self.inventory,
            organisation: &self.organisation,
            defaults,
            running: self.running,
            error: self.error.clone(),
            ticket: self.ticket,
        }
    }

    fn browser_in(&self, language: Language) -> Browser {
        let defaults = self.defaults();
        Browser::new(language, &self.state(&defaults), now())
    }

    fn browser(&self) -> Browser {
        self.browser_in(Language::English)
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

    /// Applies a form, as its main button does.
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

fn search(browser: &mut Browser, text: &str) {
    browser.focus(Zone::Search);
    let field = browser.search_mut().unwrap();
    field.select_all();
    field.insert(text);
    browser.searched();
}

fn actions(browser: &Browser) -> Vec<BrowserAction> {
    browser.buttons.iter().map(|button| button.action).collect()
}

/// Writes a field of a form, found by its label.
fn fill(form: &mut Dialog, label: &str, text: &str) {
    let rank = form
        .fields
        .iter()
        .position(|field| field.label == label)
        .unwrap_or_else(|| panic!("no field {label}"));
    form.focus(Target::Field(rank));
    let field = form.field_mut().unwrap();
    field.select_all();
    field.backspace();
    field.insert(text);
}

fn value<'a>(form: &'a Dialog, label: &str) -> &'a str {
    form.fields
        .iter()
        .find(|field| field.label == label)
        .map(|field| field.input.text())
        .unwrap_or_else(|| panic!("no field {label}"))
}

fn hint<'a>(form: &'a Dialog, label: &str) -> &'a str {
    form.fields
        .iter()
        .find(|field| field.label == label)
        .and_then(|field| field.hint.as_deref())
        .unwrap_or_else(|| panic!("no hint for {label}"))
}

fn choice_hint<'a>(form: &'a Dialog, label: &str) -> &'a str {
    form.choices
        .iter()
        .find(|choice| choice.label == label)
        .and_then(|choice| choice.hint.as_deref())
        .unwrap_or_else(|| panic!("no hint for {label}"))
}

/// Chooses the option of a choice, both found by their text.
fn choose(form: &mut Dialog, label: &str, option: &str) {
    let rank = form
        .choices
        .iter()
        .position(|choice| choice.label == label)
        .unwrap_or_else(|| panic!("no choice {label}"));
    let count = form.choices[rank].options.len();
    for _ in 0..count {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!(
        "no option {option} of {label}: {:?}",
        form.choices[rank].options
    );
}

fn chosen<'a>(form: &'a Dialog, label: &str) -> &'a str {
    form.choices
        .iter()
        .find(|choice| choice.label == label)
        .map(|choice| choice.chosen_text())
        .unwrap_or_else(|| panic!("no choice {label}"))
}

#[test]
fn the_tree_shows_every_folder_in_order_with_its_count() {
    let mut world = World::discovered(&["a", "b"]);
    let zoo = world.folder(FolderId::ROOT, "zoo");
    let apps = world.folder(FolderId::ROOT, "Apps");
    let web = world.folder(apps, "web");
    world.server("one", web);
    world.server("two", apps);
    world.server("three", FolderId::ROOT);
    let browser = world.browser();
    let rows: Vec<_> = browser
        .rows()
        .iter()
        .map(|row| (row.label.as_str(), row.depth, row.count))
        .collect();
    assert_eq!(
        rows,
        [
            ("All servers", 0, 5),
            ("Unsorted", 0, 2),
            ("Apps", 0, 2),
            ("web", 1, 1),
            ("zoo", 0, 0),
        ]
    );
    assert_eq!(browser.rows()[4].scope, Scope::Folder(zoo));
    assert_eq!(browser.scope(), Scope::All);
}

#[test]
fn a_folder_lists_what_it_holds_at_any_depth() {
    let mut world = World::discovered(&["db"]);
    let apps = world.folder(FolderId::ROOT, "apps");
    let web = world.folder(apps, "web");
    world.server("deep", web);
    world.server("near", apps);
    world.server("top", FolderId::ROOT);
    let mut browser = world.browser();
    assert_eq!(names(&browser), ["db", "deep", "near", "top"]);
    browser.select_row(2);
    assert_eq!(names(&browser), ["deep", "near"]);
    browser.select_row(1);
    assert_eq!(names(&browser), ["db"]);
}

#[test]
fn the_search_looks_into_names_addresses_groups_and_tags() {
    let mut world = World::discovered(&["db1", "web1"]);
    let tagged = world.server("front", FolderId::ROOT);
    world.organisation.add_tag(&[tagged], "Critical").unwrap();
    let mut browser = world.browser();
    search(&mut browser, "CRITICAL");
    assert_eq!(names(&browser), ["front"]);
    search(&mut browser, "front.example");
    assert_eq!(names(&browser), ["front"]);
    // Every word must be found, in the name or elsewhere.
    search(&mut browser, "web db");
    assert_eq!(names(&browser), ["db1"]);
    search(&mut browser, "nothing");
    assert!(names(&browser).is_empty() && browser.chosen().is_none());
    assert_eq!(browser.submit(), None);
}

#[test]
fn the_keyboard_walks_the_list_and_opens_the_chosen_server() {
    let world = World::discovered(&["a", "b", "c"]);
    let mut browser = world.browser();
    assert_eq!(browser.zone(), Zone::Search);
    assert_eq!(browser.cursor(), Some(0));
    browser.up();
    assert_eq!(browser.cursor(), Some(2));
    browser.down();
    browser.down();
    assert_eq!(
        browser.chosen_destination().as_deref(),
        Some("b.sgkterm.test")
    );
    assert_eq!(browser.submit(), Some(BrowserAction::Connect));
    // A click on a line chooses it.
    browser.select_line(2);
    assert_eq!(browser.zone(), Zone::List);
    assert_eq!(
        browser.chosen_destination().as_deref(),
        Some("c.sgkterm.test")
    );
    // What is typed in the search starts the list again.
    search(&mut browser, "b");
    assert_eq!(browser.cursor(), Some(0));
}

#[test]
fn tab_goes_through_the_page_then_its_folders() {
    use BrowserAction as Action;
    let mut world = World::discovered(&["a"]);
    world.folder(FolderId::ROOT, "f");
    let mut browser = world.browser();
    let rank = |browser: &Browser, action| {
        let found = actions(browser).iter().position(|&a| a == action);
        Zone::Button(found.expect("the button"))
    };
    // The search, the buttons beside it, the cards, the servers, then what
    // acts on them.
    for zone in [
        Zone::Button(0),
        Zone::Button(1),
        Zone::Button(2),
        Zone::Tiles,
        Zone::List,
        rank(&browser, Action::Connect),
    ] {
        browser.next();
        assert_eq!(browser.zone(), zone);
    }
    assert!(browser.search_mut().is_none());
    assert_eq!(browser.submit(), Some(Action::Connect));
    while browser.zone() != rank(&browser, Action::SelectAll) {
        browser.next();
    }
    // The folders on the side, with what manages them, come last.
    browser.next();
    assert_eq!(browser.zone(), Zone::Tree);
    browser.next();
    assert_eq!(browser.zone(), rank(&browser, Action::NewFolder));
    browser.previous();
    browser.down();
    assert_eq!(browser.scope(), Scope::Folder(FolderId::UNSORTED));
    // Return on a folder goes to its servers.
    assert_eq!(browser.submit(), None);
    assert_eq!(browser.zone(), Zone::List);
    browser.focus(Zone::Search);
    browser.previous();
    assert_eq!(browser.zone(), Zone::Button(browser.buttons.len() - 1));
    browser.next();
    assert_eq!(browser.zone(), Zone::Search);
}

#[test]
fn the_buttons_are_those_that_can_act() {
    use BrowserAction as Action;
    let mut world = World::discovered(&["a"]);
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("manual", folder);
    let mut browser = world.browser();
    // Everything, with the discovered server chosen.
    assert_eq!(
        actions(&browser),
        [
            Action::LocalTerminal,
            Action::QuickConnect,
            Action::NewServer,
            Action::Connect,
            Action::Beside,
            Action::Diagnose,
            Action::OpenAs,
            Action::EditServer,
            Action::CopyServer,
            Action::Move,
            Action::Tags,
            Action::SelectAll,
            Action::NewFolder,
            Action::Rules,
            Action::TagRules,
            Action::Identities,
            Action::Import,
            Action::Refresh,
            Action::Directory
        ]
    );
    browser.select_row(2);
    assert_eq!(
        actions(&browser),
        [
            Action::LocalTerminal,
            Action::QuickConnect,
            Action::NewServer,
            Action::Connect,
            Action::Beside,
            Action::Diagnose,
            Action::OpenAs,
            Action::EditServer,
            Action::CopyServer,
            Action::Move,
            Action::Tags,
            Action::Delete,
            Action::SelectAll,
            Action::NewFolder,
            Action::EditFolder,
            Action::DeleteFolder,
            Action::Rules,
            Action::TagRules,
            Action::Identities,
            Action::Import,
            Action::Refresh,
            Action::Directory
        ]
    );
    browser.select_row(1);
    assert!(actions(&browser).contains(&Action::EditFolder));
    assert!(!actions(&browser).contains(&Action::DeleteFolder));
    search(&mut browser, "nothing");
    assert!(!actions(&browser).contains(&Action::Connect));
    assert!(!actions(&browser).contains(&Action::Beside));
    assert!(!actions(&browser).contains(&Action::EditServer));
}

#[test]
fn the_servers_marked_open_together_or_else_the_chosen_one() {
    let mut world = World::discovered(&["a", "b", "c"]);
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("a.sgkterm.test", folder);
    let mut browser = world.browser();
    assert_eq!(browser.destinations(), ["f/a.sgkterm.test"]);
    browser.select_line(2);
    assert_eq!(browser.destinations(), ["b.sgkterm.test"]);
    // Marked servers, in the order listed, each as it is designated.
    browser.click_line(0);
    browser.mark_line(1);
    assert_eq!(
        browser.destinations(),
        ["f/a.sgkterm.test", "a.sgkterm.test"]
    );
    search(&mut browser, "nothing");
    assert!(browser.destinations().is_empty());
}

#[test]
fn a_change_keeps_the_folder_and_the_server_chosen() {
    let mut world = World::discovered(&["b", "c"]);
    let folder = world.folder(FolderId::ROOT, "f");
    let kept = world.server("kept", folder);
    world.server("last", folder);
    let mut browser = world.browser();
    browser.select_row(2);
    browser.select_line(0);
    world.folder(FolderId::ROOT, "a");
    world.server("first", folder);
    world.refresh(&mut browser);
    assert_eq!(browser.scope(), Scope::Folder(folder));
    assert_eq!(browser.chosen(), Some(&kept));
    // A folder gone gives back every server.
    world.organisation.remove_folder(folder).unwrap();
    world.refresh(&mut browser);
    assert_eq!(browser.scope(), Scope::All);
    assert_eq!(browser.chosen(), Some(&kept));
}

#[test]
fn a_long_list_shows_its_first_servers_and_says_how_many_remain() {
    let names: Vec<String> = (0..450).map(|number| format!("s{number:03}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let world = World::discovered(&names);
    let mut browser = world.browser();
    assert_eq!(browser.listed().len(), 200);
    assert!(browser.more(Language::English).unwrap().contains("250"));
    browser.up();
    assert_eq!(browser.cursor(), Some(199));
    search(&mut browser, "s4");
    assert_eq!(browser.listed().len(), 50);
    assert_eq!(browser.more(Language::English), None);
}

#[test]
fn the_screen_says_where_the_list_comes_from_and_what_waits() {
    let ten = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
    let mut world = World::discovered(&ten);
    for language in Language::ALL {
        let defaults = world.defaults();
        let browser = Browser::new(language, &world.state(&defaults), now() + 3 * HOUR);
        let status = browser.status.join(" ");
        assert!(
            status.contains("10") && status.contains(REALM) && status.contains("3 h"),
            "{status}"
        );
        assert!(!actions(&browser).contains(&BrowserAction::Remove));
    }
    world.discover(&ten[4..]);
    let browser = world.browser();
    assert!(browser.status.join(" ").contains("d.sgkterm.test"));
    let actions = actions(&browser);
    assert!(actions.contains(&BrowserAction::Remove) && actions.contains(&BrowserAction::Keep));
}

#[test]
fn a_domain_is_said_to_publish_no_rules_rather_than_to_hide_them() {
    let mut world = World::new();
    let found = Discovery {
        gaps: Vec::new(),
        kind: sgkterm_core::discovery::DirectoryKind::ActiveDirectory,
        ..discovery(&["a"], Access::Unverified)
    };
    world.inventory.apply(REALM, &found, now());
    let said = world.browser_in(Language::English).status.join(" ");
    assert!(said.contains("publishes no access rules"), "{said}");
    assert!(!said.contains("could not be read"), "{said}");
}

#[test]
fn the_screen_says_what_prevents_reading_and_what_is_not_verified() {
    let mut unverified = World::new();
    unverified
        .inventory
        .apply(REALM, &discovery(&["a"], Access::Unverified), now());
    let verified = World::discovered(&["a"]);
    for language in Language::ALL {
        let browser = unverified.browser_in(language);
        assert_ne!(
            browser.listed()[0].detail,
            verified.browser_in(language).listed()[0].detail
        );
        assert!(browser.status.len() > 1, "{:?}", browser.status);

        let mut world = World::new();
        let ready = world.browser_in(language).status;
        world.ticket = false;
        let without = world.browser_in(language).status;
        world.running = true;
        let reading = world.browser_in(language).status;
        assert!(ready != without && without != reading && ready != reading);
        world.error = Some("no answer\u{1b}".to_owned());
        assert_eq!(
            world.browser_in(language).error.as_deref(),
            Some("no answer")
        );
    }
}

#[test]
fn what_comes_from_outside_is_cleaned_before_it_is_shown() {
    let mut world = World::new();
    let mut found = discovery(&["a"], Access::Verified);
    found.servers[0].groups = vec!["we\u{202e}b".to_owned()];
    world.inventory.apply(REALM, &found, now());
    assert!(!world.browser().listed()[0].detail.contains('\u{202e}'));
}

#[test]
fn the_chosen_server_says_what_applies_and_from_where() {
    let mut world = World::new();
    fs::write(
        world.home.path().join(".ssh/config"),
        "Host web.example.test\n  Port 2222\n",
    )
    .unwrap();
    let folder = world.folder(FolderId::ROOT, "Prod");
    let gate = world.server("gate", FolderId::ROOT);
    world.server("web", folder);
    world
        .organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                user: Some("admin".to_owned()),
                jumps: Some(vec![Jump::Server {
                    server: gate,
                    user: None,
                    port: None,
                }]),
                colour: Some(AlertColour::Red),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    for language in Language::ALL {
        let mut browser = world.browser_in(language);
        search(&mut browser, "web.example");
        let details = browser.details().join("\n");
        for expected in [
            "web.example.test",
            "admin",
            "Prod",
            "2222",
            "gate",
            "ssh_config",
        ] {
            assert!(details.contains(expected), "{expected} not in {details}");
        }
    }
}

#[test]
fn a_new_server_goes_into_the_folder_shown() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "Prod");
    let mut browser = world.browser();
    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::NewServer);
    assert_eq!(chosen(&form, "Folder"), "Prod");
    fill(&mut form, "Name", " web ");
    fill(&mut form, "Address", "192.0.2.10");
    fill(&mut form, "Port", "2222");
    form.focus(Target::Tags);
    form.field_mut().unwrap().insert("web, front,");
    form.edited();
    choose(&mut form, "Colour", "Orange");
    choose(&mut form, "Ticket delegation", "Never");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let server = world.organisation.servers().next().unwrap();
    assert_eq!(server.name, "web");
    assert_eq!(server.folder, folder);
    assert_eq!(server.tags, ["front", "web"]);
    assert_eq!(
        server.settings,
        ServerSettings {
            port: Some(2222),
            jumps: None,
            key_file: None,
            methods: None,
            delegation: Some(TicketDelegation::Never),
            colour: Some(AlertColour::Orange),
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
        }
    );
}

#[test]
fn a_form_left_as_it_is_changes_nothing() {
    let mut world = World::discovered(&["web"]);
    let folder = world.folder(FolderId::ROOT, "f");
    let gate = world.server("gate", folder);
    let server = world.server("db", folder);
    let settings = ServerSettings {
        user: Some("u".to_owned()),
        port: Some(1),
        jumps: Some(vec![
            Jump::Server {
                server: gate,
                user: Some("root".to_owned()),
                port: Some(22),
            },
            Jump::Written("other@host.test:2".to_owned()),
        ]),
        key_file: Some(String::new()),
        methods: Some(vec![MethodGroup::Password]),
        delegation: Some(TicketDelegation::TrustedServers),
        colour: Some(AlertColour::Off),
        sensitive: Some(false),
        forward_agent: Some(true),
        summary: Some(true),
        script: Some("cd /srv".to_owned()),
        env: None,
        fill_passwords: Some(true),
        resume: None,
        record: None,
        proxy: None,
        ..ServerSettings::default()
    };
    world
        .organisation
        .set_settings(&server, settings.clone())
        .unwrap();
    world
        .organisation
        .set_folder_settings(folder, settings)
        .unwrap();
    world.organisation.add_tag(&[server], "kept").unwrap();
    let before = world.organisation.clone();
    let mut browser = world.browser();
    search(&mut browser, "db");
    let mut form = world.form(&browser, BrowserAction::EditServer);
    assert_eq!(
        value(&form, "Go through (jump hosts)"),
        "root@gate:22, other@host.test:2"
    );
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation, before);
    search(&mut browser, "");
    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation, before);
}

#[test]
fn jump_hosts_are_typed_by_name_and_follow_their_server() {
    let mut world = World::discovered(&["bastion"]);
    let a = world.folder(FolderId::ROOT, "a");
    let gate = world.server("gate", a);
    world.server("gate", FolderId::ROOT);
    let server = world.server("db", FolderId::ROOT);
    let mut browser = world.browser();
    search(&mut browser, "db");
    let mut form = world.form(&browser, BrowserAction::EditServer);
    fill(
        &mut form,
        "Go through (jump hosts)",
        "a/gate, ops@bastion.sgkterm.test, far.test:2200",
    );
    assert!(world.apply(&mut form), "{:?}", form.error);
    let ServerId::Manual(id) = server else {
        unreachable!()
    };
    assert_eq!(
        world.organisation.server(id).unwrap().settings.jumps,
        Some(vec![
            Jump::Server {
                server: gate,
                user: None,
                port: None
            },
            Jump::Server {
                server: ServerId::Discovered("bastion.sgkterm.test".to_owned()),
                user: Some("ops".to_owned()),
                port: None
            },
            Jump::Written("far.test:2200".to_owned()),
        ])
    );
    // A name several servers bear is refused, and "none" goes directly.
    fill(&mut form, "Go through (jump hosts)", "gate");
    assert!(!world.apply(&mut form));
    assert!(form.error.as_deref().unwrap().contains("a/gate"));
    fill(&mut form, "Go through (jump hosts)", "None");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(
        world.organisation.server(id).unwrap().settings.jumps,
        Some(Vec::new())
    );
}

#[test]
fn a_form_says_what_is_wrong_and_keeps_what_was_typed() {
    let mut world = World::new();
    world.server("web", FolderId::ROOT);
    let browser = world.browser();
    for (label, text) in [
        ("Name", "web"),
        ("Name", "a/b"),
        ("Address", "a b"),
        ("Port", "70000"),
        ("Port", "x"),
        ("Go through (jump hosts)", "a b"),
    ] {
        for language in Language::ALL {
            let mut form = browser
                .form(BrowserAction::NewServer, language, &world.defaults())
                .unwrap();
            let mut english = world.form(&browser, BrowserAction::NewServer);
            fill(&mut english, "Name", "other");
            fill(&mut english, "Address", "other.test");
            fill(&mut english, label, text);
            for (field, typed) in form.fields.iter_mut().zip(&english.fields) {
                field.input = typed.input.clone();
            }
            let catalog = world.catalog();
            let before = world.organisation.clone();
            assert!(
                !form.apply(language, &catalog, &mut world.organisation),
                "{label} {text}"
            );
            assert!(form.error.is_some());
            assert_eq!(world.organisation, before);
        }
    }
}

#[test]
fn the_name_and_address_of_a_discovered_server_are_not_asked() {
    let mut world = World::discovered(&["web"]);
    let browser = world.browser();
    let mut form = world.form(&browser, BrowserAction::EditServer);
    assert!(form.fields.iter().all(|field| field.label != "Name"));
    assert!(form.fields.iter().all(|field| field.label != "Address"));
    assert!(form.body.join(" ").contains("web.sgkterm.test"));
    fill(&mut form, "Port", "2200");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let note = world.organisation.note("web.sgkterm.test").unwrap();
    assert_eq!(note.settings.port, Some(2200));
}

#[test]
fn the_hints_say_what_applies_to_an_empty_field() {
    let mut world = World::new();
    fs::write(
        world.home.path().join(".ssh/config"),
        "Host web.example.test\n  User configured\n",
    )
    .unwrap();
    let folder = world.folder(FolderId::ROOT, "Prod");
    world
        .organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                port: Some(2200),
                colour: Some(AlertColour::Red),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    let server = world.server("web", folder);
    world
        .organisation
        .set_settings(
            &server,
            ServerSettings {
                port: Some(1),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    let browser = world.browser();
    let form = world.form(&browser, BrowserAction::EditServer);
    assert_eq!(value(&form, "Port"), "1");
    // What would apply without the value of the server.
    assert!(hint(&form, "Port").contains("2200") && hint(&form, "Port").contains("Prod"));
    let colour = form.choices.iter().find(|c| c.label == "Colour").unwrap();
    let inherited = colour.hint.as_deref().unwrap();
    assert!(inherited.contains("Red") && inherited.contains("Prod"));
}

#[test]
fn the_summary_setting_says_that_the_server_may_log_it() {
    let mut world = World::new();
    world.server("web", FolderId::ROOT);
    let browser = world.browser();
    let form = world.form(&browser, BrowserAction::EditServer);
    let said = choice_hint(&form, "Summary on connecting");
    // What it inherits, then what asking for it leaves behind.
    assert!(said.contains("no"), "{said}");
    assert!(
        said.contains(Language::English.text(Text::SummaryLogged)),
        "{said}"
    );
    // The description of the server names it as shortly.
    let sheet = browser.sheet().expect("a server is chosen");
    let named = |line: &sgkterm_core::browser::SheetLine| line.label == "Summary on connecting";
    assert!(sheet.settings.iter().any(named));
}

#[test]
fn a_folder_is_made_renamed_moved_and_set() {
    let mut world = World::new();
    let prod = world.folder(FolderId::ROOT, "Prod");
    let mut browser = world.browser();
    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::NewFolder);
    assert_eq!(chosen(&form, "Parent folder"), "Prod");
    fill(&mut form, "Name", "web");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let web = world.organisation.find_folder("Prod/web").unwrap();
    world.refresh(&mut browser);
    browser.select_row(3);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    fill(&mut form, "Name", "front");
    fill(&mut form, "Port", "2201");
    choose(&mut form, "Parent folder", "(top)");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation.path(web), "front");
    assert_eq!(
        world.organisation.folder_settings(web).unwrap().port,
        Some(2201)
    );
    // A folder cannot go under itself: nothing changes.
    world.refresh(&mut browser);
    let before = world.organisation.clone();
    browser.select_row(3);
    assert_eq!(browser.scope(), Scope::Folder(prod));
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    fill(&mut form, "Name", "renamed");
    assert!(
        form.choices[0]
            .options
            .iter()
            .all(|option| option != "Prod")
    );
    assert_eq!(world.organisation, before);
}

#[test]
fn the_folder_to_file_into_only_takes_settings() {
    let mut world = World::discovered(&["web"]);
    let mut browser = world.browser();
    browser.select_row(1);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    assert!(form.fields.iter().all(|field| field.label != "Name"));
    assert!(form.choices.iter().all(|c| c.label != "Parent folder"));
    fill(&mut form, "Port", "2222");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(
        world
            .organisation
            .folder_settings(FolderId::UNSORTED)
            .unwrap()
            .port,
        Some(2222)
    );
}

#[test]
fn a_server_is_moved_to_another_folder() {
    let mut world = World::discovered(&["web"]);
    let folder = world.folder(FolderId::ROOT, "f");
    let browser = world.browser();
    let mut form = world.form(&browser, BrowserAction::Move);
    // A discovered server may also go back to be filed.
    assert!(form.choices[0].options.contains(&"Unsorted".to_owned()));
    choose(&mut form, "Folder", "f");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let web = ServerId::Discovered("web.sgkterm.test".to_owned());
    assert_eq!(world.organisation.folder_of(&web), folder);

    let mut manual = World::new();
    manual.server("db", FolderId::ROOT);
    let form = manual.form(&manual.browser(), BrowserAction::Move);
    assert!(!form.choices[0].options.contains(&"Unsorted".to_owned()));
}

#[test]
fn deleting_asks_first_and_return_does_not_confirm() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("db", folder);
    let mut browser = world.browser();
    let mut form = world.form(&browser, BrowserAction::Delete);
    assert!(form.body.join(" ").contains("db"));
    assert_eq!(form.submit(), Some(Role::Cancel));
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation.servers().count(), 0);

    world.server("kept", folder);
    world.refresh(&mut browser);
    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::DeleteFolder);
    assert_eq!(form.submit(), Some(Role::Cancel));
    assert!(form.body.join(" ").contains('f'));
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation.folders().count(), 0);
    assert_eq!(
        world.organisation.servers().next().unwrap().folder,
        FolderId::UNSORTED
    );
}

/// What a removed folder held is chosen in the box that asks, and nothing is
/// removed with it unless said.
#[test]
fn removing_a_folder_offers_to_remove_its_servers_and_rules() {
    let mut world = World::new();
    let top = world.folder(FolderId::ROOT, "top");
    let web = world.folder(top, "web");
    world.server("alpha", web);
    world
        .organisation
        .add_rule(Criterion::Name("web*".to_owned()), web)
        .unwrap();
    let mut browser = world.browser();
    browser.open_group_menu(Group::Folder(web));
    let mut form = world.form(&browser, BrowserAction::DeleteFolder);
    assert_eq!(form.submit(), Some(Role::Cancel));
    assert_eq!(form.choices.len(), 2);
    assert!(form.choices.iter().all(|choice| choice.chosen == 0));
    assert!(form.choices[1].label.contains("web*"));

    let before = world.organisation.clone();
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation.rules()[0].folder, top);

    world.organisation = before;
    let mut form = world.form(&browser, BrowserAction::DeleteFolder);
    form.cycle_choice(0, true);
    form.cycle_choice(1, true);
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation.servers().count(), 0);
    assert!(world.organisation.rules().is_empty());
}

#[test]
fn choices_are_walked_with_the_keyboard() {
    let world = World::new();
    let mut form = world.form(&world.browser(), BrowserAction::NewServer);
    form.focus(Target::Tags);
    form.next();
    let Target::Choice(rank) = form.target() else {
        panic!("{:?}", form.target());
    };
    assert!(form.field_mut().is_none());
    let count = form.choices[rank].options.len();
    form.cycle_choice(rank, false);
    assert_eq!(form.choices[rank].chosen, count - 1);
    form.cycle_choice(rank, true);
    assert_eq!(form.choices[rank].chosen, 0);
    // Return saves the form from a field or a choice.
    assert_eq!(form.submit(), Some(Role::Accept));
    form.focus(Target::Field(0));
    assert_eq!(form.submit(), Some(Role::Accept));
}

#[test]
fn every_form_speaks_every_language() {
    let mut world = World::discovered(&["web"]);
    world.folder(FolderId::ROOT, "f");
    world.server("db", FolderId::ROOT);
    let mut browser = world.browser();
    search(&mut browser, "db");
    search(&mut browser, "");
    browser.select_row(2);
    for action in [
        BrowserAction::NewServer,
        BrowserAction::NewFolder,
        BrowserAction::EditFolder,
        BrowserAction::DeleteFolder,
    ] {
        let titles: std::collections::BTreeSet<String> = Language::ALL
            .iter()
            .map(|&language| {
                let form = browser.form(action, language, &world.defaults()).unwrap();
                format!(
                    "{} {:?}",
                    form.title,
                    form.buttons.first().map(|b| &b.label)
                )
            })
            .collect();
        assert_eq!(titles.len(), 3, "{action:?}");
    }
    // What changes nothing by itself has no form.
    assert!(
        browser
            .form(BrowserAction::Connect, Language::English, &world.defaults())
            .is_none()
    );
}

#[test]
fn the_screen_says_that_the_list_cannot_be_read_anew_without_a_ticket() {
    let mut world = World::discovered(&["a"]);
    for language in Language::ALL {
        world.ticket = true;
        let with = world.browser_in(language).status;
        world.ticket = false;
        let lacking = world.browser_in(language).status;
        assert_eq!(lacking.len(), with.len() + 1, "{lacking:?}");
        assert_eq!(lacking[0], with[0]);
    }
}

/// Run on demand: `cargo test --release -p sgkterm-core --test browser --
/// --ignored --nocapture`.
#[test]
#[ignore = "a measure, run on demand"]
fn measures_of_a_large_inventory() {
    // Invented names, as many as a large directory holds.
    let names: Vec<String> = (0..5000).map(|rank| format!("server-{rank:05}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut world = World::new();
    let found = discovery(&names, Access::Verified);
    let file = world.home.path().join("inventory.toml");
    let organised = world.home.path().join("organisation.toml");
    let timed = |what: &str, act: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        act();
        let spent = start.elapsed();
        println!("{what}: {spent:?}");
        spent
    };
    world.inventory.apply(REALM, &found, now());
    timed("a discovery applied to 5000 servers", &mut || {
        world.inventory.apply(REALM, &found, now() + HOUR);
    });
    for folder in 0..100 {
        let folder = world.folder(FolderId::ROOT, &format!("folder-{folder:03}"));
        for rank in 0..20 {
            world.server(&format!("manual-{}-{rank:02}", folder.0), folder);
        }
    }
    let ids: Vec<ServerId> = names
        .iter()
        .take(2500)
        .map(|name| ServerId::Discovered(format!("{name}.sgkterm.test")))
        .collect();
    let folder = world.organisation.find_folder("folder-000").unwrap();
    timed("2500 servers filed at once", &mut || {
        world.organisation.place(&ids, folder).unwrap();
    });
    timed("the inventory written", &mut || {
        world.inventory.save(&file).unwrap();
        world.organisation.save(&organised).unwrap();
    });
    let loading = timed("the inventory read", &mut || {
        Inventory::load(&file).unwrap();
        Organisation::load(&organised).unwrap();
    });
    let building = timed("the servers brought together", &mut || {
        world.catalog();
    });
    let mut browser = None;
    let opening = timed("the screen opened", &mut || {
        let screen = world.browser();
        screen.listed();
        screen.details();
        browser = Some(screen);
    });
    let mut browser = browser.unwrap();
    let searching = timed("a search and its rows", &mut || {
        search(&mut browser, "4");
        browser.listed();
        browser.details();
    });
    let connecting = timed("the names offered to a quick connection", &mut || {
        world.defaults().offered_names();
    });
    for file in [&file, &organised] {
        let size = fs::metadata(file).unwrap().len() / 1024;
        println!("{} holds {size} kB", file.display());
    }
    assert!(loading < Duration::from_millis(500), "{loading:?}");
    assert!(building < Duration::from_millis(100), "{building:?}");
    assert!(opening < Duration::from_millis(200), "{opening:?}");
    assert!(searching < Duration::from_millis(50), "{searching:?}");
    assert!(connecting < Duration::from_millis(200), "{connecting:?}");
}

#[test]
fn a_warning_is_written_with_the_name_of_its_folder() {
    let mut world = World::discovered(&["web"]);
    world
        .organisation
        .set_folder_settings(
            FolderId::UNSORTED,
            ServerSettings {
                colour: Some(AlertColour::Red),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    let alert = world.browser().listed()[0].alert.clone().unwrap();
    assert_eq!(alert.colour, AlertColour::Red);
    let said: Vec<String> = Language::ALL
        .iter()
        .map(|language| language.alert_label(&alert.label))
        .collect();
    assert_eq!(said, ["Unsorted", "À classer", "Por clasificar"]);
    for (label, written) in [
        (AlertLabel::Folder("Pr\u{202e}od".to_owned()), "Prod"),
        (AlertLabel::Server("web".to_owned()), "web"),
    ] {
        assert_eq!(Language::English.alert_label(&label), written);
    }
}

#[test]
fn the_keyboard_stays_on_its_button_or_goes_back_to_the_search() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("db", folder);
    let mut browser = world.browser();
    let at = |browser: &Browser, action| {
        let rank = actions(browser).iter().position(|&a| a == action);
        Zone::Button(rank.expect("the button"))
    };
    browser.focus(at(&browser, BrowserAction::Delete));
    // A button appears before it: the keyboard follows its own.
    browser.select_row(2);
    browser.focus(at(&browser, BrowserAction::Refresh));
    browser.select_row(0);
    assert_eq!(browser.zone(), Zone::Tree);
    browser.focus(at(&browser, BrowserAction::Refresh));
    browser.mark_all();
    browser.focus(at(&browser, BrowserAction::Delete));
    // Gone, nothing else takes its place under the keyboard.
    world.organisation = Organisation::default();
    world.refresh(&mut browser);
    assert_eq!(browser.zone(), Zone::Search);
}

#[test]
fn servers_are_imported_into_the_folder_shown() {
    let mut world = World::discovered(&["a"]);
    let folder = world.folder(FolderId::ROOT, "f");
    let mut browser = world.browser();
    assert!(actions(&browser).contains(&BrowserAction::Import));
    assert_eq!(browser.destination(), FolderId::ROOT);
    browser.select_row(1);
    assert_eq!(browser.destination(), FolderId::ROOT);
    browser.select_row(2);
    assert_eq!(browser.destination(), folder);
}

#[test]
fn the_hints_follow_the_folder_chosen_in_a_form() {
    let mut world = World::new();
    for (name, port) in [("A", 1111), ("B", 2222)] {
        let folder = world.folder(FolderId::ROOT, name);
        let settings = ServerSettings {
            port: Some(port),
            ..ServerSettings::default()
        };
        world
            .organisation
            .set_folder_settings(folder, settings)
            .unwrap();
    }
    let browser = world.browser();
    for action in [BrowserAction::NewServer, BrowserAction::NewFolder] {
        let mut form = world.form(&browser, action);
        assert!(!hint(&form, "Port").contains("1111"));
        let label = form.choices[0].label.clone();
        choose(&mut form, &label, "A");
        assert!(hint(&form, "Port").contains("1111"), "{action:?}");
        choose(&mut form, &label, "B");
        assert!(hint(&form, "Port").contains("2222"), "{action:?}");
    }
}

/// A form whose first choice, the folder, has the keyboard.
fn choosing_a_folder(world: &mut World) -> Dialog {
    let prod = world.folder(FolderId::ROOT, "Prod");
    world.folder(prod, "API Back");
    world.folder(FolderId::ROOT, "Test");
    let settings = ServerSettings {
        port: Some(1111),
        ..ServerSettings::default()
    };
    world
        .organisation
        .set_folder_settings(prod, settings)
        .unwrap();
    let browser = world.browser();
    let mut form = world.form(&browser, BrowserAction::NewServer);
    form.focus(Target::Choice(0));
    form
}

#[test]
fn a_list_of_options_opens_on_the_chosen_one_and_is_walked() {
    let mut world = World::new();
    let mut form = choosing_a_folder(&mut world);
    assert_eq!(form.opened(), None);
    form.open_choice(0);
    let count = form.choices[0].options.len();
    assert_eq!(form.opened(), Some((0, 0)));
    form.highlight(false);
    assert_eq!(form.opened(), Some((0, count - 1)));
    form.highlight(true);
    form.highlight(true);
    assert_eq!(form.opened(), Some((0, 1)));
    // Nothing is chosen until it is picked.
    assert_eq!(form.choices[0].chosen, 0);
    // Return picks, and does not save the form.
    assert_eq!(form.submit(), None);
    assert_eq!(form.opened(), None);
    assert_eq!(form.choices[0].chosen_text(), "Prod");
    assert!(hint(&form, "Port").contains("1111"));
    // Closed, Return saves.
    assert_eq!(form.submit(), Some(Role::Accept));
}

#[test]
fn a_list_of_options_closes_without_choosing() {
    let mut world = World::new();
    let mut form = choosing_a_folder(&mut world);
    form.open_choice(0);
    form.highlight(true);
    assert!(form.close_choice());
    assert!(!form.close_choice());
    assert_eq!(form.choices[0].chosen, 0);
    // So does leaving it, by the keyboard or the mouse.
    form.open_choice(0);
    form.highlight(true);
    form.next();
    assert_eq!(form.opened(), None);
    form.open_choice(0);
    assert_eq!(form.target(), Target::Choice(0));
    form.focus(Target::Field(0));
    assert_eq!(form.opened(), None);
    assert_eq!(form.choices[0].chosen, 0);
}

#[test]
fn an_option_is_picked_from_the_list() {
    let mut world = World::new();
    let mut form = choosing_a_folder(&mut world);
    form.open_choice(0);
    form.pick(0, 1);
    assert_eq!(form.opened(), None);
    assert_eq!(form.choices[0].chosen_text(), "Prod");
    assert!(hint(&form, "Port").contains("1111"));
    // What does not exist changes nothing.
    form.pick(0, 99);
    form.pick(99, 0);
    form.open_choice(99);
    assert_eq!(form.choices[0].chosen, 1);
    assert_eq!(form.opened(), None);
}

#[test]
fn typing_goes_to_an_option_of_the_open_list() {
    let mut world = World::new();
    let mut form = choosing_a_folder(&mut world);
    // Closed, nothing is typed anywhere.
    form.seek("t");
    assert_eq!(form.opened(), None);
    form.open_choice(0);
    let at = |form: &Dialog| {
        let (rank, option) = form.opened().unwrap();
        form.choices[rank].options[option].clone()
    };
    // The start of a name comes before a name holding it, in any case.
    form.seek("t");
    assert_eq!(at(&form), "Test");
    form.seek("x");
    assert_eq!(at(&form), "Test", "nothing fits: the highlight stays");
    // The name of a folder, whatever holds it, spaces included.
    form.open_choice(0);
    for typed in ["a", "p", "i", " ", "b"] {
        form.seek(typed);
    }
    assert_eq!(at(&form), "Prod/API Back");
    // What is typed can be taken back.
    for _ in 0..5 {
        form.seek_back();
    }
    form.seek("pr");
    assert_eq!(at(&form), "Prod");
}

#[test]
fn a_plain_click_selects_that_server_alone() {
    let world = World::discovered(&["a", "b", "c", "d"]);
    let mut browser = world.browser();
    browser.mark_all();
    browser.click_line(2);
    assert_eq!(browser.cursor(), Some(2));
    assert!(browser.listed().iter().all(|line| !line.marked));
    assert_eq!(browser.acted_on().len(), 1);
}

#[test]
fn a_command_click_adds_to_the_highlighted_server() {
    let world = World::discovered(&["a", "b", "c", "d"]);
    let mut browser = world.browser();
    let marked = |browser: &Browser| -> Vec<usize> {
        let lines = browser.listed();
        (0..lines.len())
            .filter(|&rank| lines[rank].marked)
            .collect()
    };
    // Merely highlighted, the first one is selected already.
    browser.mark_line(2);
    assert_eq!(marked(&browser), [0, 2]);
    browser.mark_line(3);
    assert_eq!(marked(&browser), [0, 2, 3]);
    browser.mark_line(2);
    assert_eq!(marked(&browser), [0, 3]);
    // On the highlighted one itself, it only marks it.
    browser.click_line(1);
    browser.mark_line(1);
    assert_eq!(marked(&browser), [1]);
    // Unmarked again, nothing else comes back.
    browser.mark_line(1);
    assert!(marked(&browser).is_empty());
}

#[test]
fn what_was_acted_on_together_is_let_go() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("one", folder);
    world.server("two", folder);
    for action in [
        BrowserAction::Move,
        BrowserAction::Tags,
        BrowserAction::Delete,
    ] {
        let mut browser = world.browser();
        browser.mark_all();
        let form = world.form(&browser, action);
        browser.applied(&form);
        assert!(
            browser.listed().iter().all(|line| !line.marked),
            "{action:?}"
        );
        assert_eq!(browser.status.len(), 1);
    }
    // Saving a search acts on no server.
    let mut browser = world.browser();
    search(&mut browser, "o");
    browser.mark_all();
    let form = world.form(&browser, BrowserAction::SaveView);
    browser.applied(&form);
    assert!(browser.listed().iter().all(|line| line.marked));
}

#[test]
fn a_server_is_marked_sensitive_and_says_from_where() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "production");
    world.server("db", folder);
    let mut browser = world.browser();
    let detail = |browser: &Browser| {
        let details = browser.details();
        let line = details.iter().find(|line| line.starts_with("Sensitive"));
        line.expect("a line").clone()
    };
    assert_eq!(detail(&browser), "Sensitive server: no (usual value)");

    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    assert_eq!(chosen(&form, "Sensitive server"), "Inherited");
    let hint = choice_hint(&form, "Sensitive server");
    assert!(hint.ends_with("no (usual value)"), "{hint}");
    choose(&mut form, "Sensitive server", "yes");
    assert!(world.apply(&mut form), "{:?}", form.error);
    world.refresh(&mut browser);
    assert_eq!(
        detail(&browser),
        "Sensitive server: yes (folder production)"
    );

    let mut form = world.form(&browser, BrowserAction::EditServer);
    let hint = choice_hint(&form, "Sensitive server");
    assert!(hint.ends_with("yes (folder production)"), "{hint}");
    choose(&mut form, "Sensitive server", "no");
    assert!(world.apply(&mut form), "{:?}", form.error);
    world.refresh(&mut browser);
    assert_eq!(detail(&browser), "Sensitive server: no (this server)");
}

#[test]
fn the_agent_is_lent_by_a_setting_that_says_from_where() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "tools");
    world.server("build", folder);
    let mut browser = world.browser();
    let detail = |browser: &Browser| {
        let details = browser.details();
        let line = details.iter().find(|line| line.starts_with("Agent"));
        line.expect("a line").clone()
    };
    assert_eq!(detail(&browser), "Agent forwarding: no (usual value)");

    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    assert_eq!(chosen(&form, "Agent forwarding"), "Inherited");
    let hint = choice_hint(&form, "Agent forwarding");
    assert!(hint.ends_with("no (usual value)"), "{hint}");
    choose(&mut form, "Agent forwarding", "yes");
    assert!(world.apply(&mut form), "{:?}", form.error);
    world.refresh(&mut browser);
    assert_eq!(detail(&browser), "Agent forwarding: yes (folder tools)");
}

/// Types the text in the field whose label starts with `label`.
fn type_into(form: &mut Dialog, label: &str, text: &str) {
    let field = form
        .fields
        .iter_mut()
        .find(|field| field.label.starts_with(label))
        .unwrap_or_else(|| panic!("no field {label}"));
    field.input.preset(text);
}

#[test]
fn the_ssh_agent_is_set_by_a_folder_and_says_from_where() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "tools");
    world.server("build", folder);
    let mut browser = world.browser();
    let detail = |browser: &Browser| {
        let details = browser.details();
        let line = details.iter().find(|line| line.starts_with("SSH agent"));
        line.expect("a line").clone()
    };
    assert!(
        detail(&browser).ends_with("/run/agent (usual value)"),
        "{}",
        detail(&browser)
    );

    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    let at = form
        .fields
        .iter()
        .position(|field| field.label.starts_with("SSH agent"))
        .unwrap();
    assert!(!form.fields[at].picks_file, "no window lists a socket");
    type_into(&mut form, "SSH agent", "agent");
    assert!(!world.apply(&mut form));
    type_into(&mut form, "SSH agent", "/run/pass.sock");
    assert!(world.apply(&mut form), "{:?}", form.error);
    world.refresh(&mut browser);
    assert!(
        detail(&browser).ends_with("/run/pass.sock (folder tools)"),
        "{}",
        detail(&browser)
    );
}

#[test]
fn one_server_at_a_time_is_diagnosed() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("a", folder);
    world.server("b", folder);
    let mut browser = world.browser();
    search(&mut browser, "a");
    assert!(actions(&browser).contains(&BrowserAction::Diagnose));
    assert_eq!(browser.destinations().len(), 1);
    search(&mut browser, "");
    browser.select_all();
    assert!(browser.destinations().len() > 1);
    assert!(!actions(&browser).contains(&BrowserAction::Diagnose));
}

/// What the button selecting everything says.
fn select_all_says(browser: &Browser) -> &str {
    &browser
        .buttons
        .iter()
        .find(|button| button.action == BrowserAction::SelectAll)
        .expect("a server is listed")
        .label
}

#[test]
fn once_every_server_is_selected_the_button_takes_the_selection_back() {
    let mut world = World::discovered(&["a"]);
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("b", folder);
    let mut browser = world.browser();
    let select = Language::English.text(Text::SelectAll);
    let unselect = Language::English.text(Text::SelectNone);
    assert_eq!(select_all_says(&browser), select);
    browser.select_all();
    assert_eq!(select_all_says(&browser), unselect);
    // One taken out: not every server is selected any more.
    browser.mark_line(0);
    assert_eq!(select_all_says(&browser), select);
    browser.mark_line(0);
    assert_eq!(select_all_says(&browser), unselect);
    browser.select_all();
    assert_eq!(select_all_says(&browser), select);
    assert!(browser.destinations().len() == 1);
}

/// The cards of the page: what each is, its title and what it says besides.
fn tiles(browser: &Browser) -> Vec<(TileKind, String, String)> {
    browser
        .tiles()
        .iter()
        .map(|tile| (tile.kind.clone(), tile.title.clone(), tile.detail.clone()))
        .collect()
}

#[test]
fn the_page_offers_the_top_folders_the_recent_destinations_and_the_workspaces() {
    let mut world = World::discovered(&["a"]);
    let web = world.folder(FolderId::ROOT, "web");
    world.folder(web, "inner");
    let base = world.folder(FolderId::ROOT, "base");
    world.server("db1", base);
    world.server("db2", base);
    let settings = ServerSettings {
        colour: Some(AlertColour::Red),
        ..ServerSettings::default()
    };
    world
        .organisation
        .set_folder_settings(web, settings)
        .unwrap();
    let mut browser = world.browser();
    let recent: Vec<_> = (1..=8)
        .map(|rank| Destination::new(&format!("alice@host{rank}"), "", ""))
        .collect();
    let mut workspaces = Workspaces::default();
    workspaces
        .keep("morning", vec![Shape::Pane(Origin::Local); 2])
        .unwrap();
    browser.set_shortcuts(&recent, &workspaces);

    let shown = tiles(&browser);
    // The folders of the top, by name, with how many servers they hold.
    assert_eq!(
        shown[..2],
        [
            (
                TileKind::Folder(base),
                "base".to_owned(),
                "2 servers".to_owned()
            ),
            (
                TileKind::Folder(web),
                "web".to_owned(),
                "0 servers".to_owned()
            ),
        ]
    );
    assert_eq!(browser.tiles()[0].colour, None);
    assert_eq!(browser.tiles()[1].colour, Some(AlertColour::Red));
    // Six destinations, the latest first.
    assert_eq!(
        shown[2],
        (
            TileKind::Recent(recent[0].clone()),
            "alice@host1".to_owned(),
            String::new()
        )
    );
    assert_eq!(
        shown
            .iter()
            .filter(|(kind, ..)| matches!(kind, TileKind::Recent(_)))
            .count(),
        6
    );
    assert_eq!(
        shown[8],
        (
            TileKind::Workspace("morning".to_owned()),
            "morning".to_owned(),
            "2 tabs".to_owned()
        )
    );
    // A search, or a folder shown, leaves the room to the list.
    search(&mut browser, "db");
    assert!(browser.tiles().is_empty());
    search(&mut browser, "");
    assert_eq!(browser.tiles().len(), 9);
    browser.select_row(2);
    assert!(browser.tiles().is_empty());
}

#[test]
fn a_card_of_a_folder_shows_its_servers_and_the_others_open() {
    let mut world = World::new();
    let base = world.folder(FolderId::ROOT, "base");
    world.server("db1", base);
    let mut browser = world.browser();
    let recent = [Destination::new("alice@host", "alice@jump", "")];
    browser.set_shortcuts(&recent, &Workspaces::default());
    // A recent destination says through what it is reached.
    assert_eq!(browser.tiles()[1].detail, "alice@jump");
    browser.focus(Zone::Tiles);
    assert_eq!(browser.tile_cursor(), 0);
    browser.down();
    assert_eq!(browser.tile_cursor(), 1);
    assert_eq!(browser.submit(), Some(BrowserAction::OpenTile));
    assert_eq!(
        browser.chosen_tile().map(|tile| &tile.kind),
        Some(&TileKind::Recent(recent[0].clone()))
    );
    // Round to the first one.
    browser.down();
    assert_eq!(browser.submit(), None);
    assert_eq!(browser.scope(), Scope::Folder(base));
    assert_eq!(browser.zone(), Zone::List);
    // A click does the same.
    browser.select_row(0);
    assert_eq!(browser.click_tile(1), Some(BrowserAction::OpenTile));
    assert_eq!(browser.click_tile(0), None);
    assert_eq!(browser.scope(), Scope::Folder(base));
    assert_eq!(browser.click_tile(7), None);
}

#[test]
fn without_cards_the_keyboard_skips_them() {
    let world = World::new();
    let mut browser = world.browser();
    browser.next();
    while matches!(browser.zone(), Zone::Button(_)) {
        browser.next();
        assert_ne!(browser.zone(), Zone::Tiles);
    }
    assert_eq!(browser.zone(), Zone::List);
    browser.focus(Zone::Tiles);
    assert_eq!(browser.zone(), Zone::List);
}

#[test]
fn an_account_typed_in_the_search_is_connected_to() {
    let mut world = World::discovered(&["a"]);
    world.server("manual", FolderId::ROOT);
    let mut browser = world.browser();
    assert_eq!(browser.typed(), None);
    for text in ["alice@elsewhere.example", "  root@10.0.0.1:2222 "] {
        search(&mut browser, text);
        assert_eq!(browser.typed(), Some(text.trim()), "{text}");
        assert_eq!(browser.destinations(), [text.trim()]);
        assert_eq!(browser.submit(), Some(BrowserAction::Connect));
        assert!(actions(&browser).contains(&BrowserAction::Connect));
        assert!(actions(&browser).contains(&BrowserAction::Beside));
        assert!(actions(&browser).contains(&BrowserAction::Diagnose));
        assert!(!actions(&browser).contains(&BrowserAction::EditServer));
    }
    // Words to search for are no destination.
    for text in ["alice", "alice@", "@host", "a b@c", "web alice@host"] {
        search(&mut browser, text);
        assert_eq!(browser.typed(), None, "{text}");
    }
}

#[test]
fn a_right_click_offers_what_acts_on_the_servers() {
    use BrowserAction as Action;
    let mut world = World::discovered(&["a"]);
    let folder = world.folder(FolderId::ROOT, "f");
    world.server("manual", folder);
    let mut browser = world.browser();
    let menu = |browser: &Browser| -> Vec<Action> {
        browser.menu().iter().map(|button| button.action).collect()
    };
    browser.select_row(2);
    browser.open_menu(0);
    assert_eq!(
        menu(&browser),
        [
            Action::Connect,
            Action::Beside,
            Action::Diagnose,
            Action::OpenAs,
            Action::EditServer,
            Action::CopyServer,
            Action::Move,
            Action::Tags,
            Action::Delete
        ]
    );
    // On a server outside what is marked, it alone is acted on.
    browser.select_row(0);
    browser.mark_all();
    assert_eq!(
        menu(&browser),
        [
            Action::Connect,
            Action::Beside,
            Action::EditServer,
            Action::Move,
            Action::Tags,
            Action::Delete,
        ]
    );
    // On one of those marked, they all stay so.
    browser.open_menu(1);
    assert_eq!(browser.acted_on().len(), 2);
    browser.clear_marks();
    browser.click_line(0);
    browser.open_menu(1);
    assert_eq!(browser.acted_on().len(), 1);
    assert_eq!(browser.cursor(), Some(1));
}

#[test]
fn a_folder_shown_offers_cards_for_the_folders_it_holds() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    let front = world.folder(web, "front");
    world.folder(front, "deeper");
    let back = world.folder(web, "back");
    world.server("a", front);
    let mut browser = world.browser();
    browser.set_shortcuts(
        &[Destination::new("alice@host", "", "")],
        &Workspaces::default(),
    );
    browser.click_tile(0);
    assert_eq!(browser.scope(), Scope::Folder(web));
    // Its folders only: neither those further down nor what was connected to.
    assert_eq!(
        tiles(&browser)
            .into_iter()
            .map(|(kind, ..)| kind)
            .collect::<Vec<_>>(),
        [TileKind::Folder(back), TileKind::Folder(front)]
    );
    browser.click_tile(1);
    assert_eq!(browser.scope(), Scope::Folder(front));
    assert_eq!(tiles(&browser).len(), 1);
    // Where it is, from every server, each step leading back.
    let path: Vec<_> = browser.path();
    assert_eq!(
        path.iter().map(|step| step.1.as_str()).collect::<Vec<_>>(),
        ["All servers", "web", "front"]
    );
    browser.select_row(path[1].0);
    assert_eq!(browser.scope(), Scope::Folder(web));
    browser.select_row(0);
    assert_eq!(browser.path().len(), 1);
}

#[test]
fn the_arrows_walk_servers_laid_out_in_columns() {
    let world = World::discovered(&["a", "b", "c", "d", "e", "f", "g", "h"]);
    let mut browser = world.browser();
    browser.set_columns(3);
    for _ in [3, 6] {
        browser.down();
    }
    assert_eq!(browser.cursor(), Some(6));
    // The last line may be short: its last server stands below.
    browser.down();
    assert_eq!(browser.cursor(), Some(7));
    browser.down();
    assert_eq!(browser.cursor(), Some(7));
    browser.up();
    assert_eq!(browser.cursor(), Some(4));
    browser.up();
    browser.up();
    assert_eq!(browser.cursor(), Some(1));
    // Left and right go through the list, round at its ends.
    browser.focus(Zone::List);
    browser.across(false);
    browser.across(false);
    assert_eq!(browser.cursor(), Some(7));
    browser.across(true);
    assert_eq!(browser.cursor(), Some(0));
    // In the search, they move the cursor of the text instead.
    browser.focus(Zone::Search);
    browser.across(true);
    assert_eq!(browser.cursor(), Some(0));
    // In one column, up and down go round as before.
    browser.set_columns(0);
    browser.up();
    assert_eq!(browser.cursor(), Some(7));
}

#[test]
fn the_chosen_server_is_described_setting_by_setting() {
    let mut world = World::new();
    let prod = world.folder(FolderId::ROOT, "prod");
    let settings = ServerSettings {
        colour: Some(AlertColour::Red),
        ..ServerSettings::default()
    };
    world
        .organisation
        .set_folder_settings(prod, settings)
        .unwrap();
    world.server("db", prod);
    let browser = world.browser();
    let sheet = browser.sheet().expect("a sheet");
    assert_eq!(sheet.name, "db");
    assert_eq!(sheet.address, "db.example.test");
    assert_eq!(
        sheet.alert.map(|alert| alert.colour),
        Some(AlertColour::Red)
    );
    assert_eq!(sheet.problem, None);
    let said: Vec<_> = sheet
        .settings
        .iter()
        .map(|line| {
            (
                line.label.as_str(),
                line.value.as_str(),
                line.origin.as_str(),
            )
        })
        .collect();
    assert_eq!(said[0], ("Account", "local", "usual value"));
    // What nothing set can be told apart, to be said more quietly.
    let usual: Vec<_> = sheet.settings.iter().map(|line| line.usual).collect();
    assert!(usual[0] && usual[1]);
    assert!(sheet.settings.iter().any(|line| !line.usual));
    assert_eq!(said[1], ("Port", "22", "usual value"));
    assert!(said.contains(&("Colour", "Red", "folder prod")), "{said:?}");
    // Nothing chosen, nothing described.
    let empty = World::new().browser();
    assert_eq!(empty.sheet(), None);
}

#[test]
fn a_card_of_a_folder_warns_as_its_servers_do() {
    let mut world = World::new();
    let prod = world.folder(FolderId::ROOT, "prod");
    let api = world.folder(prod, "api");
    let lab = world.folder(prod, "lab");
    world.folder(api, "deeper");
    for (folder, colour) in [(prod, AlertColour::Red), (lab, AlertColour::Off)] {
        let settings = ServerSettings {
            colour: Some(colour),
            ..ServerSettings::default()
        };
        world
            .organisation
            .set_folder_settings(folder, settings)
            .unwrap();
    }
    let mut browser = world.browser();
    browser.click_tile(0);
    let colours =
        |browser: &Browser| -> Vec<_> { browser.tiles().iter().map(|tile| tile.colour).collect() };
    // A folder takes the colour of the one holding it, unless it says none.
    assert_eq!(colours(&browser), [Some(AlertColour::Red), None]);
    browser.click_tile(0);
    assert_eq!(browser.scope(), Scope::Folder(api));
    assert_eq!(colours(&browser), [Some(AlertColour::Red)]);
}

#[test]
fn a_folder_shown_or_a_group_pointed_at_offers_to_open_all_it_holds() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    world.server("a", web);
    world.server("b", web);
    let one = world.folder(FolderId::ROOT, "one");
    world.server("c", one);
    let mut browser = world.browser();
    let offered = |browser: &Browser| {
        browser
            .buttons
            .iter()
            .find(|button| button.action == BrowserAction::OpenAll)
            .map(|button| button.label.clone())
    };
    assert_eq!(offered(&browser), None);
    // A folder of several servers offers it while shown; one server needs none.
    browser.select_row(2);
    assert_eq!(offered(&browser), None);
    browser.select_row(3);
    assert_eq!(browser.scope(), Scope::Folder(web));
    assert_eq!(offered(&browser).as_deref(), Some("Open all (2)"));
    assert_eq!(browser.group(), Some(Group::Folder(web)));
    // A right click on a folder offers it wherever one is.
    browser.select_row(0);
    browser.open_group_menu(Group::Folder(web));
    assert_eq!(browser.pointed(), Some(&Group::Folder(web)));
    let menu = browser.menu();
    assert_eq!(menu.len(), 5);
    assert_eq!(menu[0].action, BrowserAction::OpenAll);
    assert_eq!(menu[0].label, "Open all (2)");
    assert_eq!(menu[1].action, BrowserAction::RunAll);
    assert_eq!(menu[1].label, "Run a command (2)…");
    assert_eq!(browser.group(), Some(Group::Folder(web)));
    // A click on a server gives its own menu back.
    browser.open_menu(0);
    assert!(
        browser
            .menu()
            .iter()
            .all(|button| button.action != BrowserAction::OpenAll)
    );
    assert_eq!(browser.group(), None);
}

/// As on a server, a right click chooses: the card of the folder takes the
/// choice, and the server chosen until then loses it.
#[test]
fn a_right_click_on_the_card_of_a_folder_chooses_it() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    world.server("a", FolderId::ROOT);
    world.server("b", web);
    let mut browser = world.browser();
    browser.click_line(0);
    assert!(browser.server_chosen());
    assert!(browser.sheet().is_some());
    let rank = browser
        .tiles()
        .iter()
        .position(|tile| tile.kind == TileKind::Folder(web))
        .unwrap();
    let scope = browser.scope();
    browser.choose_tile(rank);
    browser.open_group_menu(Group::Folder(web));
    browser.close_menu();
    // Nothing is opened, and the choice stays once the menu is gone.
    assert_eq!(browser.scope(), scope);
    assert_eq!((browser.zone(), browser.tile_cursor()), (Zone::Tiles, rank));
    assert!(!browser.server_chosen());
    assert!(browser.sheet().is_none());
    browser.click_line(0);
    assert!(browser.server_chosen());
}

#[test]
fn a_right_click_on_a_folder_offers_what_manages_it() {
    use BrowserAction::{DeleteFolder, EditFolder, NewFolder};
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    world.folder(FolderId::ROOT, "empty");
    world.server("a", web);
    let mut browser = world.browser();
    let offered = |browser: &Browser| -> Vec<BrowserAction> {
        browser.menu().iter().map(|button| button.action).collect()
    };
    let empty = browser.rows()[2].scope;
    let Scope::Folder(empty) = empty else {
        panic!("a folder is listed: {empty:?}");
    };
    // An empty folder has nothing to open.
    browser.open_group_menu(Group::Folder(empty));
    assert_eq!(offered(&browser), [NewFolder, EditFolder, DeleteFolder]);
    // What is chosen acts on the folder pointed at, not on the one shown.
    let defaults = world.defaults();
    let form = |browser: &Browser, action| browser.form(action, Language::English, &defaults);
    let edit = form(&browser, EditFolder).unwrap();
    assert_eq!(edit.fields[0].input.text(), "empty");
    let new = form(&browser, NewFolder).unwrap();
    assert_eq!(new.choices[0].chosen_text(), "empty");
    let delete = form(&browser, DeleteFolder).unwrap();
    assert!(delete.body.join(" ").contains("empty"), "{:?}", delete.body);
    // Servers to be filed arrive in a folder that cannot be removed nor
    // hold another.
    browser.open_group_menu(Group::Folder(FolderId::UNSORTED));
    assert_eq!(offered(&browser), [EditFolder]);
    // A tag is no folder.
    browser.open_group_menu(Group::Tag("web".to_owned()));
    assert!(!offered(&browser).contains(&NewFolder));
    // Once let go, the folder shown is acted on again.
    browser.close_menu();
    assert!(form(&browser, EditFolder).is_none());
}

#[test]
fn a_key_file_may_be_chosen_wherever_it_is_asked_for() {
    let mut world = World::new();
    world.folder(FolderId::ROOT, "web");
    let browser = world.browser();
    let defaults = world.defaults();
    for action in [BrowserAction::NewServer, BrowserAction::NewFolder] {
        let form = browser.form(action, Language::English, &defaults).unwrap();
        let picked: Vec<&str> = form
            .fields
            .iter()
            .filter(|field| field.picks_file)
            .map(|field| field.label.as_str())
            .collect();
        // A key belongs to an identity, not to a server or a folder. Nor is the
        // socket of an agent picked: the file windows of macOS do not list one.
        assert!(picked.is_empty(), "{picked:?}");
    }
    let quick = Dialog::quick_connect(Language::English);
    let picked: Vec<bool> = quick.fields.iter().map(|field| field.picks_file).collect();
    assert_eq!(picked, [false, false, true]);
}

#[test]
fn the_way_through_other_servers_is_said_in_plain_words() {
    for (language, label, field) in [
        (Language::English, "Go through (jump hosts)", "servers"),
        (Language::French, "Passer par (rebond)", "serveurs"),
        (Language::Spanish, "Pasar por (salto)", "servidores"),
    ] {
        assert_eq!(language.text(Text::JumpHostsLabel), label);
        let asked = language.text(Text::JumpHostsField);
        assert!(asked.contains(field), "{asked}");
    }
}

#[test]
fn a_page_shown_anew_can_list_what_it_listed_before() {
    let mut world = World::new();
    let prod = world.folder(FolderId::ROOT, "Prod");
    let mut browser = world.browser();
    browser.select_row(2);
    assert_eq!(browser.scope(), Scope::Folder(prod));
    let mut anew = world.browser();
    assert_eq!(anew.scope(), Scope::All);
    anew.restore_scope(browser.scope());
    assert_eq!(anew.scope(), Scope::Folder(prod));
    // A folder that is gone changes nothing.
    let mut gone = world.browser();
    gone.restore_scope(Scope::Folder(FolderId(999)));
    assert_eq!(gone.scope(), Scope::All);
}

#[test]
fn a_page_shown_anew_keeps_what_was_searched() {
    let mut world = World::new();
    let root = FolderId::ROOT;
    world.server("alpha", root);
    world.server("beta", root);
    let mut browser = world.browser();
    browser.focus(Zone::Search);
    let field = browser.search_mut().unwrap();
    field.insert("alp");
    browser.searched();
    let found = browser.listed().len();
    let mut anew = world.browser();
    assert!(anew.listed().len() > found);
    anew.restore_search(&browser.search);
    assert_eq!(anew.search.text(), "alp");
    assert_eq!(anew.listed().len(), found);
}

fn labels(browser: &Browser) -> Vec<&str> {
    browser
        .rows()
        .iter()
        .map(|row| row.label.as_str())
        .collect()
}

/// Apps holds web and db, web holds blue; zoo holds nothing.
fn nested() -> (World, FolderId, FolderId, FolderId) {
    let mut world = World::discovered(&["a"]);
    let apps = world.folder(FolderId::ROOT, "Apps");
    let web = world.folder(apps, "web");
    let _db = world.folder(apps, "db");
    let blue = world.folder(web, "blue");
    world.folder(FolderId::ROOT, "zoo");
    world.server("one", blue);
    world.server("two", apps);
    (world, apps, web, blue)
}

#[test]
fn a_folder_says_whether_it_holds_folders_and_whether_they_are_shown() {
    let (world, _, _, _) = nested();
    let browser = world.browser();
    let folds: Vec<_> = browser
        .rows()
        .iter()
        .map(|row| (row.label.as_str(), row.fold))
        .collect();
    assert_eq!(
        folds,
        [
            ("All servers", Fold::Leaf),
            ("Unsorted", Fold::Leaf),
            ("Apps", Fold::Open),
            ("db", Fold::Leaf),
            ("web", Fold::Open),
            ("blue", Fold::Leaf),
            ("zoo", Fold::Leaf),
        ]
    );
}

#[test]
fn collapsing_a_folder_hides_what_it_holds_at_any_depth() {
    let (world, _, _, _) = nested();
    let mut browser = world.browser();
    assert!(browser.collapse_row(2));
    assert_eq!(labels(&browser), ["All servers", "Unsorted", "Apps", "zoo"]);
    assert_eq!(browser.rows()[2].fold, Fold::Closed);
    // Its count still says what it holds.
    assert_eq!(browser.rows()[2].count, 2);
    assert!(browser.expand_row(2));
    assert_eq!(
        labels(&browser),
        [
            "All servers",
            "Unsorted",
            "Apps",
            "db",
            "web",
            "blue",
            "zoo"
        ]
    );
}

#[test]
fn a_folder_collapsed_inside_another_stays_so_when_the_other_opens() {
    let (world, _, _, _) = nested();
    let mut browser = world.browser();
    assert!(browser.collapse_row(4));
    assert!(browser.collapse_row(2));
    assert!(browser.expand_row(2));
    assert_eq!(
        labels(&browser),
        ["All servers", "Unsorted", "Apps", "db", "web", "zoo"]
    );
    assert_eq!(browser.rows()[4].fold, Fold::Closed);
}

#[test]
fn toggling_does_the_other_thing_and_a_row_without_folders_does_nothing() {
    let (world, _, _, _) = nested();
    let mut browser = world.browser();
    assert!(browser.toggle_row(2));
    assert_eq!(browser.rows()[2].fold, Fold::Closed);
    assert!(browser.toggle_row(2));
    assert_eq!(browser.rows()[2].fold, Fold::Open);
    // A folder holding none, a view, every server.
    for rank in [0, 1, 3, 5, 6] {
        assert!(!browser.toggle_row(rank));
        assert!(!browser.collapse_row(rank));
        assert!(!browser.expand_row(rank));
    }
    assert!(!browser.expand_row(2));
    assert!(!browser.expand_row(99));
}

#[test]
fn collapsing_the_folder_around_the_one_shown_shows_it_instead() {
    let (world, apps, _, _) = nested();
    let mut browser = world.browser();
    browser.select_row(5);
    assert_eq!(names(&browser), ["one"]);
    assert!(browser.collapse_row(2));
    assert_eq!(browser.scope(), Scope::Folder(apps));
    assert_eq!(names(&browser), ["one", "two"]);
}

#[test]
fn collapsing_a_folder_keeps_what_is_shown_while_it_stays_in_view() {
    let (world, apps, web, _) = nested();
    let mut browser = world.browser();
    browser.select_row(4);
    assert!(browser.collapse_row(4));
    assert_eq!(browser.scope(), Scope::Folder(web));
    // The one shown goes to the folder that now hides it.
    assert!(browser.collapse_row(2));
    assert_eq!(browser.scope(), Scope::Folder(apps));
}

#[test]
fn what_is_collapsed_stays_so_when_the_inventory_is_read_again() {
    let (mut world, _, _, _) = nested();
    let mut browser = world.browser();
    browser.collapse_row(2);
    world.server("three", FolderId::ROOT);
    world.refresh(&mut browser);
    assert_eq!(labels(&browser), ["All servers", "Unsorted", "Apps", "zoo"]);
}

#[test]
fn the_cards_of_a_collapsed_folder_still_offer_its_folders() {
    let (world, apps, web, _) = nested();
    let mut browser = world.browser();
    browser.select_row(2);
    browser.collapse_row(2);
    let titles: Vec<_> = browser
        .tiles()
        .iter()
        .map(|tile| tile.title.as_str())
        .collect();
    assert_eq!(titles, ["db", "web"]);
    // Choosing one shows it, which opens what hid it.
    let rank = browser
        .tiles()
        .iter()
        .position(|tile| tile.kind == TileKind::Folder(web))
        .unwrap();
    browser.click_tile(rank);
    assert_eq!(browser.scope(), Scope::Folder(web));
    assert_eq!(browser.rows()[2].fold, Fold::Open);
    assert!(
        browser
            .rows()
            .iter()
            .any(|row| row.scope == Scope::Folder(web))
    );
    let _ = apps;
}

#[test]
fn restoring_a_folder_hidden_by_another_opens_the_other() {
    let (world, _, _, blue) = nested();
    let mut browser = world.browser();
    browser.collapse_row(2);
    browser.restore_scope(Scope::Folder(blue));
    assert_eq!(browser.scope(), Scope::Folder(blue));
    assert_eq!(browser.rows()[2].fold, Fold::Open);
}

#[test]
fn the_keyboard_walks_the_folders_shown_only() {
    let (world, apps, _, _) = nested();
    let mut browser = world.browser();
    browser.collapse_row(2);
    browser.select_row(2);
    browser.focus(Zone::Tree);
    browser.down();
    assert_eq!(labels(&browser)[3], "zoo");
    assert!(matches!(browser.scope(), Scope::Folder(id) if id != apps));
    browser.up();
    assert_eq!(browser.scope(), Scope::Folder(apps));
}
