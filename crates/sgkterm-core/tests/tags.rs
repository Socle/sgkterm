// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tags typed one at a time, shown as chips, with those already used proposed.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState},
    dialog::{Chip, Dialog, Role, Target},
    discovery::{Access, DiscoveredServer, Discovery},
    i18n::Language,
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation, ServerId},
    ssh::{Defaults, Delegation, SshConfig},
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

/// A discovered server `web1` of the group `front`, and manual servers with
/// their tags.
struct World {
    inventory: Inventory,
    organisation: Organisation,
}

impl World {
    fn new(servers: &[(&str, &[&str])]) -> Self {
        let mut inventory = Inventory::default();
        let found = Discovery {
            servers: vec![DiscoveredServer {
                name: "web1.sgkterm.test".to_owned(),
                keys: Vec::new(),
                groups: vec!["front".to_owned()],
                access: Access::Verified,
            }],
            rules_read: true,
            gaps: Vec::new(),
            kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
        };
        inventory.apply("SGKTERM.TEST", &found, now());
        let mut organisation = Organisation::default();
        for (name, tags) in servers {
            organisation
                .add_server(NewServer {
                    name: (*name).to_owned(),
                    address: format!("{name}.example.test"),
                    folder: FolderId::ROOT,
                    tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                    ..NewServer::default()
                })
                .unwrap();
        }
        Self {
            inventory,
            organisation,
        }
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
            catalog: Catalog::new(&self.inventory, &self.organisation),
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

    /// The tags form of the servers named.
    fn tagging(&self, names: &[&str]) -> Dialog {
        let mut browser = self.browser();
        for (rank, line) in browser.listed().iter().enumerate() {
            if names.contains(&line.name.as_str()) {
                browser.mark_line(rank);
                // The first line was highlighted: it is let go if not wanted.
                if !names.contains(&browser.listed()[0].name.as_str()) && browser.listed()[0].marked
                {
                    browser.mark_line(0);
                }
            }
        }
        browser
            .form(BrowserAction::Tags, Language::English, &self.defaults())
            .expect("a form")
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = Catalog::new(&self.inventory, &self.organisation);
        form.apply(Language::English, &catalog, &mut self.organisation)
    }

    fn tags(&self, name: &str) -> Vec<String> {
        let catalog = Catalog::new(&self.inventory, &self.organisation);
        catalog.named(name)[0].tags.clone()
    }
}

fn typed(form: &mut Dialog, text: &str) {
    form.focus(Target::Tags);
    form.field_mut().unwrap().insert(text);
    form.edited();
}

fn chips(form: &Dialog) -> Vec<&str> {
    let tags = form.tags.as_ref().unwrap();
    tags.chips.iter().map(|chip| chip.name.as_str()).collect()
}

fn text(form: &Dialog) -> &str {
    form.tags.as_ref().unwrap().input.text()
}

#[test]
fn the_tags_of_a_server_are_chips_and_the_keyboard_starts_there() {
    let world = World::new(&[("db", &["night", "critical"])]);
    let form = world.tagging(&["db"]);
    assert_eq!(chips(&form), ["critical", "night"]);
    assert_eq!(form.target(), Target::Tags);
    assert!(form.fields.is_empty());
}

#[test]
fn return_makes_a_chip_of_what_is_typed_then_saves() {
    let world = World::new(&[("db", &[])]);
    let mut form = world.tagging(&["db"]);
    typed(&mut form, "  new tag ");
    assert_eq!(form.submit(), None);
    assert_eq!(chips(&form), ["new tag"]);
    assert_eq!(text(&form), "");
    // The same, whatever its case, is not added twice.
    typed(&mut form, "NEW TAG");
    assert_eq!(form.submit(), None);
    assert_eq!(chips(&form), ["new tag"]);
    // With nothing typed, Return saves.
    assert_eq!(form.submit(), Some(Role::Accept));
}

#[test]
fn a_comma_makes_a_chip_too() {
    let world = World::new(&[("db", &[])]);
    let mut form = world.tagging(&["db"]);
    typed(&mut form, "x, y,z");
    assert_eq!(chips(&form), ["x", "y"]);
    assert_eq!(text(&form), "z");
    typed(&mut form, ",");
    assert_eq!(chips(&form), ["x", "y", "z"]);
    assert_eq!(text(&form), "");
}

#[test]
fn the_tags_already_used_are_proposed() {
    let world = World::new(&[
        ("db", &[]),
        ("one", &["Critical", "night"]),
        ("two", &["critical", "weekend"]),
    ]);
    let mut form = world.tagging(&["db"]);
    // Each once; the groups of the directory are no tags to give.
    assert_eq!(form.tag_suggestions(), ["Critical", "night", "weekend"]);
    typed(&mut form, "N");
    // Those starting with what is typed come first.
    assert_eq!(form.tag_suggestions(), ["night", "weekend"]);
    assert_eq!(form.suggested_tag(), None);
    form.suggest_next();
    form.suggest_next();
    assert_eq!(form.suggested_tag(), Some(1));
    form.suggest_previous();
    assert_eq!(form.submit(), None);
    assert_eq!(chips(&form), ["night"]);
    assert_eq!(text(&form), "");
    // What is chosen is no longer proposed; a click takes one.
    assert_eq!(form.tag_suggestions(), ["Critical", "weekend"]);
    form.take_tag(1);
    assert_eq!(chips(&form), ["night", "weekend"]);
    // Typed in another case, the tag keeps the spelling already used.
    typed(&mut form, "CRITICAL");
    assert_eq!(form.submit(), None);
    assert_eq!(chips(&form), ["night", "weekend", "Critical"]);
    // Away from the tags, nothing is proposed.
    form.next();
    assert!(form.tag_suggestions().is_empty());
}

#[test]
fn a_few_tags_are_proposed_at_once() {
    let tags: Vec<String> = (0..20).map(|rank| format!("t{rank:02}")).collect();
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let world = World::new(&[("db", &[]), ("one", &tags)]);
    assert_eq!(world.tagging(&["db"]).tag_suggestions().len(), 8);
}

#[test]
fn chips_are_removed_by_their_cross_or_by_backspace() {
    let world = World::new(&[("db", &["a", "b", "c"])]);
    let mut form = world.tagging(&["db"]);
    form.remove_chip(0);
    form.remove_chip(9);
    assert_eq!(chips(&form), ["b", "c"]);
    typed(&mut form, "x");
    // Backspace erases what is typed first.
    assert!(!form.delete_backward());
    form.field_mut().unwrap().backspace();
    assert!(form.delete_backward());
    assert_eq!(chips(&form), ["b"]);
}

#[test]
fn escape_first_lets_go_of_what_is_typed() {
    let world = World::new(&[("db", &[]), ("one", &["a"])]);
    let mut form = world.tagging(&["db"]);
    assert!(!form.dismiss_typing());
    typed(&mut form, "half");
    assert!(form.dismiss_typing());
    assert_eq!(text(&form), "");
    form.suggest_next();
    assert!(form.dismiss_typing());
    assert_eq!(form.suggested_tag(), None);
    assert!(!form.dismiss_typing());
}

#[test]
fn a_tag_that_cannot_be_used_stays_typed_and_is_explained() {
    let mut world = World::new(&[("db", &[])]);
    let mut form = world.tagging(&["db"]);
    typed(&mut form, "a|b");
    assert_eq!(form.submit(), None);
    assert!(chips(&form).is_empty());
    assert_eq!(text(&form), "a|b");
    assert!(form.error.as_deref().unwrap().contains("a|b"));
    // Saving does not drop it silently.
    let before = world.organisation.clone();
    assert!(!world.apply(&mut form));
    assert_eq!(world.organisation, before);
}

#[test]
fn saving_keeps_what_is_still_being_typed() {
    let mut world = World::new(&[("db", &["old"])]);
    let mut form = world.tagging(&["db"]);
    typed(&mut form, "later");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.tags("db"), ["later", "old"]);
}

