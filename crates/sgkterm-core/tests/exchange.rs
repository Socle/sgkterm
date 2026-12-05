// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What is written for someone else, or to be kept, and what is read of it.

use std::collections::BTreeSet;

use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Language,
    inventory::{
        Bundle, Criterion, DirectoryServers, FolderId, Import, Jump, NewServer, Organisation,
        Selection, ServerId, ServerSettings,
    },
    snippets::{NewSnippet, Snippets},
};

fn server(name: &str, folder: FolderId, settings: ServerSettings) -> NewServer {
    NewServer {
        name: name.to_owned(),
        address: format!("{name}.sgkterm.test"),
        link: None,
        folder,
        tags: vec!["blue".to_owned()],
        settings,
    }
}

struct World {
    organisation: Organisation,
    snippets: Snippets,
    lab: FolderId,
    web: FolderId,
    other: FolderId,
}

fn world() -> World {
    let mut organisation = Organisation::default();
    let lab = organisation.add_folder(FolderId::ROOT, "lab").unwrap();
    let web = organisation.add_folder(lab, "web").unwrap();
    let other = organisation.add_folder(FolderId::ROOT, "other").unwrap();
    let gate = organisation
        .add_server(server("gate", other, ServerSettings::default()))
        .unwrap();
    let settings = ServerSettings {
        user: Some("alice".to_owned()),
        port: Some(2222),
        script: Some("cd /srv".to_owned()),
        jumps: Some(vec![Jump::Server {
            server: ServerId::Manual(gate),
            user: None,
            port: None,
        }]),
        ..ServerSettings::default()
    };
    organisation
        .add_server(server("alpha", web, settings))
        .unwrap();
    organisation
        .place(&[ServerId::Discovered("db.sgkterm.test".to_owned())], web)
        .unwrap();
    organisation
        .add_rule(Criterion::Name("web*".to_owned()), web)
        .unwrap();
    organisation
        .add_rule(Criterion::Name("old*".to_owned()), other)
        .unwrap();
    let mut snippets = Snippets::default();
    for (name, folder) in [("logs", "admin"), ("mine", "personal")] {
        snippets
            .add(NewSnippet {
                name: name.to_owned(),
                folder: folder.to_owned(),
                tags: vec!["t".to_owned()],
                text: "uptime".to_owned(),
            })
            .unwrap();
    }
    World {
        organisation,
        snippets,
        lab,
        web,
        other,
    }
}

fn selection(world: &World) -> Selection {
    Selection {
        places: BTreeSet::from([world.web]),
        snippets: BTreeSet::from(["admin".to_owned()]),
        ..Selection::everything(&world.organisation, &world.snippets)
    }
}

fn exported(world: &World, selection: &Selection) -> Bundle {
    let text = Bundle::of(&world.organisation, &world.snippets, selection)
        .write()
        .unwrap();
    Bundle::parse(&text).unwrap().unwrap()
}

fn names(organisation: &Organisation) -> Vec<&str> {
    organisation
        .servers()
        .map(|server| server.name.as_str())
        .collect()
}

#[test]
fn only_what_is_chosen_is_written_with_the_way_to_it() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    let held = &bundle.organisation;
    assert_eq!(names(held), ["alpha"]);
    assert!(held.folder(world.lab).is_some());
    assert!(held.folder(world.other).is_none());
    // A rule goes only with its folder.
    assert_eq!(held.rules().len(), 1);
    // A jump host left out stays as an address.
    let alpha = held.servers().next().unwrap();
    assert_eq!(
        alpha.settings.jumps,
        Some(vec![Jump::Written("gate.sgkterm.test".to_owned())])
    );
    assert_eq!(bundle.snippets.all().len(), 1);
}

