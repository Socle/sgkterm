// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening a server with an identity: what a destination remembers, the
//! warning an identity gives, the buttons and the palette. Every name is
//! invented.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState, Zone},
    dialog::{Dialog, Role},
    i18n::Language,
    inventory::{
        AlertColour, AlertLabel, Catalog, FolderId, Identity, Inventory, NewServer, Organisation,
        ServerSettings,
    },
    menu::TerminalPlace,
    origin::Origin,
    palette::{Palette, Sources, Target},
    recent::{self, Destination},
    shortcuts::{Shortcuts, System},
    ssh::{Defaults, Delegation, SshConfig, destination, destination_as},
    themes,
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

struct World {
    home: tempfile::TempDir,
    inventory: Inventory,
    organisation: Organisation,
}

impl World {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        Self {
            home,
            inventory: Inventory::default(),
            organisation: Organisation::default(),
        }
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
            directory_user: None,
            catalog: self.catalog(),
        }
    }

    fn server(&mut self, name: &str, settings: ServerSettings) {
        self.organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                settings,
                ..NewServer::default()
            })
            .unwrap();
    }

    fn identities(&mut self) {
        for (name, user) in [("alice", "alice"), ("rescue", "root")] {
            self.organisation
                .add_identity(Identity {
                    name: name.to_owned(),
                    user: Some(user.to_owned()),
                    ..Identity::default()
                })
                .unwrap();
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

    fn palette(&self) -> Palette {
        let catalog = self.catalog();
        Palette::new(
            Language::English,
            &Sources {
                shortcuts: &Shortcuts::new(System::Mac),
                place: TerminalPlace::default(),
                catalog: &catalog,
                workspaces: &[],
                snippets: &[],
                tunnels: &[],
                themes: &themes::builtin(),
                updates: None,
            },
        )
    }
}

fn default_is(name: &str) -> ServerSettings {
    ServerSettings {
        identity: Some(name.to_owned()),
        ..ServerSettings::default()
    }
}

fn search(browser: &mut Browser, text: &str) {
    browser.focus(Zone::Search);
    let field = browser.search_mut().unwrap();
    field.select_all();
    field.insert(text);
    browser.searched();
}

#[test]
fn a_destination_remembers_its_identity_and_old_files_still_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sgkterm/recent.toml");
    // A file written before identities existed.
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        &file,
        "[[destination]]\nserver = \"web\"\njumps = \"\"\nkey = \"\"\n",
    )
    .unwrap();
    let old = recent::load(&file);
    assert_eq!(old, [Destination::new("web", "", "")]);
    assert_eq!(old[0].identity, None);
    // With none, nothing is written for it.
    recent::record(&file, Destination::new("db", "", "")).unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("identity"));
}

#[test]
fn what_is_recent_never_remembers_an_identity() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sgkterm/recent.toml");
    let chosen = Destination::new("web", "", "").with_identity("rescue");
    assert_eq!(chosen.identity.as_deref(), Some("rescue"));
    recent::record(&file, chosen).unwrap();
    assert_eq!(recent::load(&file), [Destination::new("web", "", "")]);
}

#[test]
fn a_session_reopens_with_the_identity_it_was_opened_with() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let typed = Destination::new("web", "", "").with_identity("rescue");
    let origin = Origin::Remote {
        typed,
        server: None,
    };
    let again = origin.destination(&world.catalog()).unwrap().unwrap();
    assert_eq!(again.identity.as_deref(), Some("rescue"));
}

#[test]
fn an_identity_colours_the_warning_of_its_session() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(Identity {
            name: "rescue".to_owned(),
            user: Some("root".to_owned()),
            colour: Some(AlertColour::Red),
            ..Identity::default()
        })
        .unwrap();
    world
        .organisation
        .add_identity(Identity {
            name: "quiet".to_owned(),
            colour: Some(AlertColour::Off),
            ..Identity::default()
        })
        .unwrap();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    world
        .organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                colour: Some(AlertColour::Blue),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    world
        .organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder,
            ..NewServer::default()
        })
        .unwrap();
    let defaults = world.defaults();
    // Without identity: the colour of the folder.
    let plain = destination("web", "", "", &defaults)
        .unwrap()
        .alert
        .unwrap();
    assert_eq!(plain.colour, AlertColour::Blue);
    // With one: its own colour, saying which identity gives it.
    let red = destination_as("web", "", "", Some("rescue"), &defaults)
        .unwrap()
        .alert
        .unwrap();
    assert_eq!(
        (red.colour, red.label),
        (AlertColour::Red, AlertLabel::Identity("rescue".to_owned()))
    );
    // Off takes the warning away, as it does for a folder.
    let none = destination_as("web", "", "", Some("quiet"), &defaults).unwrap();
    assert_eq!(none.alert, None);
}

