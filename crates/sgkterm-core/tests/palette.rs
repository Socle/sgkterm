// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command palette: what it lists, how it is searched and what each line
//! stands for. Every name here is invented.

use sgkterm_core::{
    arrangement::Shape,
    i18n::{Language, Text},
    inventory::{Catalog, FolderId, Group, Inventory, NewServer, Organisation},
    menu::{Command, TerminalPlace},
    origin::Origin,
    palette::{Palette, SHOWN, Sources, Target},
    recent::Destination,
    shortcuts::{Shortcuts, System},
    snippets::{NewSnippet, Snippets},
    ssh::Forward,
    themes::{self, NamedTheme},
    tunnel_list::{Offered, offered},
    tunnels::{NewTunnel, TunnelKey, Tunnels},
    workspaces::Workspaces,
};

/// Everything the palette is drawn from.
struct World {
    organisation: Organisation,
    workspaces: Workspaces,
    snippets: Snippets,
    tunnels: Tunnels,
    themes: Vec<NamedTheme>,
    place: TerminalPlace,
    updates: Option<bool>,
}

impl World {
    fn new() -> Self {
        Self {
            organisation: Organisation::default(),
            workspaces: Workspaces::default(),
            snippets: Snippets::default(),
            tunnels: Tunnels::default(),
            themes: themes::builtin(),
            place: TerminalPlace::default(),
            updates: Some(true),
        }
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

    fn workspace(&mut self, name: &str) {
        self.workspaces
            .keep(name, vec![Shape::Pane(Origin::Local)])
            .unwrap();
    }

    fn snippet(&mut self, name: &str, folder: &str, text: &str) -> u64 {
        self.snippets
            .add(NewSnippet {
                name: name.to_owned(),
                folder: folder.to_owned(),
                text: text.to_owned(),
                ..NewSnippet::default()
            })
            .unwrap()
    }

    fn tunnel(&mut self, name: &str, through: &str) -> TunnelKey {
        let id = self
            .tunnels
            .add(NewTunnel {
                name: name.to_owned(),
                origin: Origin::Remote {
                    typed: Destination::new(through, "", ""),
                    server: None,
                },
                forward: Forward::Dynamic { port: 1080 },
            })
            .unwrap();
        TunnelKey::Saved(id)
    }

    fn palette_in(&self, language: Language) -> Palette {
        let catalog = Catalog::new(&Inventory::default(), &self.organisation);
        let tunnels: Vec<Offered> = offered(&self.tunnels, &Default::default());
        Palette::new(
            language,
            &Sources {
                shortcuts: &Shortcuts::new(System::Mac),
                place: self.place,
                catalog: &catalog,
                workspaces: self.workspaces.all(),
                snippets: self.snippets.all(),
                tunnels: &tunnels,
                themes: &self.themes,
                updates: self.updates,
            },
        )
    }

    fn palette(&self) -> Palette {
        self.palette_in(Language::English)
    }
}

fn search(palette: &mut Palette, text: &str) {
    palette.field.select_all();
    palette.field.backspace();
    palette.field.insert(text);
    palette.searched();
}

fn found(palette: &Palette) -> Vec<Target> {
    palette.shown().cloned().collect()
}

/// The lines that are not commands.
fn things(palette: &Palette) -> Vec<Target> {
    found(palette)
        .into_iter()
        .filter(|target| !matches!(target, Target::Command(_)))
        .collect()
}

fn commands(palette: &Palette) -> Vec<Command> {
    palette
        .shown()
        .filter_map(|target| match target {
            Target::Command(command) => Some(*command),
            _ => None,
        })
        .collect()
}

#[test]
fn it_has_a_shortcut_on_each_system() {
    for (system, chord) in [(System::Mac, "cmd-k"), (System::Linux, "ctrl-shift-p")] {
        let chords: Vec<String> = Shortcuts::new(system)
            .of(Command::Palette)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(chords, [chord]);
    }
}

#[test]
fn it_lists_the_commands_then_each_kind_in_turn() {
    let mut world = World::new();
    world.themes.truncate(1);
    world.server("db", FolderId::ROOT, &[]);
    world.workspace("morning");
    let snippet = world.snippet("disk usage", "", "df -h");
    let tunnel = world.tunnel("proxy", "gate");
    let palette = world.palette();
    let lines = found(&palette);
    let first_thing = lines
        .iter()
        .position(|target| !matches!(target, Target::Command(_)))
        .unwrap();
    assert!(first_thing > 20, "{lines:?}");
    assert_eq!(
        lines[first_thing..],
        [
            Target::Server("db".to_owned()),
            Target::Workspace("morning".to_owned()),
            Target::Snippet(snippet),
            Target::Tunnel(tunnel),
            Target::Theme(world.themes[0].name.clone()),
        ]
    );
    assert_eq!(palette.selected(), Some(0));
}

#[test]
fn every_command_that_applies_is_offered() {
    let mut world = World::new();
    world.place = TerminalPlace {
        selection: true,
        shared: true,
        remote: true,
        ready: true,
        synchronized: Some(true),
        ended: true,
        ..TerminalPlace::default()
    };
    let all: Vec<Command> = Command::ALL
        .into_iter()
        // The palette itself, and what only a text being written has.
        .filter(|command| !matches!(command, Command::Palette | Command::Cut))
        .collect();
    // The files are those of one server: a shared tab does not offer them.
    let shared: Vec<Command> = all
        .iter()
        .copied()
        .filter(|&command| command != Command::ShowFiles)
        .collect();
    assert_eq!(commands(&world.palette()), shared);

    world.place = TerminalPlace::default();
    let offered = commands(&world.palette());
    let without = [
        Command::Copy,
        Command::PaneToTab,
        Command::Reconnect,
        Command::Diagnose,
        Command::Summary,
        Command::BalancePanes,
        Command::TogglePane,
    ];
    for absent in without {
        assert!(!offered.contains(&absent), "{absent:?}");
    }
    assert_eq!(offered.len(), all.len() - without.len());
}

#[test]
fn the_files_are_not_listed_for_a_tab_of_several_panes() {
    let mut world = World::new();
    assert!(commands(&world.palette()).contains(&Command::ShowFiles));
    world.place.shared = true;
    assert!(!commands(&world.palette()).contains(&Command::ShowFiles));
}

#[test]
fn a_command_shows_its_shortcut() {
    let mut palette = World::new().palette();
    search(&mut palette, "new tab");
    let row = &palette.rows()[0];
    assert_eq!(
        (row.title.as_str(), row.detail.as_str()),
        (Language::English.text(Text::NewTab), "⌘T")
    );
}

#[test]
fn every_word_typed_must_be_found_in_the_line() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "Production")
        .unwrap();
    world.server("db-primary", folder, &["postgres"]);
    world.server("db-spare", FolderId::ROOT, &["postgres"]);
    let mut palette = world.palette();
    // The folder, a tag, the address and the case do not matter.
    for typed in ["prod postgres", "PRIMARY.example", "postgres Prod db"] {
        search(&mut palette, typed);
        assert_eq!(
            things(&palette),
            [Target::Server("db-primary".to_owned())],
            "{typed}"
        );
    }
    search(&mut palette, "prod mysql");
    assert!(found(&palette).is_empty());
    assert_eq!(palette.chosen(), None);
    assert_eq!(palette.selected(), None);
    assert!(palette.rows().is_empty());
}