#[test]
fn accounts_commands_tags_and_rules_can_be_left_out() {
    let world = world();
    let bundle = exported(
        &world,
        &Selection {
            tags: false,
            accounts: false,
            commands: false,
            rules: false,
            directory: false,
            snippet_tags: false,
            ..selection(&world)
        },
    );
    let alpha = bundle.organisation.servers().next().unwrap();
    assert_eq!(alpha.settings.user, None);
    assert_eq!(alpha.settings.script, None);
    assert_eq!(alpha.settings.port, Some(2222));
    assert!(alpha.tags.is_empty());
    assert!(bundle.organisation.rules().is_empty());
    assert_eq!(bundle.organisation.notes().count(), 0);
    assert!(bundle.snippets.all()[0].tags.is_empty());
}

#[test]
fn another_file_is_not_taken_for_one() {
    assert!(Bundle::parse("name,address\na,b\n").unwrap().is_none());
    assert!(Bundle::parse("Host web\n  User alice\n").unwrap().is_none());
    assert!(Bundle::parse("format = \"sgkterm-export\"\nversion = 99\n").is_err());
}

/// What runs commands or changes the way to a server is not taken unless said.
#[test]
fn what_runs_or_redirects_is_imported_only_when_said() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    assert!(!bundle.risks("Unsorted").is_empty());
    let mut organisation = Organisation::default();
    let mut snippets = Snippets::default();
    let import = Import::everything(&bundle);
    let done = bundle
        .merge(&import, &BTreeSet::new(), &mut organisation, &mut snippets)
        .unwrap();
    assert_eq!(done.changed, 0);
    let alpha = organisation.servers().next().unwrap();
    assert_eq!(alpha.settings.user.as_deref(), Some("alice"));
    assert_eq!(alpha.settings.script, None);
    assert_eq!(alpha.settings.jumps, None);
    assert_eq!(organisation.path(alpha.folder), "lab/web");
    assert_eq!(organisation.rules().len(), 1);
    assert_eq!(snippets.all().len(), 1);
    // The server of the directory is not one of this directory.
    assert_eq!(organisation.notes().count(), 0);

    let mut all = Organisation::default();
    let import = Import {
        risky: true,
        ..import
    };
    bundle
        .merge(
            &import,
            &BTreeSet::new(),
            &mut all,
            &mut Snippets::default(),
        )
        .unwrap();
    let alpha = all.servers().next().unwrap();
    assert_eq!(alpha.settings.script.as_deref(), Some("cd /srv"));
    assert!(alpha.settings.jumps.is_some());
}

#[test]
fn what_is_already_there_is_kept_unless_it_is_to_be_replaced() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    let mut organisation = world.organisation.clone();
    let mut snippets = world.snippets.clone();
    let id = organisation
        .servers()
        .find(|s| s.name == "alpha")
        .unwrap()
        .id;
    let mine = ServerSettings {
        port: Some(22),
        script: Some("mine".to_owned()),
        ..ServerSettings::default()
    };
    organisation
        .update_server(id, server("alpha", world.web, mine))
        .unwrap();
    let before = organisation.clone();
    let import = Import::everything(&bundle);
    let done = bundle
        .merge(&import, &BTreeSet::new(), &mut organisation, &mut snippets)
        .unwrap();
    assert_eq!((done.added, done.changed), (0, 0));
    assert_eq!(organisation, before);

    let import = Import {
        replace: true,
        ..import
    };
    bundle
        .merge(&import, &BTreeSet::new(), &mut organisation, &mut snippets)
        .unwrap();
    let alpha = organisation.server(id).unwrap();
    assert_eq!(alpha.settings.port, Some(2222));
    // Mine stays where the file is not trusted.
    assert_eq!(alpha.settings.script.as_deref(), Some("mine"));
}

#[test]
fn the_servers_of_the_directory_are_applied_added_or_left() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    let known = BTreeSet::from(["db.sgkterm.test".to_owned()]);
    let db = ServerId::Discovered("db.sgkterm.test".to_owned());
    let run = |directory, known: &BTreeSet<String>| {
        let mut organisation = Organisation::default();
        let import = Import {
            directory,
            manual: false,
            ..Import::everything(&bundle)
        };
        bundle
            .merge(&import, known, &mut organisation, &mut Snippets::default())
            .unwrap();
        organisation
    };
    let applied = run(DirectoryServers::Apply, &known);
    assert_eq!(applied.path(applied.folder_of(&db)), "lab/web");
    let added = run(DirectoryServers::Add, &BTreeSet::new());
    assert_eq!(names(&added), ["db.sgkterm.test"]);
    assert_eq!(run(DirectoryServers::Ignore, &known).notes().count(), 0);
}