#[test]
fn several_servers_show_what_only_some_carry() {
    let mut world = World::new(&[("a", &["all", "some", "gone"]), ("b", &["all", "other"])]);
    let mut form = world.tagging(&["a", "b", "web1.sgkterm.test"]);
    let tags = form.tags.as_ref().unwrap();
    let partial = |name: &str, held| Chip {
        name: name.to_owned(),
        partial: Some((held, 3)),
    };
    assert_eq!(
        tags.chips,
        [
            partial("all", 2),
            partial("gone", 1),
            partial("other", 1),
            partial("some", 1),
        ]
    );
    // The groups of the directory are shown, and cannot be taken off.
    assert_eq!(tags.kept.len(), 1);
    assert_eq!(tags.kept[0].tags, ["front"]);
    // Taken off, from all of them; typed again, onto all of them.
    form.remove_chip(1);
    assert!(form.tag_suggestions().contains(&"some"));
    typed(&mut form, "some");
    assert_eq!(form.submit(), None);
    typed(&mut form, "new,");
    let whole = form.tags.as_ref().unwrap();
    assert!(
        whole
            .chips
            .iter()
            .any(|chip| chip.name == "some" && chip.partial.is_none())
    );
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.tags("a"), ["all", "new", "some"]);
    assert_eq!(world.tags("b"), ["all", "new", "other", "some"]);
    assert_eq!(world.tags("web1.sgkterm.test"), ["new", "some"]);
}

#[test]
fn a_form_of_tags_left_as_it_is_changes_nothing() {
    let mut world = World::new(&[("a", &["x"]), ("b", &["y"])]);
    let before = world.organisation.clone();
    let mut form = world.tagging(&["a", "b"]);
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation, before);
    let note = ServerId::Discovered("web1.sgkterm.test".to_owned());
    let mut form = world.tagging(&["web1.sgkterm.test"]);
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation.folder_of(&note), FolderId::UNSORTED);
    assert!(world.organisation.note("web1.sgkterm.test").is_none());
}

#[test]
fn the_form_of_a_server_takes_its_tags_the_same_way() {
    let mut world = World::new(&[("db", &["kept"]), ("one", &["night"])]);
    let mut browser = world.browser();
    browser.click_line(0);
    let mut form = browser
        .form(
            BrowserAction::EditServer,
            Language::English,
            &world.defaults(),
        )
        .unwrap();
    assert_eq!(chips(&form), ["kept"]);
    // After the fields, before the choices.
    let widgets = form.widgets();
    let at = widgets.iter().position(|&w| w == Target::Tags).unwrap();
    assert!(matches!(widgets[at - 1], Target::Field(_)));
    assert!(matches!(widgets[at + 1], Target::Choice(_)));
    form.focus(Target::Tags);
    assert_eq!(form.tag_suggestions(), ["night"]);
    form.take_tag(0);
    form.remove_chip(0);
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.tags("db"), ["night"]);
}
