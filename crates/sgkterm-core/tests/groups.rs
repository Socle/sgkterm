// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening at once every server of a folder or of a tag. Every name here is
//! invented.

use sgkterm_core::{
    arrangement::Arrangement,
    dialog::{Dialog, Role},
    i18n::{Language, Text},
    inventory::{Catalog, FolderId, Group, Inventory, NewServer, Organisation},
    openings::{GroupOpening, group_opening},
    terminal::TerminalSize,
};

struct World {
    organisation: Organisation,
}

impl World {
    fn new() -> Self {
        Self {
            organisation: Organisation::default(),
        }
    }

    fn folder(&mut self, parent: FolderId, name: &str) -> FolderId {
        self.organisation.add_folder(parent, name).unwrap()
    }

    fn server(&mut self, name: &str, folder: FolderId, tags: &[&str]) {
        self.organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                tags: tags.iter().map(|&tag| tag.to_owned()).collect(),
                ..NewServer::default()
            })
            .unwrap();
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&Inventory::default(), &self.organisation)
    }
}

#[test]
fn a_folder_gathers_what_it_holds_and_what_its_folders_hold() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    let inner = world.folder(web, "inner");
    world.server("second", web, &[]);
    world.server("first", inner, &[]);
    world.server("apart", FolderId::ROOT, &[]);
    let catalog = world.catalog();
    // By name, as they are designated.
    assert_eq!(catalog.members(&Group::Folder(web)), ["first", "second"]);
    assert_eq!(catalog.members(&Group::Folder(inner)), ["first"]);
    // A server whose name another shares is told by its folder.
    world.server("first", web, &[]);
    let members = world.catalog().members(&Group::Folder(web));
    assert_eq!(members, ["web/first", "web/inner/first", "second"]);
}

#[test]
fn a_tag_gathers_the_servers_carrying_it_however_it_is_written() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    world.server("own", FolderId::ROOT, &["Prod"]);
    world.server("inherited", web, &[]);
    world.server("neither", FolderId::ROOT, &["production"]);
    world
        .organisation
        .set_folder_tags(web, &["prod".to_owned()])
        .unwrap();
    let members = world.catalog().members(&Group::Tag("PROD".to_owned()));
    assert_eq!(members, ["inherited", "own"]);
}

#[test]
fn the_groups_are_the_folders_and_tags_that_hold_servers() {
    let mut world = World::new();
    let web = world.folder(FolderId::ROOT, "web");
    let inner = world.folder(web, "inner");
    world.folder(FolderId::ROOT, "empty");
    world.server("a", inner, &["Blue", "blue"]);
    world.server("b", web, &["blue"]);
    let groups = world.catalog().groups();
    let said: Vec<_> = groups
        .iter()
        .map(|(group, name, count)| (group.clone(), name.as_str(), *count))
        .collect();
    assert_eq!(
        said,
        [
            (Group::Folder(web), "web", 2),
            (Group::Folder(inner), "web/inner", 1),
            (Group::Tag("Blue".to_owned()), "Blue", 2),
        ]
    );
}

#[test]
fn many_servers_spread_over_tabs_that_the_window_holds() {
    let wide = TerminalSize::new(400, 100);
    assert_eq!(Arrangement::<()>::per_tab(5, wide), 5);
    assert_eq!(Arrangement::<()>::per_tab(40, wide), 16);
    // A small window takes fewer in each, and always one.
    let small = TerminalSize::new(45, 11);
    let each = Arrangement::<()>::per_tab(40, small);
    assert!((1..16).contains(&each), "{each}");
    assert!(Arrangement::<()>::grid_fits(each, small));
    assert_eq!(Arrangement::<()>::per_tab(40, TerminalSize::new(10, 2)), 1);
}

#[test]
fn several_servers_are_asked_about_and_too_many_refused() {
    for (count, opening) in [
        (0, GroupOpening::Nothing),
        (1, GroupOpening::AtOnce),
        (2, GroupOpening::Asked),
        (64, GroupOpening::Asked),
        (65, GroupOpening::TooMany),
    ] {
        assert_eq!(group_opening(count), opening, "{count}");
    }
}

#[test]
fn the_question_offers_to_group_the_servers_or_not() {
    for language in Language::ALL {
        let dialog = Dialog::open_group(language, Some("web"), 24, 2);
        assert!(dialog.title.contains("web"));
        let said = dialog.body.join(" ");
        assert!(said.contains("24") && said.contains('2'), "{said}");
        let roles: Vec<Role> = dialog.buttons.iter().map(|b| b.role).collect();
        assert_eq!(roles, [Role::Accept, Role::Apart, Role::Cancel]);
        let labels: Vec<&str> = dialog.buttons.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                language.text(Text::InPanes),
                language.text(Text::TabEach),
                language.text(Text::Cancel)
            ]
        );
        // Servers chosen one by one have no name in common.
        let chosen = Dialog::open_group(language, None, 3, 1);
        assert!(chosen.title.contains('3'), "{}", chosen.title);
    }
}

#[test]
fn a_stray_return_does_not_open_many_servers() {
    let focused = |servers| {
        let mut dialog = Dialog::open_group(Language::English, None, servers, 1);
        dialog.submit()
    };
    // A few open in panes, as asked for.
    assert_eq!(focused(8), Some(Role::Accept));
    assert_eq!(focused(9), Some(Role::Cancel));
}
