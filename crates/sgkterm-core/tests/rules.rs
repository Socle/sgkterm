// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of the filing rules: seen at a glance, selected together, edited one
//! at a time.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState},
    dialog::{Dialog, Role, Target},
    discovery::{Access, DiscoveredServer, Discovery},
    i18n::Language,
    inventory::{
        Catalog, Criterion, FolderId, Inventory, Organisation, OrganisationError, ServerId,
    },
    ssh::{Defaults, Delegation, SshConfig},
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

fn group(name: &str) -> Criterion {
    Criterion::Group(name.to_owned())
}

fn named(pattern: &str) -> Criterion {
    Criterion::Name(pattern.to_owned())
}

/// Three discovered servers and a folder `Web` with a folder `Front` in it.
struct World {
    inventory: Inventory,
    organisation: Organisation,
    web: FolderId,
    front: FolderId,
}

impl World {
    fn new() -> Self {
        let mut inventory = Inventory::default();
        let found = Discovery {
            servers: [("db1", "databases"), ("web1", "front"), ("web2", "front")]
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
        };
        inventory.apply("SGKTERM.TEST", &found, now());
        let mut organisation = Organisation::default();
        let web = organisation.add_folder(FolderId::ROOT, "Web").unwrap();
        let front = organisation.add_folder(web, "Front").unwrap();
        Self {
            inventory,
            organisation,
            web,
            front,
        }
    }

    /// With four rules, in this order: a, b, c, d.
    fn ruled() -> (Self, [u64; 4]) {
        let mut world = Self::new();
        let (web, front) = (world.web, world.front);
        let organisation = &mut world.organisation;
        let ids = [
            (group("front"), front),
            (named("db*"), web),
            (named("web?.*"), web),
            (group("gone"), front),
        ]
        .map(|(criterion, folder)| organisation.add_rule(criterion, folder).unwrap());
        (world, ids)
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.inventory, &self.organisation)
    }

    fn rules_in(&self, language: Language) -> Dialog {
        let defaults = Defaults {
            user: "local".to_owned(),
            home: "/home/test".into(),
            agent: None,
            config: SshConfig::default(),
            delegation: Delegation::Never,
            directory: self.inventory.keys(),
            directory_user: None,
            catalog: self.catalog(),
        };
        let state = BrowserState {
            inventory: &self.inventory,
            organisation: &self.organisation,
            defaults: &defaults,
            running: false,
            error: None,
            ticket: true,
        };
        Browser::new(language, &state, now())
            .form(BrowserAction::Rules, language, &defaults)
            .expect("the rules")
    }

    fn rules(&self) -> Dialog {
        self.rules_in(Language::English)
    }

    fn opened(&self, form: &Dialog, role: Role) -> Option<Dialog> {
        form.opens(role, Language::English, &self.catalog())
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = self.catalog();
        form.apply(Language::English, &catalog, &mut self.organisation)
    }

    fn act(&mut self, form: &mut Dialog, role: Role) -> Option<String> {
        form.act(
            role,
            Language::English,
            &self.inventory,
            &mut self.organisation,
        )
    }

    /// Where a discovered server is.
    fn place(&self, name: &str) -> FolderId {
        let id = ServerId::Discovered(format!("{name}.sgkterm.test"));
        self.organisation.folder_of(&id)
    }

    /// The form adding, from the list, a rule on names.
    fn pattern_rule(&self, list: &Dialog, pattern: &str, folder: &str) -> Dialog {
        let mut form = self.opened(list, Role::AddRule).expect("a form");
        pick(&mut form, 0, "Those whose name matches a pattern");
        form.focus(Target::Field(0));
        form.field_mut().expect("the pattern").insert(pattern);
        form.edited();
        pick(&mut form, 2, folder);
        form
    }

    fn order(&self) -> Vec<u64> {
        self.organisation
            .rules()
            .iter()
            .map(|rule| rule.id)
            .collect()
    }
}