#[test]
fn it_goes_under_the_folder_chosen() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    let mut organisation = Organisation::default();
    let into = organisation.add_folder(FolderId::ROOT, "from bob").unwrap();
    let import = Import {
        into,
        ..Import::everything(&bundle)
    };
    bundle
        .merge(
            &import,
            &BTreeSet::new(),
            &mut organisation,
            &mut Snippets::default(),
        )
        .unwrap();
    let alpha = organisation.servers().next().unwrap();
    assert_eq!(organisation.path(alpha.folder), "from bob/lab/web");
}

fn rank(dialog: &Dialog, label: &str) -> usize {
    dialog
        .toggles
        .iter()
        .position(|toggle| toggle.label == label)
        .unwrap_or_else(|| panic!("no box {label}"))
}

/// Unticking a folder unticks what it holds; accounts, commands and views are
/// not written unless asked.
#[test]
fn the_boxes_of_an_export_say_what_is_written() {
    let world = world();
    let mut dialog = Dialog::export(Language::English, &world.organisation, &world.snippets);
    let chosen = dialog.selection();
    assert!(chosen.places.contains(&world.web) && chosen.manual && chosen.rules);
    assert!(!chosen.accounts && !chosen.commands && !chosen.views);
    dialog.toggle_option(rank(&dialog, "lab"));
    let chosen = dialog.selection();
    assert!(!chosen.places.contains(&world.lab) && !chosen.places.contains(&world.web));
    assert!(chosen.places.contains(&world.other));
    dialog.toggle_option(rank(&dialog, "All"));
    assert!(!dialog.selection().places.contains(&world.other));
}

#[test]
fn an_import_asks_before_taking_what_runs_and_says_what_it_would_do() {
    let world = world();
    let bundle = exported(&world, &selection(&world));
    let mut dialog = Dialog::import_choice(
        Language::English,
        "team.sgkterm",
        bundle,
        FolderId::ROOT,
        BTreeSet::new(),
        &Organisation::default(),
        &Snippets::default(),
    );
    // Return alone does not import.
    assert_eq!(dialog.submit(), Some(Role::Cancel));
    assert!(dialog.body.join("\n").contains("cd /srv"));
    let (_, asked, _) = dialog.import_asked().unwrap();
    assert!(!asked.risky && !asked.replace);
    let before = dialog.preview.clone().unwrap();
    dialog.toggle_option(rank(&dialog, "Servers added by hand"));
    assert_ne!(dialog.preview.unwrap(), before);
}

/// Each box says how much it stands for, a folder with what its folders hold.
#[test]
fn the_boxes_say_how_much_they_stand_for() {
    let world = world();
    let mut dialog = Dialog::export(Language::English, &world.organisation, &world.snippets);
    let detail = |dialog: &Dialog, label: &str| dialog.toggles[rank(dialog, label)].detail.clone();
    assert_eq!(detail(&dialog, "lab").as_deref(), Some("2"));
    assert_eq!(detail(&dialog, "other").as_deref(), Some("1"));
    assert_eq!(detail(&dialog, "Filing rules").as_deref(), Some("2 of 2"));
    assert_eq!(detail(&dialog, "admin").as_deref(), Some("1"));
    dialog.toggle_option(rank(&dialog, "other"));
    assert_eq!(detail(&dialog, "Filing rules").as_deref(), Some("1 of 2"));

    let bundle = exported(&world, &selection(&world));
    let dialog = Dialog::import_choice(
        Language::English,
        "team.sgkterm",
        bundle,
        FolderId::ROOT,
        BTreeSet::new(),
        &world.organisation,
        &world.snippets,
    );
    assert_eq!(
        detail(&dialog, "lab").as_deref(),
        Some("2 · 2 already there")
    );
    assert_eq!(
        detail(&dialog, "admin").as_deref(),
        Some("1 · 1 already there")
    );
}