#[test]
fn the_kind_of_a_line_may_be_typed() {
    let mut world = World::new();
    world.themes.clear();
    let snippet = world.snippet("disk", "admin", "df -h");
    world.server("disk-host", FolderId::ROOT, &[]);
    for (language, typed) in [
        (Language::English, "snippet disk"),
        (Language::French, "snippet disk"),
        (Language::Spanish, "fragmento admin"),
    ] {
        let mut palette = world.palette_in(language);
        search(&mut palette, typed);
        assert_eq!(found(&palette), [Target::Snippet(snippet)], "{typed}");
    }
}

#[test]
fn the_text_of_a_snippet_is_not_searched() {
    let mut world = World::new();
    world.snippet("disk", "", "journalctl --vacuum");
    let mut palette = world.palette();
    search(&mut palette, "vacuum");
    assert!(things(&palette).is_empty());
}

#[test]
fn the_closest_lines_come_first() {
    let mut world = World::new();
    world.themes.clear();
    world.server("oldbackup", FolderId::ROOT, &[]);
    world.workspace("nightly backup");
    let snippet = world.snippet("backup now", "", "true");
    let tunnel = world.tunnel("copies", "backup-gate");
    let mut palette = world.palette();
    search(&mut palette, "backup");
    assert_eq!(
        found(&palette),
        [
            // The name starts with what is typed.
            Target::Snippet(snippet),
            // A word of the name does.
            Target::Workspace("nightly backup".to_owned()),
            // The name holds it.
            Target::Server("oldbackup".to_owned()),
            // Only what is said of it does.
            Target::Tunnel(tunnel),
        ]
    );
}