/// Chooses an option of a form.
fn pick(form: &mut Dialog, rank: usize, option: &str) {
    for _ in 0..form.choices[rank].options.len() {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!("no option {option}: {:?}", form.choices[rank].options);
}

fn roles(dialog: &Dialog) -> Vec<Role> {
    dialog.buttons.iter().map(|button| button.role).collect()
}

fn marked(dialog: &Dialog) -> Vec<usize> {
    let rows = dialog.table_rows();
    (0..rows.len()).filter(|&rank| rows[rank].marked).collect()
}

fn current(dialog: &Dialog) -> Option<usize> {
    dialog.table_rows().iter().position(|row| row.current)
}

#[test]
fn each_rule_is_a_row_saying_what_where_and_how_many() {
    let (world, _) = World::ruled();
    let form = world.rules();
    let table = form.table.as_ref().unwrap();
    assert_eq!(
        table.headings,
        ["#", "Match by", "Group or pattern", "Folder", "Servers"]
    );
    let rows: Vec<Vec<String>> = form.table_rows().into_iter().map(|row| row.cells).collect();
    assert_eq!(
        rows,
        [
            ["1", "Host group", "front", "Web/Front", "2"],
            ["2", "Name pattern", "db*", "Web", "1"],
            ["3", "Name pattern", "web?.*", "Web", "2"],
            ["4", "Host group", "gone", "Web/Front", "0"],
        ]
    );
    // The keyboard starts there, on the first rule.
    assert_eq!(form.target(), Target::Table);
    assert_eq!(current(&form), Some(0));
    assert!(form.choices.is_empty());
    let headings: std::collections::BTreeSet<Vec<String>> = Language::ALL
        .iter()
        .map(|&language| world.rules_in(language).table.unwrap().headings)
        .collect();
    assert_eq!(headings.len(), 3);
}

#[test]
fn rules_are_selected_as_servers_are() {
    let (world, _) = World::ruled();
    let mut form = world.rules();
    assert!(marked(&form).is_empty());
    // The rule merely highlighted is part of what a Command-click selects.
    form.command_click_row(2);
    assert_eq!(marked(&form), [0, 2]);
    form.command_click_row(2);
    assert_eq!(marked(&form), [0]);
    form.shift_click_row(3);
    assert_eq!(marked(&form), [0, 2, 3]);
    form.click_row(1);
    assert!(marked(&form).is_empty());
    assert_eq!(current(&form), Some(1));
    // From the keyboard: arrows, Space and all at once.
    form.suggest_next();
    assert_eq!(current(&form), Some(2));
    form.suggest_previous();
    form.mark_row();
    form.suggest_next();
    form.mark_row();
    assert_eq!(marked(&form), [1, 2]);
    assert!(form.clear_row_marks());
    assert!(!form.clear_row_marks());
    form.mark_all_rows();
    assert_eq!(marked(&form).len(), 4);
    // What does not exist changes nothing.
    form.click_row(9);
    form.command_click_row(9);
    assert_eq!(marked(&form).len(), 4);
}

#[test]
fn only_one_rule_at_a_time_is_edited() {
    let (world, _) = World::ruled();
    let mut form = world.rules();
    let all = [
        Role::AddRule,
        Role::EditRule,
        Role::RemoveRule,
        Role::RaiseRule,
        Role::LowerRule,
        Role::FileNow,
        Role::Reapply,
        Role::Cancel,
    ];
    assert_eq!(roles(&form), all);
    form.command_click_row(1);
    assert!(!roles(&form).contains(&Role::EditRule));
    assert!(world.opened(&form, Role::EditRule).is_none());
    // Return on the list edits the only one selected, and nothing else.
    assert_eq!(form.submit(), None);
    form.command_click_row(1);
    assert_eq!(roles(&form), all);
    assert_eq!(form.submit(), Some(Role::EditRule));
}

#[test]
fn a_button_keeps_the_keyboard_while_the_selection_changes() {
    let (world, _) = World::ruled();
    let mut form = world.rules();
    form.focus(Target::Button(5));
    assert_eq!(form.buttons[5].role, Role::FileNow);
    form.command_click_row(1);
    form.focus(Target::Button(4));
    form.mark_all_rows();
    let Target::Button(rank) = form.target() else {
        panic!("{:?}", form.target());
    };
    assert_eq!(form.buttons[rank].role, Role::FileNow);
}

#[test]
fn a_rule_is_edited_where_it_stands() {
    let (mut world, ids) = World::ruled();
    let mut list = world.rules();
    list.click_row(2);
    let mut form = world.opened(&list, Role::EditRule).unwrap();
    // Filled with what the rule says.
    assert_eq!(
        form.choices[0].chosen_text(),
        "Those whose name matches a pattern"
    );
    assert_eq!(form.fields[0].input.text(), "web?.*");
    assert_eq!(form.choices[2].chosen_text(), "Web");
    assert!(form.preview.as_deref().unwrap().contains("web1"));
    form.focus(Target::Field(0));
    let field = form.field_mut().unwrap();
    field.select_all();
    field.insert("db*");
    form.edited();
    while form.choices[2].chosen_text() != "Web/Front" {
        form.cycle_choice(2, true);
    }
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.order(), ids);
    let rule = &world.organisation.rules()[2];
    assert_eq!(rule.criterion, named("db*"));
    assert_eq!(rule.folder, world.front);

    // A group the directory no longer announces stays offered for its rule.
    let mut list = world.rules();
    list.click_row(3);
    let mut form = world.opened(&list, Role::EditRule).unwrap();
    assert_eq!(form.choices[0].chosen_text(), "Those of a directory group");
    assert_eq!(form.choices[1].chosen_text(), "gone (0)");
    let before = world.organisation.clone();
    assert!(world.apply(&mut form));
    assert_eq!(world.organisation, before);
}

