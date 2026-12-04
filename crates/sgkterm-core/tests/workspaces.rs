// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Workspaces: arrangements of panes kept with the origin of each, to be opened
//! again. Every server here is invented.

use std::fs;

use sgkterm_core::{
    arrangement::{Arrangement, Axis, Shape},
    i18n::Language,
    inventory::{LoadError, ServerId},
    origin::Origin,
    panel::workspace_rows,
    recent::Destination,
    terminal::TerminalSize,
    workspaces::{NameError, Workspaces},
};

fn remote(server: &str, id: Option<ServerId>) -> Origin {
    Origin::Remote {
        typed: Destination::new(server, "", ""),
        server: id,
    }
}

/// A local terminal on the left, two servers one above the other on the right.
fn arrangement() -> Arrangement<Origin> {
    let room = TerminalSize::new(200, 60);
    let mut panes = Arrangement::new(Origin::Local);
    panes
        .split(
            Axis::Columns,
            remote("web", Some(ServerId::Manual(4))),
            room,
        )
        .unwrap();
    let typed = Origin::Remote {
        typed: Destination::new("bob@db.example.test:2200", "gate", "~/.ssh/other"),
        server: None,
    };
    panes.split(Axis::Rows, typed, room).unwrap();
    let first = panes.dividers()[0].id.clone();
    panes.move_divider(&first, 0.3, room);
    panes
}

fn tabs() -> Vec<Shape<Origin>> {
    vec![arrangement().shape()]
}

#[test]
fn an_arrangement_is_rebuilt_from_its_shape() {
    let panes = arrangement();
    let rebuilt = Arrangement::from_shape(panes.shape()).unwrap();
    let contents = |panes: &Arrangement<Origin>| -> Vec<Origin> {
        panes.panes().map(|(_, origin)| origin.clone()).collect()
    };
    assert_eq!(contents(&rebuilt), contents(&panes));
    let areas = |panes: &Arrangement<Origin>| -> Vec<_> {
        panes.areas().into_iter().map(|(_, area)| area).collect()
    };
    assert_eq!(areas(&rebuilt), areas(&panes));
    assert_eq!(*rebuilt.focused_content(), Origin::Local);
}

#[test]
fn a_shape_that_holds_no_tab_is_refused() {
    let pane = || Shape::Pane(Origin::Local);
    let refused = |shape| Arrangement::from_shape(shape).is_none();
    assert!(refused(Shape::Division(Axis::Rows, Vec::new())));
    assert!(refused(Shape::Division(
        Axis::Rows,
        (0..17).map(|_| (1.0, pane())).collect()
    )));
    for share in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            refused(Shape::Division(
                Axis::Rows,
                vec![(share, pane()), (1.0, pane())]
            )),
            "{share}"
        );
    }
    // Shares are brought back to a whole, and a division of one part is it.
    let uneven = Shape::Division(Axis::Columns, vec![(3.0, pane()), (1.0, pane())]);
    let panes = Arrangement::from_shape(uneven).unwrap();
    assert_eq!(panes.areas()[0].1.width, 0.75);
    let lone = Shape::Division(Axis::Columns, vec![(0.2, pane())]);
    assert_eq!(
        Arrangement::from_shape(lone).unwrap().areas()[0].1.width,
        1.0
    );
}

