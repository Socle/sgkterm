// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame of a window where the desktop draws none.

use sgkterm_core::{
    frame::{Control, Edge, Placed, Placement, Standing, controls, edges},
    i18n::Language,
    menu::{Command, Entry, TerminalPlace, button_menu, section_lines},
    shortcut_list::ShortcutList,
    shortcuts::{Shortcuts, System},
};

/// A free window on a desktop that can do everything.
fn free() -> Standing {
    Standing {
        can_minimize: true,
        can_maximize: true,
        ..Standing::default()
    }
}

#[test]
fn draws_the_buttons_where_the_desktop_places_them() {
    use Control::{Close, Maximize, Minimize};
    // Without a word from the desktop: the three, on the right.
    assert_eq!(
        controls(&Placement::default(), free()),
        (vec![], vec![Minimize, Maximize, Close])
    );
    // GNOME as Fedora sets it: the button that closes, alone.
    let alone = Placement {
        left: vec![],
        right: vec![Placed::Close],
    };
    assert_eq!(controls(&alone, free()), (vec![], vec![Close]));
    // Some place them on the left.
    let left = Placement {
        left: vec![Placed::Close, Placed::Minimize],
        right: vec![Placed::Maximize],
    };
    assert_eq!(
        controls(&left, free()),
        (vec![Close, Minimize], vec![Maximize])
    );
}

#[test]
fn offers_only_what_the_desktop_can_do() {
    let window = Standing {
        can_minimize: false,
        can_maximize: false,
        ..free()
    };
    assert_eq!(
        controls(&Placement::default(), window),
        (vec![], vec![Control::Close])
    );
}

#[test]
fn a_maximized_window_offers_to_be_restored() {
    let window = Standing {
        maximized: true,
        ..free()
    };
    assert_eq!(
        controls(&Placement::default(), window).1,
        [Control::Minimize, Control::Restore, Control::Close]
    );
    assert!(edges(window).is_empty());
}

#[test]
fn a_full_screen_has_no_frame() {
    let window = Standing {
        full_screen: true,
        ..free()
    };
    assert_eq!(controls(&Placement::default(), window), (vec![], vec![]));
    assert!(edges(window).is_empty());
}

#[test]
fn every_free_side_and_corner_resizes_the_window() {
    use Edge::{Bottom, BottomLeft, BottomRight, Left, Right, Top, TopLeft, TopRight};
    // The corners after the sides, which they are drawn over.
    assert_eq!(
        edges(free()),
        [
            Top,
            Right,
            Bottom,
            Left,
            TopLeft,
            TopRight,
            BottomRight,
            BottomLeft
        ]
    );
    // Held against the left half of the screen: its right side alone moves.
    let half = Standing {
        tiled_top: true,
        tiled_bottom: true,
        tiled_left: true,
        ..free()
    };
    assert_eq!(edges(half), [Right]);
}

#[test]
fn linux_names_the_commands_of_the_window_its_way() {
    let linux = Shortcuts::new(System::Linux);
    let place = TerminalPlace {
        selection: false,
        shared: false,
        remote: false,
        ready: false,
        synchronized: None,
        ..TerminalPlace::default()
    };
    let names: Vec<_> = button_menu()
        .flat_map(|(_, groups)| section_lines(Language::French, groups, place, &linux))
        .filter_map(|(entry, _)| match entry {
            Entry::Item {
                command: Command::Minimize | Command::Zoom,
                label,
                ..
            } => Some(label),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["Réduire", "Agrandir ou restaurer"]);

    let list = ShortcutList::new(Language::French, &linux);
    let titles: Vec<_> = list
        .list
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert!(titles.contains(&"Réduire"), "{titles:?}");
    assert!(!titles.contains(&"Placer dans le Dock"), "{titles:?}");

    let mac = Shortcuts::new(System::Mac);
    let list = ShortcutList::new(Language::French, &mac);
    assert!(
        list.list
            .rows
            .iter()
            .any(|row| row.title == "Placer dans le Dock")
    );
}