#[test]
fn selected_rules_are_removed_once_confirmed() {
    let (mut world, ids) = World::ruled();
    let mut list = world.rules();
    list.command_click_row(2);
    let mut confirm = world.opened(&list, Role::RemoveRule).unwrap();
    let body = confirm.body.join(" ");
    assert!(body.contains("front") && body.contains("web?.*"), "{body}");
    assert!(!body.contains("db*"), "{body}");
    // Return alone removes nothing.
    assert_eq!(confirm.submit(), Some(Role::Cancel));
    assert!(world.apply(&mut confirm));
    assert_eq!(world.order(), [ids[1], ids[3]]);
    // The list follows, without what is gone.
    list.refresh_rules(Language::English, &world.catalog());
    assert_eq!(list.table_rows().len(), 2);
    assert!(marked(&list).is_empty());
}

#[test]
fn selected_rules_are_raised_and_lowered_together_and_stay_selected() {
    let (mut world, [a, b, c, d]) = World::ruled();
    let mut list = world.rules();
    list.click_row(1);
    list.command_click_row(2);
    assert_eq!(world.act(&mut list, Role::RaiseRule), None);
    assert_eq!(world.order(), [b, c, a, d]);
    assert_eq!(marked(&list), [0, 1]);
    // Already at the top, they stay, their order kept.
    world.act(&mut list, Role::RaiseRule);
    assert_eq!(world.order(), [b, c, a, d]);
    world.act(&mut list, Role::LowerRule);
    assert_eq!(world.order(), [a, b, c, d]);
    world.act(&mut list, Role::LowerRule);
    world.act(&mut list, Role::LowerRule);
    assert_eq!(world.order(), [a, d, b, c]);
    assert_eq!(marked(&list), [2, 3]);
    // One alone moves with the highlight.
    list.click_row(0);
    world.act(&mut list, Role::LowerRule);
    assert_eq!(world.order(), [d, a, b, c]);
    assert_eq!(current(&list), Some(1));
}