#[test]
fn the_button_is_always_there_for_the_chosen_server() {
    let mut world = World::new();
    world.identities();
    world.server("plain", ServerSettings::default());
    world.server(
        "alone",
        ServerSettings {
            identity: Some("alice".to_owned()),
            ..ServerSettings::default()
        },
    );
    let mut browser = world.browser();
    for name in ["plain", "alone"] {
        search(&mut browser, name);
        assert!(
            browser
                .buttons
                .iter()
                .any(|b| b.action == BrowserAction::OpenAs),
            "{name}"
        );
    }
    // Without a server chosen, there is nothing to open.
    let bare = World::new();
    assert!(
        !bare
            .browser()
            .buttons
            .iter()
            .any(|b| b.action == BrowserAction::OpenAs)
    );
}

#[test]
fn the_form_offers_each_identity_and_says_which_is_chosen() {
    let mut world = World::new();
    world.identities();
    world.server("web", default_is("alice"));
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut form = browser
        .form(BrowserAction::OpenAs, Language::English, &world.defaults())
        .unwrap();
    let choice = &form.choices[0];
    assert_eq!(
        choice.options,
        ["Usual settings (local)", "alice", "rescue"]
    );
    assert_eq!(choice.chosen_text(), "alice");
    assert_eq!(
        form.opening_as(),
        Some((vec!["web".to_owned()], "alice".to_owned()))
    );
    form.cycle_choice(0, true);
    assert_eq!(
        form.opening_as(),
        Some((vec!["web".to_owned()], "rescue".to_owned()))
    );
    let roles: Vec<Role> = form.buttons.iter().map(|b| b.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Cancel]);
    // Applying it changes nothing in the organisation.
    let before = world.organisation.clone();
    let catalog = world.catalog();
    assert!(form.apply(Language::English, &catalog, &mut world.organisation));
    assert_eq!(world.organisation, before);
    let plain: &Dialog = &form;
    assert!(plain.opening_as().is_some());
}

#[test]
fn the_palette_offers_each_identity_apart_from_the_default() {
    let mut world = World::new();
    world.identities();
    world.server("web", default_is("alice"));
    let mut palette = world.palette();
    palette.field.insert("rescue");
    palette.searched();
    let found: Vec<Target> = palette.shown().cloned().collect();
    assert_eq!(
        found,
        [Target::ServerAs {
            server: "web".to_owned(),
            identity: "rescue".to_owned()
        }]
    );
    // The address finds a server under each identity, not only as itself.
    let mut palette = world.palette();
    palette.field.insert("web.example.test rescue");
    palette.searched();
    let found: Vec<Target> = palette.shown().cloned().collect();
    assert_eq!(
        found,
        [Target::ServerAs {
            server: "web".to_owned(),
            identity: "rescue".to_owned()
        }]
    );
    // The default one opens with the server itself.
    let mut palette = world.palette();
    palette.field.insert("web");
    palette.searched();
    let found: Vec<Target> = palette.shown().cloned().collect();
    assert!(found.contains(&Target::Server("web".to_owned())));
    assert!(
        !found.iter().any(
            |target| matches!(target, Target::ServerAs { identity, .. } if identity == "alice")
        )
    );
}

#[test]
fn without_identity_the_palette_is_what_it_was() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let palette = world.palette();
    assert!(
        !palette
            .shown()
            .any(|target| matches!(target, Target::ServerAs { .. }))
    );
}

