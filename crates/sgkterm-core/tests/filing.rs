// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Filing rules for discovered servers, and merging a manual server into the
//! discovered one that designates the same machine. Every name is invented.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState},
    dialog::{Dialog, Page, Role, RowList, TagOrigin, Target},
    discovery::{Access, DiscoveredServer, Discovery, Gap, Part},
    i18n::Language,
    inventory::{
        Catalog, Criterion, Duplicate, FolderId, Inventory, Jump, NewServer, Organisation,
        OrganisationError, ServerId, ServerSettings,
    },
    ssh::{Defaults, Delegation, SshConfig, route},
};
use sgkterm_core::{ssh::Secret, vault::SecretId};

const DAY: Duration = Duration::from_secs(24 * 3600);

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

/// A complete discovery of servers given as `(full name, groups)`.
fn discovery(servers: &[(&str, &[&str])]) -> Discovery {
    Discovery {
        servers: servers
            .iter()
            .map(|(name, groups)| DiscoveredServer {
                name: (*name).to_owned(),
                keys: vec![format!("ssh-ed25519 {name}")],
                groups: groups.iter().map(|group| (*group).to_owned()).collect(),
                access: Access::Verified,
            })
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
    }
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

    /// Applies a discovery as the application does.
    fn discover(&mut self, found: &Discovery, later: Duration) {
        let changes = self.inventory.apply("SGKTERM.TEST", found, now() + later);
        self.organisation.forget(&changes.forgotten);
        self.organisation
            .file_arrivals(&self.inventory, &changes.added);
    }

    fn found(&mut self, servers: &[(&str, &[&str])]) {
        self.discover(&discovery(servers), Duration::ZERO);
    }

    fn folder(&mut self, name: &str) -> FolderId {
        self.organisation.add_folder(FolderId::ROOT, name).unwrap()
    }

    fn manual(&mut self, name: &str, address: &str, folder: FolderId) -> u64 {
        self.organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: address.to_owned(),
                folder,
                ..NewServer::default()
            })
            .unwrap()
    }

    fn place_of(&self, name: &str) -> FolderId {
        self.organisation
            .folder_of(&ServerId::Discovered(name.to_owned()))
    }

    fn config(&self) -> SshConfig {
        let home = self.home.path();
        SshConfig::load(&home.join(".ssh/config"), home).unwrap()
    }

    fn defaults(&self) -> Defaults {
        Defaults {
            user: "local".to_owned(),
            home: self.home.path().to_path_buf(),
            agent: None,
            config: self.config(),
            delegation: Delegation::Never,
            directory: self.inventory.keys(),
            directory_user: Some("realmuser".to_owned()),
            catalog: Catalog::new(&self.inventory, &self.organisation),
        }
    }

    fn duplicates(&self) -> Vec<(u64, String)> {
        let config = self.config();
        self.organisation
            .duplicates(&self.inventory, |link| config.host(link))
            .into_iter()
            .map(|Duplicate { manual, discovered }| (manual, discovered))
            .collect()
    }

    fn browser_in(&self, language: Language) -> Browser {
        let defaults = self.defaults();
        let state = BrowserState {
            inventory: &self.inventory,
            organisation: &self.organisation,
            defaults: &defaults,
            running: false,
            error: None,
            ticket: true,
        };
        Browser::new(language, &state, now())
    }

    fn form(&self, action: BrowserAction) -> Option<Dialog> {
        self.browser_in(Language::English)
            .form(action, Language::English, &self.defaults())
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = Catalog::new(&self.inventory, &self.organisation);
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

    /// The dialog a button of a dialog opens over it.
    fn opened(&self, form: &Dialog, role: Role) -> Option<Dialog> {
        let catalog = Catalog::new(&self.inventory, &self.organisation);
        form.opens(role, Language::English, &catalog)
    }
}

fn group(name: &str) -> Criterion {
    Criterion::Group(name.to_owned())
}

fn named(pattern: &str) -> Criterion {
    Criterion::Name(pattern.to_owned())
}

fn roles(dialog: &Dialog) -> Vec<Role> {
    dialog.buttons.iter().map(|button| button.role).collect()
}