#[test]
fn the_last_rule_removed_leaves_an_empty_list() {
    let (mut world, _) = World::ruled();
    let mut list = world.rules();
    list.mark_all_rows();
    let mut confirm = world.opened(&list, Role::RemoveRule).unwrap();
    assert!(world.apply(&mut confirm));
    list.refresh_rules(Language::English, &world.catalog());
    assert!(list.table.is_none());
    assert_eq!(roles(&list), [Role::AddRule, Role::Cancel]);
    assert!(matches!(list.target(), Target::Button(_)));
}

#[test]
fn rules_are_changed_all_or_none() {
    let (mut world, [a, ..]) = World::ruled();
    let web = world.web;
    let before = world.organisation.clone();
    let organisation = &mut world.organisation;
    assert_eq!(
        organisation.update_rule(99, group("x"), web),
        Err(OrganisationError::NoSuchRule)
    );
    assert_eq!(
        organisation.update_rule(a, named(" "), web),
        Err(OrganisationError::BadPattern)
    );
    assert_eq!(
        organisation.update_rule(a, group("x"), FolderId::ROOT),
        Err(OrganisationError::FixedFolder)
    );
    for ids in [[a, 99], [99, a]] {
        assert_eq!(
            organisation.raise_rules(&ids),
            Err(OrganisationError::NoSuchRule)
        );
        assert_eq!(
            organisation.lower_rules(&ids),
            Err(OrganisationError::NoSuchRule)
        );
    }
    assert_eq!(world.organisation, before);
}