#[test]
fn several_servers_are_opened_with_an_identity_they_all_have() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    world
        .organisation
        .add_folder_identity(
            folder,
            Identity {
                name: "ops".to_owned(),
                user: Some("ops".to_owned()),
                ..Identity::default()
            },
        )
        .unwrap();
    for (name, folder) in [
        ("prod-a", folder),
        ("prod-b", folder),
        ("other", FolderId::ROOT),
    ] {
        world
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                ..NewServer::default()
            })
            .unwrap();
    }
    let has_button = |browser: &Browser| {
        browser
            .buttons
            .iter()
            .any(|b| b.action == BrowserAction::OpenAs)
    };
    // Both are in the folder that defines the identity.
    let mut browser = world.browser();
    search(&mut browser, "prod");
    browser.mark_all();
    assert!(has_button(&browser));
    let form = browser
        .form(BrowserAction::OpenAs, Language::English, &world.defaults())
        .unwrap();
    assert_eq!(form.choices[0].options, ["Usual settings", "ops"]);
    // Chosen first: what the servers do without an identity.
    assert_eq!(
        form.opening_as(),
        Some((
            vec!["prod-a".to_owned(), "prod-b".to_owned()],
            String::new()
        ))
    );
    let mut form = form;
    form.cycle_choice(0, true);
    assert_eq!(
        form.opening_as(),
        Some((
            vec!["prod-a".to_owned(), "prod-b".to_owned()],
            "ops".to_owned()
        ))
    );
    // One of them, apart from that folder, has none in common with the others.
    search(&mut browser, "o");
    browser.mark_all();
    assert!(!has_button(&browser));
}

fn many(world: &mut World, count: usize) {
    for number in 0..count {
        world
            .organisation
            .add_identity(Identity {
                name: format!("id{number:02}"),
                user: Some(format!("user{number}")),
                ..Identity::default()
            })
            .unwrap();
    }
}

#[test]
fn connect_with_lists_a_few_identities_in_a_menu() {
    let mut world = World::new();
    world.identities();
    world.server("web", default_is("alice"));
    let mut browser = world.browser();
    search(&mut browser, "web");
    let menu = browser.open_as_menu().expect("a menu");
    let said: Vec<(&str, &str)> = menu
        .iter()
        .map(|item| (item.label.as_str(), item.identity.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("Usual settings (local)", ""),
            ("alice", "alice"),
            ("rescue", "rescue")
        ]
    );
    assert_eq!(browser.open_as_servers(), ["web"]);
}

#[test]
fn connect_with_leaves_the_window_when_there_are_none_or_too_many() {
    // None: the window leads to making one.
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    assert_eq!(browser.open_as_menu(), None);
    // Ten fit a menu, eleven do not.
    let mut world = World::new();
    many(&mut world, 10);
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    assert_eq!(browser.open_as_menu().unwrap().len(), 11);
    let mut world = World::new();
    many(&mut world, 11);
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    assert_eq!(browser.open_as_menu(), None);
}

#[test]
fn a_long_list_in_the_window_is_narrowed_by_a_search() {
    let mut world = World::new();
    many(&mut world, 12);
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut form = browser
        .form(BrowserAction::OpenAs, Language::English, &world.defaults())
        .unwrap();
    let rank = form
        .fields
        .iter()
        .position(|field| field.label == "Search")
        .expect("a search");
    assert_eq!(form.choices[0].options.len(), 13);
    form.focus(sgkterm_core::dialog::Target::Field(rank));
    form.field_mut().unwrap().insert("id1");
    form.edited();
    // The usual settings stay; id10 to id11 answer, the first is chosen.
    assert_eq!(
        form.choices[0].options[1..],
        ["id10".to_owned(), "id11".to_owned()]
    );
    assert_eq!(
        form.opening_as(),
        Some((vec!["web".to_owned()], "id10".to_owned()))
    );
    // Nothing answers: only the usual settings are left.
    form.field_mut().unwrap().insert("zzz");
    form.edited();
    assert_eq!(form.choices[0].options.len(), 1);
    assert_eq!(
        form.opening_as(),
        Some((vec!["web".to_owned()], String::new()))
    );
    // A short list has no search.
    let mut small = World::new();
    small.identities();
    small.server("web", ServerSettings::default());
    let mut browser = small.browser();
    search(&mut browser, "web");
    let form = browser
        .form(BrowserAction::OpenAs, Language::English, &small.defaults())
        .unwrap();
    assert!(form.fields.iter().all(|field| field.label != "Search"));
}