fn choose(form: &mut Dialog, rank: usize, option: &str) {
    // One turn more: a choice may start with nothing ticked.
    for _ in 0..=form.choices[rank].options.len() {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!("no option {option}: {:?}", form.choices[rank].options);
}

#[test]
fn rules_are_kept_in_their_order() {
    let mut world = World::new();
    let web = world.folder("web");
    let organisation = &mut world.organisation;
    let first = organisation.add_rule(group(" front "), web).unwrap();
    let second = organisation.add_rule(named("*.lab.test"), web).unwrap();
    let ids = |organisation: &Organisation| -> Vec<u64> {
        organisation.rules().iter().map(|rule| rule.id).collect()
    };
    assert_eq!(ids(organisation), [first, second]);
    assert_eq!(organisation.rules()[0].criterion, group("front"));
    organisation.raise_rules(&[second]).unwrap();
    assert_eq!(ids(organisation), [second, first]);
    // The first one stays where it is.
    organisation.raise_rules(&[second]).unwrap();
    assert_eq!(ids(organisation), [second, first]);
    organisation.remove_rules(&[second]).unwrap();
    assert_eq!(ids(organisation), [first]);
    assert_eq!(
        organisation.remove_rules(&[first, second]),
        Err(OrganisationError::NoSuchRule)
    );
    assert_eq!(ids(organisation), [first]);
    for wrong in [group(""), named("  "), group("a\nb")] {
        assert_eq!(
            organisation.add_rule(wrong, web),
            Err(OrganisationError::BadPattern)
        );
    }
    for fixed in [FolderId::ROOT, FolderId::UNSORTED] {
        assert_eq!(
            organisation.add_rule(group("x"), fixed),
            Err(OrganisationError::FixedFolder)
        );
    }
    assert_eq!(
        organisation.add_rule(group("x"), FolderId(99)),
        Err(OrganisationError::NoSuchFolder)
    );
    let file = world.home.path().join("organisation.toml");
    world.organisation.save(&file).unwrap();
    assert_eq!(Organisation::load(&file), Ok(world.organisation.clone()));
}

#[test]
fn a_server_is_filed_on_arrival_by_the_first_rule_that_fits() {
    let mut world = World::new();
    let web = world.folder("web");
    let lab = world.folder("lab");
    world.organisation.add_rule(group("Front"), web).unwrap();
    world.organisation.add_rule(named("LAB-*"), lab).unwrap();
    world.found(&[
        ("a.sgkterm.test", &["front"]),
        ("lab-b.sgkterm.test", &["front"]),
        ("lab-c.sgkterm.test", &[]),
        ("d.sgkterm.test", &["back"]),
    ]);
    assert_eq!(world.place_of("a.sgkterm.test"), web);
    assert_eq!(world.place_of("lab-b.sgkterm.test"), web);
    assert_eq!(world.place_of("lab-c.sgkterm.test"), lab);
    assert_eq!(world.place_of("d.sgkterm.test"), FolderId::UNSORTED);
}

#[test]
fn a_filed_server_never_moves_by_itself() {
    let mut world = World::new();
    let web = world.folder("web");
    let kept = world.folder("kept");
    let servers: &[(&str, &[&str])] = &[
        ("a.sgkterm.test", &["front"]),
        ("b.sgkterm.test", &["x"]),
        ("c.sgkterm.test", &["x"]),
        ("d.sgkterm.test", &["x"]),
        ("e.sgkterm.test", &["x"]),
        ("f.sgkterm.test", &["x"]),
    ];
    world.found(servers);
    world
        .organisation
        .place(&[ServerId::Discovered("a.sgkterm.test".to_owned())], kept)
        .unwrap();
    world.organisation.add_rule(group("front"), web).unwrap();
    // Neither a reading again, nor a return from the archive.
    world.discover(&discovery(&servers[1..]), DAY);
    world.discover(&discovery(servers), 2 * DAY);
    assert_eq!(world.place_of("a.sgkterm.test"), kept);
    // Nor a list of discovered servers lost and read anew.
    world.inventory = Inventory::default();
    world.discover(&discovery(servers), 3 * DAY);
    assert_eq!(world.place_of("a.sgkterm.test"), kept);
}

#[test]
fn rules_file_on_demand_what_still_waits() {
    let mut world = World::new();
    let web = world.folder("web");
    // Its groups could not be read when it arrived.
    let mut partial = discovery(&[("a.sgkterm.test", &[]), ("b.sgkterm.test", &["front"])]);
    partial.gaps = vec![Gap::Cut(Part::HostGroups)];
    world.discover(&partial, Duration::ZERO);
    world.organisation.add_rule(group("front"), web).unwrap();
    world.found(&[
        ("a.sgkterm.test", &["front"]),
        ("b.sgkterm.test", &["front"]),
    ]);
    // Known already: only asking files them.
    assert_eq!(world.place_of("a.sgkterm.test"), FolderId::UNSORTED);
    world
        .organisation
        .add_tag(
            &[ServerId::Discovered("a.sgkterm.test".to_owned())],
            "noted",
        )
        .unwrap();
    assert_eq!(world.organisation.file_unsorted(&world.inventory), 2);
    assert_eq!(world.place_of("a.sgkterm.test"), web);
    assert_eq!(world.place_of("b.sgkterm.test"), web);
    assert_eq!(world.organisation.file_unsorted(&world.inventory), 0);
}

#[test]
fn a_rule_follows_its_folder_up_and_goes_with_the_last() {
    let mut world = World::new();
    let top = world.folder("top");
    let low = world.organisation.add_folder(top, "low").unwrap();
    world.organisation.add_rule(group("a"), low).unwrap();
    world.organisation.remove_folder(low).unwrap();
    assert_eq!(world.organisation.rules()[0].folder, top);
    // Filing at the top would file nothing.
    world.organisation.remove_folder(top).unwrap();
    assert!(world.organisation.rules().is_empty());
}

#[test]
fn a_manual_server_naming_a_discovered_one_is_a_duplicate() {
    let mut world = World::new();
    fs::write(
        world.home.path().join(".ssh/config"),
        "Host linked\n  HostName e.sgkterm.test\n",
    )
    .unwrap();
    world.found(&[
        ("a.sgkterm.test", &[]),
        ("b.sgkterm.test", &[]),
        ("c.sgkterm.test", &[]),
        ("c.other.test", &[]),
        ("e.sgkterm.test", &[]),
    ]);
    let full = world.manual("full", "A.SGKterm.Test", FolderId::ROOT);
    let short = world.manual("short", "b", FolderId::ROOT);
    // Borne by two: not guessed. Another domain: not the same machine.
    world.manual("two", "c", FolderId::ROOT);
    world.manual("elsewhere", "a.other.test", FolderId::ROOT);
    world.manual("address", "192.0.2.1", FolderId::ROOT);
    let linked = world
        .organisation
        .add_server(NewServer {
            name: "linked".to_owned(),
            link: Some("linked".to_owned()),
            ..NewServer::default()
        })
        .unwrap();
    assert_eq!(
        world.duplicates(),
        [
            (full, "a.sgkterm.test".to_owned()),
            (short, "b.sgkterm.test".to_owned()),
            (linked, "e.sgkterm.test".to_owned()),
        ]
    );
    // Refused, it is not proposed again.
    world
        .organisation
        .refuse_merge(full, "A.sgkterm.test")
        .unwrap();
    assert_eq!(world.duplicates().len(), 2);
    let file = world.home.path().join("organisation.toml");
    world.organisation.save(&file).unwrap();
    assert_eq!(Organisation::load(&file), Ok(world.organisation.clone()));
    world.organisation.remove_server(full).unwrap();
    assert_eq!(world.duplicates().len(), 2);
}

#[test]
fn a_merge_keeps_what_the_manual_server_had() {
    let mut world = World::new();
    world.found(&[("db.sgkterm.test", &["databases"])]);
    let prod = world.folder("prod");
    let old = world
        .organisation
        .add_server(NewServer {
            name: "Main database".to_owned(),
            address: "db".to_owned(),
            folder: prod,
            tags: vec!["critical".to_owned()],
            settings: ServerSettings {
                user: Some("dba".to_owned()),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let found = ServerId::Discovered("db.sgkterm.test".to_owned());
    world
        .organisation
        .add_tag(std::slice::from_ref(&found), "noted")
        .unwrap();
    world
        .organisation
        .set_settings(
            &found,
            ServerSettings {
                user: Some("noted".to_owned()),
                port: Some(2222),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    // Another server crosses it, and so does a folder.
    let jump = Jump::Server {
        server: ServerId::Manual(old),
        user: None,
        port: None,
    };
    world.manual("behind", "behind.test", FolderId::ROOT);
    world
        .organisation
        .set_folder_settings(
            prod,
            ServerSettings {
                jumps: Some(vec![jump]),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    world.organisation.merge(old, "db.sgkterm.test").unwrap();
    assert!(world.organisation.server(old).is_none());
    let note = world.organisation.note("db.sgkterm.test").unwrap();
    assert_eq!(note.folder, prod);
    assert_eq!(note.tags, ["critical", "noted"]);
    assert_eq!(note.aliases, ["Main database"]);
    // What the manual server set wins; the rest stays.
    assert_eq!(note.settings.user.as_deref(), Some("dba"));
    assert_eq!(note.settings.port, Some(2222));
    assert_eq!(
        world.organisation.folder_settings(prod).unwrap().jumps,
        Some(vec![Jump::Server {
            server: found,
            user: None,
            port: None
        }])
    );
    // Its old name still designates it, opened with the keys of the directory.
    let hop = route("main database", "", "", &world.defaults())
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(hop.account(), "dba@db.sgkterm.test:2222");
    assert_eq!(hop.directory_keys, ["ssh-ed25519 db.sgkterm.test"]);
    // A server merged once is not proposed for another merge.
    world.manual("again", "db.sgkterm.test", FolderId::ROOT);
    assert!(world.duplicates().is_empty());
    assert_eq!(
        world.organisation.merge(old, "db.sgkterm.test"),
        Err(OrganisationError::NoSuchServer)
    );
}

#[test]
fn a_linked_server_stays_linked_once_merged() {
    let mut world = World::new();
    fs::write(
        world.home.path().join(".ssh/config"),
        "Host old\n  HostName web.sgkterm.test\n  User deploy\n  Port 2222\n",
    )
    .unwrap();
    world.found(&[("web.sgkterm.test", &[])]);
    let old = world
        .organisation
        .add_server(NewServer {
            name: "old".to_owned(),
            link: Some("old".to_owned()),
            ..NewServer::default()
        })
        .unwrap();
    world.organisation.merge(old, "web.sgkterm.test").unwrap();
    for written in ["web.sgkterm.test", "old"] {
        let hop = route(written, "", "", &world.defaults())
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(hop.account(), "deploy@web.sgkterm.test:2222", "{written}");
    }
}

#[test]
fn rules_are_added_from_their_list_and_applied() {
    let mut world = World::new();
    world.found(&[("a.sgkterm.test", &["front"])]);
    let web = world.folder("web");
    let form = world.form(BrowserAction::Rules).unwrap();
    // Nothing to order yet.
    assert_eq!(roles(&form), [Role::AddRule, Role::Cancel]);
    assert!(form.table.is_none());

    let mut rule = world.opened(&form, Role::AddRule).unwrap();
    choose(&mut rule, 0, "Those of a directory group");
    choose(&mut rule, 1, "front (1)");
    choose(&mut rule, 2, "web");
    assert!(world.apply(&mut rule), "{:?}", rule.error);
    assert_eq!(world.place_of("a.sgkterm.test"), web);

    // Put back among those waiting, it is filed on request.
    let back = ServerId::Discovered("a.sgkterm.test".to_owned());
    world
        .organisation
        .place(&[back], FolderId::UNSORTED)
        .unwrap();
    let mut form = world.form(BrowserAction::Rules).unwrap();
    assert_eq!(world.act(&mut form, Role::FileNow), None);
    assert!(form.preview.as_deref().unwrap().contains('1'));
    assert_eq!(world.place_of("a.sgkterm.test"), web);
}

#[test]
fn a_rule_needs_a_folder_of_the_user() {
    let world = World::new();
    assert!(world.form(BrowserAction::AddRule).is_none());
    let form = world.form(BrowserAction::Rules).unwrap();
    assert!(form.body.len() > 1, "{:?}", form.body);
}

#[test]
fn a_duplicate_is_proposed_with_what_the_merge_changes() {
    let mut world = World::new();
    world.found(&[("db.sgkterm.test", &[])]);
    assert!(world.form(BrowserAction::Duplicates).is_none());
    // By its short name, which says nothing of the account of the realm.
    let old = world.manual("database", "db", FolderId::ROOT);
    for language in Language::ALL {
        let browser = world.browser_in(language);
        assert!(
            browser
                .buttons
                .iter()
                .any(|button| button.action == BrowserAction::Duplicates
                    && button.label.contains('1'))
        );
        let form = browser
            .form(BrowserAction::Duplicates, language, &world.defaults())
            .unwrap();
        let body = form.body.join(" ");
        // Both, and the accounts before and after.
        for expected in ["database", "db.sgkterm.test", "local", "realmuser"] {
            assert!(body.contains(expected), "{expected} not in {body}");
        }
        assert_eq!(roles(&form), [Role::Accept, Role::KeepApart, Role::Cancel]);
    }
    let mut form = world.form(BrowserAction::Duplicates).unwrap();
    // Return alone merges nothing.
    assert_eq!(form.submit(), Some(Role::Cancel));
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert!(world.organisation.server(old).is_none());
    assert!(world.form(BrowserAction::Duplicates).is_none());

    world.found(&[("db.sgkterm.test", &[]), ("www.sgkterm.test", &[])]);
    world.manual("front", "www.sgkterm.test", FolderId::ROOT);
    let mut form = world.form(BrowserAction::Duplicates).unwrap();
    world.act(&mut form, Role::KeepApart);
    assert!(world.form(BrowserAction::Duplicates).is_none());
    assert_eq!(world.organisation.servers().count(), 1);
}

#[test]
fn what_follows_a_form_is_said_by_it() {
    let mut world = World::new();
    world.folder("web");
    world.found(&[("db.sgkterm.test", &[])]);
    world.manual("db", "db.sgkterm.test", FolderId::ROOT);
    let followed = |action, role| world.form(action).unwrap().followed_by(role);
    assert_eq!(
        followed(BrowserAction::Duplicates, Role::Accept),
        Some(BrowserAction::Duplicates)
    );
    for action in [
        BrowserAction::Rules,
        BrowserAction::AddRule,
        BrowserAction::NewFolder,
    ] {
        assert_eq!(followed(action, Role::Accept), None);
    }
    assert_eq!(followed(BrowserAction::Duplicates, Role::Cancel), None);
}

/// Web servers of two groups, one of them filed already.
fn grouped() -> World {
    let mut world = World::new();
    world.found(&[
        ("web1.sgkterm.test", &["front", "all"]),
        ("web2.sgkterm.test", &["front", "all"]),
        ("db1.sgkterm.test", &["databases", "all"]),
    ]);
    let kept = world.folder("kept");
    world
        .organisation
        .place(
            &[ServerId::Discovered("web1.sgkterm.test".to_owned())],
            kept,
        )
        .unwrap();
    world
}

#[test]
fn a_rule_asks_what_to_match_then_only_what_that_needs() {
    let world = grouped();
    let mut rule = world.form(BrowserAction::AddRule).unwrap();
    // What to match, the group, the folder.
    assert_eq!(
        rule.widgets(),
        [Target::Choice(0), Target::Choice(1), Target::Choice(2)]
    );
    assert_eq!(
        rule.choices[1].options,
        ["all (3)", "databases (1)", "front (2)"]
    );
    assert_eq!(rule.target(), Target::Choice(0));
    rule.next();
    assert_eq!(rule.target(), Target::Choice(1));
    choose(&mut rule, 0, "Those whose name matches a pattern");
    assert_eq!(
        rule.widgets(),
        [Target::Choice(0), Target::Field(0), Target::Choice(2)]
    );
    rule.focus(Target::Choice(0));
    rule.next();
    assert_eq!(rule.target(), Target::Field(0));
    rule.next();
    assert_eq!(rule.target(), Target::Choice(2));
    rule.next();
    assert!(matches!(rule.target(), Target::Button(0)));
    // The example says how a pattern is written.
    assert!(rule.fields[0].hint.as_deref().unwrap().contains("web*"));
}

#[test]
fn a_rule_shows_which_servers_it_matches() {
    let world = grouped();
    let mut rule = world.form(BrowserAction::AddRule).unwrap();
    let said = |rule: &Dialog| rule.preview.clone().unwrap();
    // No group chosen yet matches nothing.
    assert!(!said(&rule).contains("web1"));
    choose(&mut rule, 1, "all (3)");
    // Three servers, two of them still to file.
    assert!(said(&rule).contains('3') && said(&rule).contains('2'));
    choose(&mut rule, 1, "front (2)");
    let preview = said(&rule);
    assert!(
        preview.contains("web1") && preview.contains("web2"),
        "{preview}"
    );
    assert!(!preview.contains("db1"), "{preview}");
    choose(&mut rule, 0, "Those whose name matches a pattern");
    // Nothing typed matches nothing yet.
    assert!(!said(&rule).contains("web1"));
    rule.focus(Target::Field(0));
    rule.field_mut().unwrap().insert("db*");
    rule.edited();
    assert!(said(&rule).contains("db1") && !said(&rule).contains("web1"));
    let listed: std::collections::BTreeSet<String> = Language::ALL
        .iter()
        .map(|&language| {
            let browser = world.browser_in(language);
            let form = browser
                .form(BrowserAction::AddRule, language, &world.defaults())
                .unwrap();
            form.preview.unwrap()
        })
        .collect();
    assert_eq!(listed.len(), 3);
}

#[test]
fn without_any_known_group_a_rule_matches_names() {
    let mut world = World::new();
    world.folder("web");
    let rule = world.form(BrowserAction::AddRule).unwrap();
    assert_eq!(rule.choices[0].options.len(), 1);
    assert_eq!(
        rule.widgets(),
        [Target::Choice(0), Target::Field(0), Target::Choice(2)]
    );
}

fn groups(names: &[&str]) -> Criterion {
    Criterion::Groups(names.iter().map(|name| (*name).to_owned()).collect())
}

#[test]
fn a_rule_of_several_groups_takes_what_is_in_any_of_them() {
    let mut world = World::new();
    let web = world.folder("web");
    world
        .organisation
        .add_rule(groups(&[" front ", "Databases", "FRONT"]), web)
        .unwrap();
    // Trimmed, and each once.
    assert_eq!(
        world.organisation.rules()[0].criterion,
        groups(&["front", "Databases"])
    );
    world.found(&[
        ("web.sgkterm.test", &["front"]),
        ("db.sgkterm.test", &["databases"]),
        ("mail.sgkterm.test", &["mail"]),
    ]);
    assert_eq!(world.place_of("web.sgkterm.test"), web);
    assert_eq!(world.place_of("db.sgkterm.test"), web);
    assert_eq!(world.place_of("mail.sgkterm.test"), FolderId::UNSORTED);
    for refused in [groups(&[]), groups(&["front", " "])] {
        assert_eq!(
            world.organisation.add_rule(refused, web),
            Err(OrganisationError::BadPattern)
        );
    }
}

#[test]
fn one_group_is_written_as_before_and_several_ask_for_a_newer_file() {
    let mut world = World::new();
    let web = world.folder("web");
    let file = world.home.path().join("servers.toml");
    world
        .organisation
        .add_rule(groups(&["front"]), web)
        .unwrap();
    assert_eq!(world.organisation.rules()[0].criterion, group("front"));
    world.organisation.save(&file).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("version = 1\n"), "{written}");
    assert_eq!(Organisation::load(&file).unwrap(), world.organisation);

    world
        .organisation
        .add_rule(groups(&["front", "databases"]), web)
        .unwrap();
    world.organisation.save(&file).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("version = 10\n"), "{written}");
    assert_eq!(Organisation::load(&file).unwrap(), world.organisation);
}

#[test]
fn several_groups_are_ticked_in_the_list_of_one_rule() {
    let mut world = grouped();
    let mut rule = world.form(BrowserAction::AddRule).unwrap();
    // Nothing to save while no group is ticked.
    choose(&mut rule, 2, "kept");
    assert!(!world.apply(&mut rule));
    rule.open_choice(1);
    rule.pick(1, 1);
    rule.pick(1, 2);
    // The list stays open, to tick another.
    assert!(rule.opened().is_some());
    assert!(rule.choices[1].ticked(1) && rule.choices[1].ticked(2));
    assert!(!rule.choices[1].ticked(0));
    assert_eq!(rule.choices[1].chosen_text(), "databases (1), front (2)");
    let preview = rule.preview.clone().unwrap();
    assert!(
        preview.contains("db1") && preview.contains("web2"),
        "{preview}"
    );
    // A second pick takes the tick off.
    rule.pick(1, 2);
    assert!(!rule.choices[1].ticked(2));
    rule.pick(1, 2);
    assert!(rule.close_choice());
    // The arrows do not undo what several ticks said.
    rule.cycle_choice(1, true);
    assert_eq!(rule.choices[1].chosen_text(), "databases (1), front (2)");
    assert!(world.apply(&mut rule), "{:?}", rule.error);
    assert_eq!(
        world.organisation.rules()[0].criterion,
        groups(&["databases", "front"])
    );
    // Edited, it comes with its groups ticked.
    let mut list = world.form(BrowserAction::Rules).unwrap();
    list.click_row(0);
    assert!(
        list.table_rows()[0].cells[2].contains("databases, front"),
        "{:?}",
        list.table_rows()
    );
    let edited = world.opened(&list, Role::EditRule).unwrap();
    assert_eq!(edited.choices[1].chosen_text(), "databases (1), front (2)");
}

#[test]
fn adding_a_rule_is_not_offered_while_there_is_no_folder() {
    let mut world = World::new();
    let mut form = world.form(BrowserAction::Rules).unwrap();
    assert_eq!(roles(&form), [Role::AddRule, Role::Cancel]);
    assert!(form.buttons[0].disabled && !form.buttons[1].disabled);
    assert_eq!(form.main_role(), None);
    // The keyboard passes over it.
    assert_eq!(form.target(), Target::Button(1));
    form.next();
    assert_eq!(form.target(), Target::Button(1));
    form.previous();
    assert_eq!(form.target(), Target::Button(1));
    form.focus(Target::Button(0));
    assert_eq!(form.target(), Target::Button(1));
    world.folder("web");
    let form = world.form(BrowserAction::Rules).unwrap();
    assert!(form.buttons.iter().all(|button| !button.disabled));
}

#[test]
fn a_rule_giving_tags_is_made_over_its_own_list() {
    let mut world = World::new();
    world.found(&[("web1.sgkterm.test", &["front"])]);
    let list = world.form(BrowserAction::TagRules).unwrap();
    let form = list
        .opens(
            Role::AddRule,
            Language::English,
            &Catalog::new(&world.inventory, &world.organisation),
        )
        .unwrap();
    assert_eq!(
        form.widgets(),
        [Target::Choice(0), Target::Choice(1), Target::Tags]
    );
}

#[test]
fn the_page_says_where_each_tag_comes_from() {
    let mut world = World::new();
    world.found(&[("web1.sgkterm.test", &["front"])]);
    let id = ServerId::Discovered("web1.sgkterm.test".to_owned());
    world
        .organisation
        .set_tags(&id, &["mine".to_owned(), "shared".to_owned()])
        .unwrap();
    world
        .organisation
        .add_tag_rule(
            Criterion::Group("front".to_owned()),
            &["shared".to_owned(), "public".to_owned()],
        )
        .unwrap();
    let sheet = world.browser_in(Language::English).sheet().unwrap();
    let said: Vec<(&str, TagOrigin)> = sheet
        .tags
        .iter()
        .map(|tag| (tag.name.as_str(), tag.origin))
        .collect();
    assert_eq!(
        said,
        [
            ("mine", TagOrigin::Server),
            ("shared", TagOrigin::Server),
            ("public", TagOrigin::Rule),
            ("front", TagOrigin::Group),
        ]
    );
}

#[test]
fn the_form_of_a_server_asks_in_pages() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    world.manual("web-lab", "lab.sgkterm.test", folder);
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    assert_eq!(form.page(), Some(Page::General));
    assert_eq!(form.widgets()[0], Target::Pages);
    assert_eq!(form.own_settings(Page::Connection), 0);

    form.turn_page(true);
    assert_eq!(form.page(), Some(Page::Connection));
    let port = form.widgets()[2];
    form.focus(port);
    form.field_mut().unwrap().insert("none");
    assert!(form.is_own(port));
    assert_eq!(form.own_settings(Page::Connection), 1);

    // A refused value is shown where it is.
    form.show_page(Page::Session);
    let mut organisation = world.organisation.clone();
    let catalog = Catalog::new(&world.inventory, &organisation);
    assert!(!form.apply(Language::English, &catalog, &mut organisation));
    assert_eq!(form.page(), Some(Page::Connection));

    form.inherit_again(port);
    assert_eq!(form.own_settings(Page::Connection), 0);
}

#[test]
fn every_setting_has_its_page() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    world.manual("web-lab", "lab.sgkterm.test", folder);
    for action in [BrowserAction::EditServer, BrowserAction::EditFolder] {
        let mut browser = world.browser_in(Language::English);
        let defaults = world.defaults();
        // The row the action is for.
        let mut form = (0..6)
            .find_map(|row| {
                browser.select_row(row);
                browser.form(action, Language::English, &defaults)
            })
            .unwrap_or_else(|| panic!("{action:?}"));
        let mut asked = Vec::new();
        for page in Page::ALL {
            form.show_page(page);
            asked.extend(
                form.widgets()
                    .into_iter()
                    .filter(|target| !matches!(target, Target::Pages | Target::Button(_))),
            );
        }
        let held = form.fields.len() + form.choices.len() + form.toggles.len();
        assert_eq!(
            asked.len(),
            // Besides, what adds a variable and what adds a command.
            held + usize::from(form.tags.is_some()) + 2,
            "{action:?}"
        );
    }
}

#[test]
fn variables_and_commands_are_asked_one_a_line() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    let server = world.manual("web-lab", "lab.sgkterm.test", folder);
    let type_in = |form: &mut Dialog, rank: usize, text: &str| {
        form.focus(Target::Field(rank));
        form.field_mut().unwrap().insert(text);
    };
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    form.show_page(Page::Session);
    assert!(form.rows(RowList::Variables).is_empty());
    form.add_row(RowList::Variables);
    let name = form.rows(RowList::Variables)[0];
    assert_eq!(form.target(), Target::Field(name));
    type_in(&mut form, name, "LANG");
    type_in(&mut form, name + 1, "C");
    for command in ["cd /tmp", "ls; id"] {
        form.add_row(RowList::Commands);
        let row = *form.rows(RowList::Commands).last().unwrap();
        type_in(&mut form, row, command);
    }
    assert_eq!(form.own_settings(Page::Session), 2);
    assert!(world.apply(&mut form), "{:?}", form.error);
    let held = world.organisation.server(server).unwrap().settings.clone();
    assert_eq!(held.env.as_deref(), Some("LANG=C"));
    assert_eq!(held.script.as_deref(), Some("cd /tmp\nls; id"));
    let defaults = world.defaults();
    let opening = sgkterm_core::ssh::destination("web-lab", "", "", &defaults).unwrap();
    assert_eq!(opening.script, ["cd /tmp", "ls; id"]);

    // They come back as lines, and a line can be taken off.
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    let rows = form.rows(RowList::Commands);
    assert_eq!(rows.len(), 2);
    form.remove_row(rows[0]);
    assert!(world.apply(&mut form), "{:?}", form.error);
    let held = &world.organisation.server(server).unwrap().settings;
    assert_eq!(held.script.as_deref(), Some("ls; id"));

    // A semicolon would make two variables of one.
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    let name = form.rows(RowList::Variables)[0];
    type_in(&mut form, name + 1, ";D=1");
    assert!(!world.apply(&mut form));

    // The box takes nothing, from above either.
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    form.show_page(Page::Session);
    form.toggle_option(1);
    assert!(!form.widgets().contains(&Target::AddRow(RowList::Commands)));
    assert!(world.apply(&mut form), "{:?}", form.error);
    let held = &world.organisation.server(server).unwrap().settings;
    assert_eq!(held.script.as_deref(), Some(""));
}

/// Types the account the form connects with.
fn name_account(form: &mut Dialog, account: &str) {
    let rank = form.fields.iter().position(|f| f.label == "Account");
    form.focus(Target::Field(rank.unwrap()));
    form.field_mut().unwrap().insert(account);
}

#[test]
fn a_form_says_what_the_vault_already_keeps() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    let server = world.manual("web-lab", "lab.sgkterm.test", folder);
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    // The account is the one of the connection: it is asked once.
    name_account(&mut form, "bob");
    assert!(
        form.kept_note(Language::English)
            .unwrap()
            .contains("closed")
    );
    let id = SecretId::Inventory {
        place: format!("manual:{server}"),
        account: "bob".to_owned(),
    };
    form.set_kept(Vec::new());
    assert_eq!(form.kept_here(), None);
    assert_eq!(form.erasable(), []);
    form.set_kept(vec![id.clone()]);
    assert_eq!(form.erasable(), std::slice::from_ref(&id));
    // Closed, what was noted is said, and can still be erased.
    form.set_noted(Some(vec![id.clone()]));
    assert!(form.offers_vault());
    assert_eq!(form.erasable(), [id]);
    let said = form.kept_note(Language::English).unwrap();
    assert!(
        said.contains("last opening") && said.contains("already") && said.contains("bob"),
        "{said}"
    );
}

/// A password kept for another account than the one connected with is said,
/// and can be erased.
#[test]
fn a_password_of_another_account_is_not_left_unseen() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    let server = world.manual("web-lab", "lab.sgkterm.test", folder);
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    let id = SecretId::Inventory {
        place: format!("manual:{server}"),
        account: "carol".to_owned(),
    };
    form.set_noted(Some(vec![id.clone()]));
    assert_eq!(form.kept_here(), None);
    assert_eq!(form.erasable(), [id]);
    assert!(!form.holds_password());
    let said = form.kept_note(Language::English).unwrap();
    assert!(
        said.contains("carol") && said.contains("it is not sent"),
        "{said}"
    );
}

/// Erasing is part of the edit: nothing is lost by giving the edit up.
#[test]
fn a_password_is_erased_only_once_the_form_is_saved() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    let server = world.manual("web-lab", "lab.sgkterm.test", folder);
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    name_account(&mut form, "bob");
    let id = SecretId::Inventory {
        place: format!("manual:{server}"),
        account: "bob".to_owned(),
    };
    form.set_noted(Some(vec![id.clone()]));
    assert_eq!(form.own_settings(Page::Access), 1);
    assert!(!form.writes_vault());
    form.toggle_erase(&id);
    assert!(form.will_erase(&id));
    assert!(form.writes_vault());
    assert_eq!(form.own_settings(Page::Access), 0);
    let said = form.kept_note(Language::English).unwrap();
    assert!(said.contains("on saving"), "{said}");
    // Thought better of.
    form.toggle_erase(&id);
    assert!(!form.writes_vault());
    form.toggle_erase(&id);
    // Nothing is handed over until the form is applied.
    assert!(form.passwords_to_erase().is_empty());
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(form.passwords_to_erase(), [id]);
}