#[test]
fn the_choice_walks_the_lines_and_starts_over_with_a_search() {
    let mut world = World::new();
    world.themes.clear();
    world.server("web-a", FolderId::ROOT, &[]);
    world.server("web-b", FolderId::ROOT, &[]);
    let mut palette = world.palette();
    search(&mut palette, "web-");
    let (a, b) = (
        Target::Server("web-a".to_owned()),
        Target::Server("web-b".to_owned()),
    );
    assert_eq!(palette.chosen(), Some(&a));
    palette.next();
    assert_eq!(palette.chosen(), Some(&b));
    palette.next();
    assert_eq!(palette.chosen(), Some(&a));
    palette.previous();
    assert_eq!(palette.chosen(), Some(&b));
    palette.select(7);
    assert_eq!(palette.chosen(), Some(&b));
    palette.select(0);
    assert_eq!(palette.chosen(), Some(&a));
    palette.next();
    search(&mut palette, "web");
    assert_eq!(palette.selected(), Some(0));
}

#[test]
fn a_long_list_says_how_much_it_leaves_out() {
    let mut world = World::new();
    world.themes.clear();
    for rank in 0..SHOWN + 7 {
        world.server(&format!("node{rank:03}"), FolderId::ROOT, &[]);
    }
    let mut palette = world.palette();
    search(&mut palette, "node");
    assert_eq!(palette.rows().len(), SHOWN);
    let left = palette.left_out(Language::English).unwrap();
    assert!(left.contains('7'), "{left}");
    search(&mut palette, "node00");
    assert_eq!(palette.left_out(Language::English), None);
}

#[test]
fn updates_are_offered_by_a_build_that_updates_and_say_if_searched() {
    let mut world = World::new();
    let updating = [Command::CheckForUpdates, Command::AutomaticUpdates];
    for (state, mark) in [(true, "✓"), (false, "")] {
        world.updates = Some(state);
        let mut palette = world.palette();
        search(&mut palette, "automatically");
        assert_eq!(commands(&palette), [Command::AutomaticUpdates]);
        assert_eq!(palette.rows()[0].detail, mark);
    }
    world.updates = None;
    let offered = commands(&world.palette());
    for absent in updating {
        assert!(!offered.contains(&absent), "{absent:?}");
    }
}

#[test]
fn a_folder_or_a_tag_is_opened_whole_from_the_palette() {
    let mut world = World::new();
    let web = world
        .organisation
        .add_folder(FolderId::ROOT, "web")
        .unwrap();
    world.server("a", web, &["prod"]);
    world.server("b", web, &[]);
    world.server("c", FolderId::ROOT, &["prod"]);
    let found = |language, typed: &str| {
        let mut palette = world.palette_in(language);
        palette.field.insert(typed);
        palette.searched();
        let first = palette.chosen().cloned();
        (first, palette.rows().into_iter().next())
    };
    // Their names come before the servers that merely lie in them.
    let (target, row) = found(Language::English, "web");
    assert_eq!(target, Some(Target::Group(Group::Folder(web))));
    let row = row.unwrap();
    assert_eq!(row.title, "Open all: web");
    assert_eq!(row.detail, "Folder · 2 servers");
    let (target, row) = found(Language::English, "prod");
    assert_eq!(target, Some(Target::Group(Group::Tag("prod".to_owned()))));
    assert_eq!(row.unwrap().detail, "Tag · 2 servers");
    // What opens them all is found by what it does too.
    let (target, _) = found(Language::French, "tout web");
    assert_eq!(target, Some(Target::Group(Group::Folder(web))));
}