#[test]
fn workspaces_are_written_and_read_back() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("workspaces.toml");
    assert!(Workspaces::load(&file).unwrap().all().is_empty());

    let mut workspaces = Workspaces::default();
    workspaces.keep("  Frontaux ", tabs()).unwrap();
    workspaces
        .keep(
            "base",
            vec![Shape::Pane(remote(
                "db",
                Some(ServerId::Discovered("db.sgkterm.test".to_owned())),
            ))],
        )
        .unwrap();
    workspaces.save(&file).unwrap();
    let read = Workspaces::load(&file).unwrap();
    assert_eq!(read, workspaces);
    // By name, whatever the case.
    let names: Vec<&str> = read.all().iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["base", "Frontaux"]);
    assert_eq!(read.all()[1].tabs, tabs());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn keeping_under_a_name_taken_replaces_that_workspace() {
    let mut workspaces = Workspaces::default();
    workspaces.keep("a", tabs()).unwrap();
    let rank = workspaces
        .keep("A", vec![Shape::Pane(Origin::Local)])
        .unwrap();
    assert_eq!(rank, 0);
    assert_eq!(workspaces.all().len(), 1);
    assert_eq!(workspaces.all()[0].name, "A");
    assert_eq!(workspaces.all()[0].tabs.len(), 1);
}

#[test]
fn a_workspace_is_renamed_and_removed() {
    let mut workspaces = Workspaces::default();
    workspaces.keep("a", tabs()).unwrap();
    workspaces.keep("b", tabs()).unwrap();
    assert_eq!(workspaces.rename(0, "B"), Err(NameError::Taken));
    assert_eq!(workspaces.rename(0, " "), Err(NameError::Bad));
    assert_eq!(workspaces.rename(0, "x\u{202e}y"), Err(NameError::Bad));
    assert_eq!(workspaces.rename(7, "c"), Err(NameError::Gone));
    // A change of case only is a change.
    assert_eq!(workspaces.rename(0, "A"), Ok(0));
    assert_eq!(workspaces.rename(0, "z"), Ok(1));
    assert_eq!(workspaces.remove(1).unwrap().name, "z");
    assert_eq!(workspaces.remove(1), None);
    assert_eq!(workspaces.keep("", tabs()), Err(NameError::Bad));
}

#[test]
fn a_damaged_or_newer_file_is_not_taken_for_an_empty_one() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("workspaces.toml");
    let pane = "[[workspace]]\nname = \"a\"\n[[workspace.tab]]\nlocal = true\n";
    for damaged in [
        "not toml [".to_owned(),
        pane.to_owned(),
        format!("version = 1\nsurprise = true\n{pane}"),
        format!("version = 1\n{pane}{pane}"),
        // A pane that is neither local nor a server, or a division of nothing.
        "version = 1\n[[workspace]]\nname = \"a\"\n[[workspace.tab]]\n".to_owned(),
        "version = 1\n[[workspace]]\nname = \"a\"\n[[workspace.tab]]\nsplit = \"rows\"\n"
            .to_owned(),
        "version = 1\n[[workspace]]\nname = \"a\"\n[[workspace.tab]]\nserver = \"-x\\u0007\"\n"
            .to_owned(),
        "version = 1\n[[workspace]]\nname = \"a\"\n".to_owned(),
    ] {
        fs::write(&file, &damaged).unwrap();
        assert!(
            matches!(Workspaces::load(&file), Err(LoadError::Damaged(_))),
            "{damaged}"
        );
    }
    fs::write(&file, "version = 2\nsurprise = 1\n").unwrap();
    assert_eq!(Workspaces::load(&file), Err(LoadError::Newer));
    assert!(matches!(
        Workspaces::load(folder.path()),
        Err(LoadError::Unreadable(_))
    ));
    fs::write(&file, format!("version = 1\n{pane}")).unwrap();
    assert_eq!(Workspaces::load(&file).unwrap().all().len(), 1);
}

#[test]
fn the_list_says_what_each_workspace_opens() {
    let mut workspaces = Workspaces::default();
    workspaces.keep("Front", tabs()).unwrap();
    let rows = workspace_rows(Language::English, workspaces.all());
    assert_eq!(rows[0].title, "Front");
    assert_eq!(
        rows[0].detail,
        "3 panes: Terminal, web, bob@db.example.test:2200"
    );
    let rows = workspace_rows(Language::French, workspaces.all());
    assert!(
        rows[0].detail.starts_with("3 panneaux : "),
        "{}",
        rows[0].detail
    );
}