/// A password typed counts as one set, as soon as it is.
#[test]
fn a_password_typed_marks_its_page() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    world.manual("web-lab", "lab.sgkterm.test", folder);
    let mut form = world.form(BrowserAction::EditServer).unwrap();
    assert_eq!(form.own_settings(Page::Access), 0);
    let secret = form.fields.iter().position(|f| f.input.masked).unwrap();
    form.focus(Target::Field(secret));
    form.field_mut().unwrap().insert("open");
    assert_eq!(form.own_settings(Page::Access), 1);
}

#[test]
fn variables_are_inherited_one_by_one() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    world.manual("web-lab", "lab.sgkterm.test", folder);
    let set = |world: &mut World, id, line: &str| {
        let settings = ServerSettings {
            env: Some(line.to_owned()),
            ..ServerSettings::default()
        };
        world.organisation.set_folder_settings(id, settings)
    };
    set(&mut world, folder, "EDITOR=vim; LANG=C").unwrap();
    let defaults = world.defaults();
    let opening = sgkterm_core::ssh::destination("web-lab", "", "", &defaults).unwrap();
    assert_eq!(
        opening.env,
        [
            ("EDITOR".to_owned(), "vim".to_owned()),
            ("LANG".to_owned(), "C".to_owned())
        ]
    );
    for refused in ["1X=a", "NOVALUE", "A B=c", "=x"] {
        assert!(set(&mut world, folder, refused).is_err(), "{refused}");
    }
}

