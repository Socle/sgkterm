// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a pane opened by a division offers to hold, and what a tab of several
//! panes is called.

use sgkterm_core::{
    i18n::Language,
    pane_choice::{PaneChoice, PaneChooser},
    tabs::title,
};

fn labels(chooser: &PaneChooser) -> Vec<&str> {
    chooser
        .list
        .rows
        .iter()
        .map(|row| row.title.as_str())
        .collect()
}

fn tabs(names: &[(u64, &str)]) -> Vec<(u64, String)> {
    names
        .iter()
        .map(|&(id, name)| (id, name.to_owned()))
        .collect()
}

#[test]
fn a_division_of_a_server_offers_it_again_first() {
    let others = tabs(&[(7, "web2"), (9, "Terminal")]);
    let mut chooser = PaneChooser::new(Language::French, Some("web1"), &others);
    assert_eq!(
        labels(&chooser),
        [
            "Même serveur : web1",
            "Terminal local",
            "Chercher un serveur…",
            "Connexion rapide…",
            "Déplacer ici l’onglet « web2 »",
            "Déplacer ici l’onglet « Terminal »",
        ]
    );
    // Return keeps what a division did: the same server.
    assert_eq!(chooser.chosen(), Some(PaneChoice::Again));
    let walked: Vec<_> = (0..6)
        .map(|_| {
            let chosen = chooser.chosen();
            chooser.list.next();
            chosen.unwrap()
        })
        .collect();
    assert_eq!(
        walked,
        [
            PaneChoice::Again,
            PaneChoice::Local,
            PaneChoice::Palette,
            PaneChoice::QuickConnect,
            PaneChoice::Tab(7),
            PaneChoice::Tab(9),
        ]
    );
}

#[test]
fn a_division_of_a_local_terminal_offers_one_first() {
    let chooser = PaneChooser::new(Language::English, None, &[]);
    assert_eq!(
        labels(&chooser),
        ["Local terminal", "Find a server…", "Quick connect…"]
    );
    assert_eq!(chooser.chosen(), Some(PaneChoice::Local));
}

#[test]
fn the_tabs_offered_follow_those_open() {
    let mut chooser = PaneChooser::new(Language::English, None, &tabs(&[(1, "a"), (2, "b")]));
    chooser.list.select(4);
    assert_eq!(chooser.chosen(), Some(PaneChoice::Tab(2)));
    // The choice stays on the same tab while others come and go.
    chooser.offer(&tabs(&[(2, "b"), (3, "c")]));
    assert_eq!(chooser.chosen(), Some(PaneChoice::Tab(2)));
    assert_eq!(chooser.list.rows.len(), 5);
    // Gone, the first is chosen.
    chooser.offer(&tabs(&[(3, "c")]));
    assert_eq!(chooser.chosen(), Some(PaneChoice::Local));
}

#[test]
fn a_tab_is_called_after_its_panes() {
    let called = |names: &[&str]| title(names);
    assert_eq!(called(&[]), None);
    assert_eq!(called(&["web1"]).as_deref(), Some("web1"));
    assert_eq!(called(&["web1", "web1"]).as_deref(), Some("web1 ×2"));
    assert_eq!(called(&["web1", "db"]).as_deref(), Some("web1, db"));
    assert_eq!(
        called(&["web1", "db", "web1"]).as_deref(),
        Some("web1 ×2, db")
    );
    // Beyond two names, the number of panes left unnamed.
    assert_eq!(
        called(&["a", "b", "c", "d", "c"]).as_deref(),
        Some("a, b +3")
    );
}