/// What is not ticked at first is explained.
#[test]
fn the_boxes_left_unticked_say_what_they_hold() {
    let world = world();
    let dialog = Dialog::export(Language::English, &world.organisation, &world.snippets);
    for toggle in &dialog.toggles {
        assert_eq!(toggle.hint.is_some(), !toggle.on, "{}", toggle.label);
    }
}

/// Replacing says what it changes of folders too, and of those waiting.
#[test]
fn the_settings_of_folders_are_counted_when_replaced() {
    let mut world = world();
    let port = |port| ServerSettings {
        port: Some(port),
        ..ServerSettings::default()
    };
    world
        .organisation
        .set_folder_settings(world.lab, port(2022))
        .unwrap();
    world
        .organisation
        .set_folder_settings(FolderId::UNSORTED, port(2023))
        .unwrap();
    let all = Selection::everything(&world.organisation, &world.snippets);
    let bundle = exported(&world, &all);
    let mut organisation = world.organisation.clone();
    organisation
        .set_folder_settings(world.lab, port(22))
        .unwrap();
    organisation
        .set_folder_settings(FolderId::UNSORTED, ServerSettings::default())
        .unwrap();
    let known = BTreeSet::from(["db.sgkterm.test".to_owned()]);
    let import = Import {
        replace: true,
        ..Import::everything(&bundle)
    };
    let done = bundle
        .merge(
            &import,
            &known,
            &mut organisation,
            &mut world.snippets.clone(),
        )
        .unwrap();
    assert_eq!((done.added, done.changed), (0, 2));
    for (folder, wanted) in [(world.lab, 2022), (FolderId::UNSORTED, 2023)] {
        let held = organisation.folder_settings(folder).unwrap();
        assert_eq!(held.port, Some(wanted));
    }
}

/// Read back where it was written, a file brings nothing, and every box says
/// that all it stands for is there.
#[test]
fn what_was_just_exported_is_all_there_already() {
    let mut world = world();
    // Servers of the directory: one with nothing said of it but where it was.
    let plain = ServerId::Discovered("mail.sgkterm.test".to_owned());
    world
        .organisation
        .place(&[plain], FolderId::UNSORTED)
        .unwrap();
    world
        .organisation
        .add_tag_rule(Criterion::Name("db*".to_owned()), &["data".to_owned()])
        .unwrap();
    world.organisation.save_view("blue", "tag:blue").unwrap();
    let all = Selection::everything(&world.organisation, &world.snippets);
    let bundle = exported(&world, &all);
    let known = BTreeSet::from(["db.sgkterm.test".to_owned(), "mail.sgkterm.test".to_owned()]);
    for replace in [false, true] {
        let mut organisation = world.organisation.clone();
        let mut snippets = world.snippets.clone();
        let import = Import {
            replace,
            risky: true,
            ..Import::everything(&bundle)
        };
        let done = bundle
            .merge(&import, &known, &mut organisation, &mut snippets)
            .unwrap();
        assert_eq!((done.added, done.changed), (0, 0), "replace: {replace}");
        assert_eq!(organisation, world.organisation);
    }
    let dialog = Dialog::import_choice(
        Language::English,
        "mine.sgkterm",
        bundle,
        FolderId::ROOT,
        known,
        &world.organisation,
        &world.snippets,
    );
    for toggle in &dialog.toggles {
        let Some(detail) = toggle.detail.as_deref().filter(|detail| *detail != "0") else {
            continue;
        };
        let (all, there) = detail
            .split_once(" · ")
            .unwrap_or_else(|| panic!("{}: {detail}", toggle.label));
        assert_eq!(there, format!("{all} already there"), "{}", toggle.label);
    }
}