#[test]
fn a_password_is_kept_for_a_folder_and_an_account() {
    let mut world = World::new();
    let folder = world.folder("Lab");
    let server = world.manual("web-lab", "lab.sgkterm.test", folder);
    let opening = sgkterm_core::ssh::destination("bob@web-lab", "", "", &world.defaults()).unwrap();
    let places = [format!("manual:{server}"), format!("folder:{}", folder.0)];
    let wanted: Vec<SecretId> = places
        .into_iter()
        .map(|place| SecretId::Inventory {
            place,
            account: "bob".to_owned(),
        })
        .collect();
    assert_eq!(opening.route.last().unwrap().shared[..2], wanted[..]);

    let mut browser = world.browser_in(Language::English);
    let defaults = world.defaults();
    let mut form = (0..6)
        .find_map(|row| {
            browser.select_row(row);
            browser
                .form(BrowserAction::EditFolder, Language::English, &defaults)
                .filter(|form| form.fields.iter().any(|f| f.input.text() == "Lab"))
        })
        .unwrap();
    name_account(&mut form, "bob");
    form.show_page(Page::Access);
    let typed = |form: &mut Dialog, rank: usize, text: &str| {
        let secrets: Vec<usize> = (0..form.fields.len()).collect();
        form.focus(Target::Field(secrets[rank]));
        form.field_mut().unwrap().insert(text);
    };
    let password = form
        .fields
        .iter()
        .position(|field| field.input.masked)
        .unwrap();
    assert!(!form.holds_password());
    typed(&mut form, password, "open");
    assert!(form.holds_password());
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(
        form.password_to_keep(),
        Some((wanted[1].clone(), Secret::from("open")))
    );
}