#[test]
fn saving_a_rule_files_at_once_the_waiting_servers_it_fits() {
    let mut world = World::new();
    let mut list = world.rules();
    let mut form = world.pattern_rule(&list, "web*", "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.place("web1"), world.front);
    assert_eq!(world.place("web2"), world.front);
    assert_eq!(world.place("db1"), FolderId::UNSORTED);
    // The list says what happened, with nothing left to file by hand.
    list.resume(&form, Language::English, &world.catalog());
    assert!(list.preview.as_deref().unwrap().contains('2'));
    assert_eq!(list.table_rows().len(), 1);
    assert!(!roles(&list).contains(&Role::FileNow));
}

#[test]
fn a_rule_edited_files_what_it_now_fits_and_moves_nothing_filed() {
    let mut world = World::new();
    let (web, front) = (world.web, world.front);
    world.organisation.add_rule(named("web*"), web).unwrap();
    assert_eq!(world.organisation.file_unsorted(&world.inventory), 2);
    let mut list = world.rules();
    let mut form = world.opened(&list, Role::EditRule).unwrap();
    form.focus(Target::Field(0));
    let field = form.field_mut().unwrap();
    field.select_all();
    field.insert("*1*");
    form.edited();
    pick(&mut form, 2, "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.place("db1"), front);
    assert_eq!(world.place("web1"), web);
    list.resume(&form, Language::English, &world.catalog());
    assert!(list.preview.as_deref().unwrap().contains('1'));
}

#[test]
fn an_earlier_rule_still_wins_when_a_later_one_is_saved() {
    let mut world = World::new();
    let (web, front) = (world.web, world.front);
    world.organisation.add_rule(named("web1*"), web).unwrap();
    let list = world.rules();
    let mut form = world.pattern_rule(&list, "web*", "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.place("web1"), web);
    assert_eq!(world.place("web2"), front);
}

#[test]
fn saving_a_rule_leaves_alone_what_it_does_not_fit() {
    let mut world = World::new();
    let web = world.web;
    world.organisation.add_rule(named("db*"), web).unwrap();
    // `db1` waits although a rule fits it, as when the user put it back.
    let mut list = world.rules();
    let mut form = world.pattern_rule(&list, "web*", "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.place("db1"), FolderId::UNSORTED);
    // Filing it stays a button away.
    list.resume(&form, Language::English, &world.catalog());
    assert!(roles(&list).contains(&Role::FileNow));
}

#[test]
fn nothing_is_said_of_a_rule_given_up_or_filing_nothing() {
    let mut world = World::new();
    let mut list = world.rules();
    let given_up = world.pattern_rule(&list, "web*", "Web");
    list.resume(&given_up, Language::English, &world.catalog());
    assert_eq!(list.preview, None);
    assert_eq!(world.place("web1"), FolderId::UNSORTED);
    let mut form = world.pattern_rule(&list, "none*", "Web");
    assert!(world.apply(&mut form), "{:?}", form.error);
    list.resume(&form, Language::English, &world.catalog());
    assert_eq!(list.preview, None);
}

/// Both web servers filed in `Web` by a rule, which the form now edits to file
/// them in `Web/Front`.
fn moved_rule() -> (World, Dialog, Dialog) {
    let mut world = World::new();
    let web = world.web;
    world.organisation.add_rule(named("web*"), web).unwrap();
    assert_eq!(world.organisation.file_unsorted(&world.inventory), 2);
    let list = world.rules();
    let mut form = world.opened(&list, Role::EditRule).unwrap();
    pick(&mut form, 2, "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    (world, list, form)
}

#[test]
fn servers_filed_elsewhere_move_only_once_confirmed() {
    let (mut world, mut list, form) = moved_rule();
    let (web, front) = (world.web, world.front);
    assert_eq!(world.place("web1"), web);
    let mut question = form
        .follow_up(Language::English, &world.catalog())
        .expect("a question");
    let body = question.body.join(" ");
    for said in [
        "web1.sgkterm.test (Web)",
        "web2.sgkterm.test (Web)",
        "Web/Front",
    ] {
        assert!(body.contains(said), "{said} not in {body}");
    }
    // Return alone moves nothing.
    assert_eq!(question.submit(), Some(Role::Cancel));
    assert_eq!(roles(&question), [Role::Accept, Role::Cancel]);
    assert!(world.apply(&mut question), "{:?}", question.error);
    assert_eq!(world.place("web1"), front);
    assert_eq!(world.place("web2"), front);
    list.resume(&question, Language::English, &world.catalog());
    assert!(list.preview.as_deref().unwrap().contains('2'));
    // Nothing is left to ask.
    assert!(
        question
            .follow_up(Language::English, &world.catalog())
            .is_none()
    );
}

#[test]
fn servers_left_where_they_are_stay_there() {
    let (world, mut list, form) = moved_rule();
    let question = form
        .follow_up(Language::English, &world.catalog())
        .expect("a question");
    list.resume(&question, Language::English, &world.catalog());
    assert_eq!(world.place("web1"), world.web);
    assert_eq!(list.preview, None);
    let titles: std::collections::BTreeSet<String> = Language::ALL
        .iter()
        .map(|&language| form.follow_up(language, &world.catalog()).unwrap().title)
        .collect();
    assert_eq!(titles.len(), 3);
}

#[test]
fn what_waited_is_counted_with_what_is_moved() {
    let mut world = World::new();
    let (web, front) = (world.web, world.front);
    let web1 = ServerId::Discovered("web1.sgkterm.test".to_owned());
    world.organisation.place(&[web1], web).unwrap();
    let mut list = world.rules();
    // `db1` waits and is filed; `web1`, filed by hand, is asked about.
    let mut form = world.pattern_rule(&list, "*1*", "Web/Front");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.place("db1"), front);
    let mut question = form
        .follow_up(Language::English, &world.catalog())
        .expect("a question");
    let body = question.body.join(" ");
    assert!(body.contains("web1") && !body.contains("db1"), "{body}");
    // Left there, only the one that waited is said to be filed.
    list.resume(&question, Language::English, &world.catalog());
    assert!(list.preview.as_deref().unwrap().contains('1'));
    assert!(world.apply(&mut question));
    list.resume(&question, Language::English, &world.catalog());
    assert!(list.preview.as_deref().unwrap().contains('2'));
}

#[test]
fn nothing_is_asked_when_no_filed_server_would_move() {
    let mut world = World::new();
    let (web, front) = (world.web, world.front);
    let web1 = ServerId::Discovered("web1.sgkterm.test".to_owned());
    world.organisation.add_rule(named("web1*"), web).unwrap();
    world.organisation.place(&[web1], front).unwrap();
    let list = world.rules();
    let asked = |world: &World, form: &Dialog| {
        form.follow_up(Language::English, &world.catalog())
            .is_some()
    };
    // A rule saved as it was, although a server it fits is elsewhere.
    let mut unchanged = world.opened(&list, Role::EditRule).unwrap();
    assert!(world.apply(&mut unchanged));
    assert!(!asked(&world, &unchanged));
    // A server an earlier rule fits is none of a later one's.
    let mut later = world.pattern_rule(&list, "web1.*", "Web");
    assert!(world.apply(&mut later), "{:?}", later.error);
    assert!(!asked(&world, &later));
    // Already in the folder of the rule.
    let web2 = ServerId::Discovered("web2.sgkterm.test".to_owned());
    world.organisation.place(&[web2], web).unwrap();
    let mut there = world.pattern_rule(&list, "web2*", "Web");
    assert!(world.apply(&mut there), "{:?}", there.error);
    assert!(!asked(&world, &there));
    // A form given up, and one that is no rule.
    let given_up = world.pattern_rule(&list, "web*", "Web");
    assert!(!asked(&world, &given_up));
    assert!(!asked(&world, &list));
}

#[test]
fn re_applying_all_rules_moves_servers_wherever_they_are_filed() {
    let (mut world, _) = World::ruled();
    let (web, front) = (world.web, world.front);
    // Filed by hand, against the rules.
    let web1 = ServerId::Discovered("web1.sgkterm.test".to_owned());
    world.organisation.place(&[web1], web).unwrap();
    let list = world.rules();
    assert!(roles(&list).contains(&Role::Reapply));
    let mut question = world.opened(&list, Role::Reapply).expect("a question");
    let body = question.body.join(" ");
    for said in [
        "web1.sgkterm.test (Web → Web/Front)",
        "web2.sgkterm.test",
        "db1.sgkterm.test",
    ] {
        assert!(body.contains(said), "{said} not in {body}");
    }
    // Return alone moves nothing.
    assert_eq!(question.submit(), Some(Role::Cancel));
    assert!(world.apply(&mut question), "{:?}", question.error);
    // The first rule fitting each, as when they arrive.
    assert_eq!(world.place("web1"), front);
    assert_eq!(world.place("web2"), front);
    assert_eq!(world.place("db1"), web);
}

#[test]
fn re_applying_chosen_rules_looks_at_them_alone() {
    let (mut world, _) = World::ruled();
    let web = world.web;
    let mut list = world.rules();
    // Only the third rule, which files the web servers in `Web`, although the
    // first one would file them in `Web/Front`.
    list.click_row(2);
    list.mark_row();
    assert_eq!(marked(&list), [2]);
    let mut question = world.opened(&list, Role::Reapply).expect("a question");
    assert!(world.apply(&mut question), "{:?}", question.error);
    assert_eq!(world.place("web1"), web);
    assert_eq!(world.place("web2"), web);
    assert_eq!(world.place("db1"), FolderId::UNSORTED);
}

#[test]
fn nothing_is_asked_when_re_applying_would_move_nothing() {
    let (mut world, _) = World::ruled();
    assert_eq!(world.organisation.file_unsorted(&world.inventory), 3);
    let mut list = world.rules();
    assert!(world.opened(&list, Role::Reapply).is_none());
    let said = world.act(&mut list, Role::Reapply);
    assert!(said.is_none());
    assert!(list.preview.as_deref().unwrap().contains("No server"));
}

#[test]
fn the_list_offers_to_re_apply_only_when_there_are_rules() {
    let world = World::new();
    let list = world.rules();
    assert!(!roles(&list).contains(&Role::Reapply));
}
