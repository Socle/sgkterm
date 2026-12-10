// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Identities in the forms: the default and offered ones of a server or a
//! folder, and the window where they are made. Every name is invented.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    browser::{Browser, BrowserAction, BrowserState, Zone},
    dialog::{Dialog, Role, Target},
    i18n::Language,
    inventory::{
        Catalog, FolderId, Identity, IdentityScope, Inventory, MethodGroup, NewServer,
        Organisation, ServerId, ServerSettings,
    },
    ssh::{Defaults, Delegation, SshConfig},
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

    fn form(&self, browser: &Browser, action: BrowserAction) -> Dialog {
        browser
            .form(action, Language::English, &self.defaults())
            .expect("a form")
    }

    fn apply(&mut self, form: &mut Dialog) -> bool {
        let catalog = self.catalog();
        form.apply(Language::English, &catalog, &mut self.organisation)
    }

    fn server(&mut self, name: &str, settings: ServerSettings) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                settings,
                ..NewServer::default()
            })
            .unwrap();
        ServerId::Manual(id)
    }
}

fn search(browser: &mut Browser, text: &str) {
    browser.focus(Zone::Search);
    let field = browser.search_mut().unwrap();
    field.select_all();
    field.insert(text);
    browser.searched();
}

fn fill(form: &mut Dialog, label: &str, text: &str) {
    let rank = form
        .fields
        .iter()
        .position(|field| field.label == label)
        .unwrap_or_else(|| panic!("no field {label}"));
    form.focus(Target::Field(rank));
    let field = form.field_mut().unwrap();
    field.select_all();
    field.backspace();
    field.insert(text);
}

fn choose(form: &mut Dialog, label: &str, option: &str) {
    let rank = form
        .choices
        .iter()
        .position(|choice| choice.label == label)
        .unwrap_or_else(|| panic!("no choice {label}"));
    let count = form.choices[rank].options.len();
    for _ in 0..count {
        if form.choices[rank].chosen_text() == option {
            return;
        }
        form.cycle_choice(rank, true);
    }
    panic!(
        "no option {option} of {label}: {:?}",
        form.choices[rank].options
    );
}

fn has_choice(form: &Dialog, label: &str) -> bool {
    form.choices.iter().any(|choice| choice.label == label)
}

fn identity(name: &str, user: &str) -> Identity {
    Identity {
        name: name.to_owned(),
        user: Some(user.to_owned()),
        ..Identity::default()
    }
}

#[test]
fn without_identity_the_forms_still_offer_the_way_to_make_one() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    let form = world.form(&browser, BrowserAction::EditServer);
    // Nothing to choose from yet, but the default is there, and the window of
    // the identities.
    assert_eq!(
        form.choices
            .iter()
            .find(|choice| choice.label == "Default identity")
            .unwrap()
            .options,
        ["Inherited"]
    );
    assert!(!has_choice(&form, "Identities offered"));
    assert!(
        form.buttons
            .iter()
            .any(|b| b.role == Role::ManageIdentities)
    );
}

#[test]
fn the_identities_are_managed_from_a_server_and_chosen_once_made() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let language = Language::English;
    let id = world
        .organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder,
            ..NewServer::default()
        })
        .unwrap();
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut parent = world.form(&browser, BrowserAction::EditServer);
    let list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    // Defined for the server alone, unless chosen otherwise.
    assert_eq!(
        child
            .choices
            .iter()
            .find(|choice| choice.label == "Defined for")
            .unwrap()
            .chosen_text(),
        "Server web"
    );
    fill(&mut child, "Name", "alice");
    fill(&mut child, "Account", "alice");
    assert!(world.apply(&mut child), "{:?}", child.error);
    // Back to the server: the identity is there to be chosen.
    parent.resume(&list, language, &world.catalog());
    choose(&mut parent, "Default identity", "alice");
    assert!(world.apply(&mut parent), "{:?}", parent.error);
    assert_eq!(
        world
            .organisation
            .server(id)
            .unwrap()
            .settings
            .identity
            .as_deref(),
        Some("alice")
    );
}

#[test]
fn a_password_goes_with_the_identity_under_its_number_alone() {
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let language = Language::English;
    let mut browser = world.browser();
    browser.select_row(2);
    let parent = world.form(&browser, BrowserAction::EditFolder);
    let list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .unwrap();
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut child, "Name", "Alice");
    fill(&mut child, "Account", "alice");
    fill(&mut child, "Password", "not-a-real-password");
    assert!(world.apply(&mut child), "{:?}", child.error);
    let number = world
        .organisation
        .identity_id(Some(folder), "Alice")
        .unwrap();
    let (kept, _) = child.password_to_keep().expect("a password to keep");
    // Neither the name nor the account is in it: changing them loses nothing.
    assert_eq!(
        kept,
        SecretId::Inventory {
            place: format!("identity:{number}"),
            account: String::new(),
        }
    );
    // Local to the folder it was made from.
    assert_eq!(
        world.organisation.folder_identities(folder).unwrap().len(),
        1
    );
}

#[test]
fn what_the_vault_keeps_for_an_identity_goes_when_it_does() {
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let sub = world.organisation.add_folder(folder, "deeper").unwrap();
    world
        .organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    world
        .organisation
        .add_folder_identity(sub, identity("local", "operator"))
        .unwrap();
    let alice = world.organisation.identity_id(None, "alice").unwrap();
    let local = world.organisation.identity_id(Some(sub), "local").unwrap();
    let held = |id: u64| SecretId::Inventory {
        place: format!("identity:{id}"),
        account: String::new(),
    };
    let language = Language::English;
    // Deleting the identity erases its password; it needs the vault open.
    let list = world.form(&world.browser(), BrowserAction::Identities);
    let mut list = list;
    list.click_row(0);
    let mut form = list
        .opens(Role::RemoveRule, language, &world.catalog())
        .unwrap();
    assert!(form.may_erase_identities());
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(form.passwords_to_erase(), [held(alice)]);
    // So does deleting the folder that holds one.
    let mut browser = world.browser();
    browser.select_row(3);
    let mut form = world.form(&browser, BrowserAction::DeleteFolder);
    assert!(form.may_erase_identities());
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(form.passwords_to_erase(), [held(local)]);
}

#[test]
fn a_password_needs_an_account() {
    let mut world = World::new();
    let list = world.form(&world.browser(), BrowserAction::Identities);
    let mut form = list
        .opens(Role::AddRule, Language::English, &world.catalog())
        .unwrap();
    fill(&mut form, "Name", "alice");
    fill(&mut form, "Password", "not-a-real-password");
    assert!(!world.apply(&mut form));
    assert!(form.error.is_some());
    assert!(world.organisation.identities().is_empty());
}

#[test]
fn opening_with_an_identity_when_there_is_none_leads_to_making_one() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    assert!(
        browser
            .buttons
            .iter()
            .any(|b| b.action == BrowserAction::OpenAs)
    );
    let form = world.form(&browser, BrowserAction::OpenAs);
    assert!(has_choice(&form, "Defined for"));
}

#[test]
fn a_server_chooses_its_default_and_its_offered_identities() {
    let mut world = World::new();
    for name in ["alice", "rescue", "bob"] {
        world
            .organisation
            .add_identity(identity(name, name))
            .unwrap();
    }
    let id = world.server("web", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut form = world.form(&browser, BrowserAction::EditServer);
    assert_eq!(
        form.choices
            .iter()
            .find(|choice| choice.label == "Default identity")
            .unwrap()
            .options,
        ["Inherited", "alice", "bob", "rescue"]
    );
    choose(&mut form, "Default identity", "bob");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let ServerId::Manual(id) = id else {
        unreachable!()
    };
    let settings = &world.organisation.server(id).unwrap().settings;
    assert_eq!(settings.identity.as_deref(), Some("bob"));
}

#[test]
fn a_folder_has_the_same_choices() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let mut browser = world.browser();
    browser.select_row(2);
    let mut form = world.form(&browser, BrowserAction::EditFolder);
    choose(&mut form, "Default identity", "alice");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(
        world
            .organisation
            .folder_settings(folder)
            .unwrap()
            .identity
            .as_deref(),
        Some("alice")
    );
}

#[test]
fn a_form_left_as_it_is_keeps_identities_even_those_that_are_gone() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    world.server(
        "web",
        ServerSettings {
            identity: Some("gone".to_owned()),
            ..ServerSettings::default()
        },
    );
    let before = world.organisation.clone();
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut form = world.form(&browser, BrowserAction::EditServer);
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation, before);
}

#[test]
fn identities_are_listed_made_changed_and_deleted_in_their_window() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let language = Language::English;
    let browser = world.browser();
    assert!(
        browser
            .buttons
            .iter()
            .any(|b| b.action == BrowserAction::Identities)
    );

    // Empty: only adding and closing.
    let list = world.form(&browser, BrowserAction::Identities);
    let roles: Vec<Role> = list.buttons.iter().map(|b| b.role).collect();
    assert_eq!(roles, [Role::AddRule, Role::Cancel]);

    // Add a global one.
    let mut form = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut form, "Name", "alice");
    fill(&mut form, "Account", "alice");
    choose(&mut form, "Sign-in order", "Keys → Password");
    choose(&mut form, "Single use", "yes");
    assert!(world.apply(&mut form), "{:?}", form.error);
    let made = &world.organisation.identities()[0];
    assert_eq!(made.name, "alice");
    assert_eq!(made.user.as_deref(), Some("alice"));
    assert_eq!(
        made.methods,
        Some(vec![MethodGroup::Keys, MethodGroup::Password])
    );
    assert!(made.single_use);

    // Add one for a folder.
    let browser = world.browser();
    let list = world.form(&browser, BrowserAction::Identities);
    let mut form = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut form, "Name", "local");
    choose(&mut form, "Defined for", "prod");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(
        world.organisation.folder_identities(folder).unwrap().len(),
        1
    );

    // The same name twice in a place is refused, and says why.
    let mut form = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut form, "Name", "ALICE");
    assert!(!world.apply(&mut form));
    assert!(form.error.is_some());

    // Change the first: renamed, and it stays where it was made, without a way
    // to say otherwise.
    let catalog = world.catalog();
    let mut list = world.form(&world.browser(), BrowserAction::Identities);
    list.click_row(0);
    let mut form = list.opens(Role::EditRule, language, &catalog).unwrap();
    assert!(!has_choice(&form, "Defined for"));
    fill(&mut form, "Name", "alice2");
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert_eq!(world.organisation.identities().len(), 1);
    assert_eq!(world.organisation.identities()[0].name, "alice2");
    assert_eq!(
        world.organisation.folder_identities(folder).unwrap().len(),
        1
    );

    // Delete both.
    let catalog = world.catalog();
    let mut list = world.form(&world.browser(), BrowserAction::Identities);
    list.mark_all_rows();
    let mut form = list.opens(Role::RemoveRule, language, &catalog).unwrap();
    assert!(world.apply(&mut form), "{:?}", form.error);
    assert!(
        world
            .organisation
            .folder_identities(folder)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_window_names_where_each_identity_is_defined() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    world
        .organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    world
        .organisation
        .add_folder_identity(folder, identity("local", "operator"))
        .unwrap();
    let list = world.form(&world.browser(), BrowserAction::Identities);
    let cells: Vec<String> = list
        .table_rows()
        .into_iter()
        .flat_map(|row| row.cells)
        .collect();
    for expected in ["alice", "local", "operator", "prod"] {
        assert!(
            cells.iter().any(|cell| cell.contains(expected)),
            "{expected}: {cells:?}"
        );
    }
    let known = world.catalog().all_identities();
    assert_eq!(known[0].scope, IdentityScope::Global);
    assert_eq!(known[1].scope, IdentityScope::Folder(folder));
}

#[test]
fn every_text_of_the_identities_exists_in_three_languages() {
    let mut world = World::new();
    world
        .organisation
        .add_identity(identity("alice", "alice"))
        .unwrap();
    for language in Language::ALL {
        let defaults = world.defaults();
        let state = BrowserState {
            inventory: &world.inventory,
            organisation: &world.organisation,
            defaults: &defaults,
            running: false,
            error: None,
            ticket: true,
        };
        let browser = Browser::new(language, &state, now());
        let list = browser
            .form(BrowserAction::Identities, language, &defaults)
            .unwrap();
        let form = list
            .opens(Role::AddRule, language, &world.catalog())
            .unwrap();
        assert!(!form.title.is_empty());
        assert!(form.fields.iter().all(|field| !field.label.is_empty()));
        assert!(form.choices.iter().all(|choice| !choice.label.is_empty()));
    }
    let _ = &mut world;
}

#[test]
fn the_form_underneath_follows_an_identity_renamed_from_it() {
    let mut world = World::new();
    let language = Language::English;
    let id = world
        .organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            ..NewServer::default()
        })
        .unwrap();
    world
        .organisation
        .add_server_identity(&ServerId::Manual(id), identity("alice", "alice"))
        .unwrap();
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut parent = world.form(&browser, BrowserAction::EditServer);
    choose(&mut parent, "Default identity", "alice");
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    list.click_row(0);
    let mut child = list
        .opens(Role::EditRule, language, &world.catalog())
        .expect("the identity form");
    fill(&mut child, "Name", "bob");
    assert!(world.apply(&mut child), "{:?}", child.error);
    list.resume(&child, language, &world.catalog());
    parent.resume(&list, language, &world.catalog());
    assert!(world.apply(&mut parent), "{:?}", parent.error);
    assert_eq!(
        world
            .organisation
            .server(id)
            .unwrap()
            .settings
            .identity
            .as_deref(),
        Some("bob")
    );
}

#[test]
fn an_identity_made_from_a_new_server_waits_for_it_and_belongs_to_it_alone() {
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let language = Language::English;
    let browser = world.browser();
    let mut parent = world.form(&browser, BrowserAction::NewServer);
    choose(&mut parent, "Folder", "prod");
    fill(&mut parent, "Name", "web");
    fill(&mut parent, "Address", "web.example.test");
    let list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    // The server being made is where it goes, and the form says so.
    let place = child
        .choices
        .iter()
        .find(|choice| choice.label == "Defined for")
        .unwrap();
    assert_eq!(place.chosen_text(), "This new server");
    fill(&mut child, "Name", "alice");
    fill(&mut child, "Account", "alice");
    fill(&mut child, "Password", "not-a-real-password");
    assert!(world.apply(&mut child), "{:?}", child.error);
    // Nothing is written yet: neither the folder nor anything else has it.
    assert!(world.organisation.identity_id(None, "alice").is_none());
    assert!(
        world
            .organisation
            .folder_identities(folder)
            .unwrap()
            .is_empty()
    );
    let mut list = list;
    list.resume(&child, language, &world.catalog());
    // The list shows it, as made for the server to come.
    assert!(
        list.table_rows()
            .iter()
            .any(|row| row.cells.iter().any(|cell| cell == "This new server"))
    );
    parent.resume(&list, language, &world.catalog());
    choose(&mut parent, "Default identity", "alice");
    assert!(world.apply(&mut parent), "{:?}", parent.error);
    let created = world
        .organisation
        .servers()
        .find(|server| server.name == "web")
        .map(|server| server.id)
        .expect("the server");
    let id = ServerId::Manual(created);
    let held = world.organisation.server_identities(&id).unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].name, "alice");
    assert!(
        world
            .organisation
            .folder_identities(folder)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        world
            .organisation
            .server(created)
            .unwrap()
            .settings
            .identity
            .as_deref(),
        Some("alice")
    );
    // Its password is kept under its number, once the server exists.
    let kept = parent.identity_passwords_to_keep();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].0,
        SecretId::Inventory {
            place: format!("identity:{}", held[0].id),
            account: String::new(),
        }
    );
}

#[test]
fn a_new_server_left_unsaved_leaves_nothing_of_its_identities() {
    let mut world = World::new();
    let language = Language::English;
    let browser = world.browser();
    let parent = world.form(&browser, BrowserAction::NewServer);
    let list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .unwrap();
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut child, "Name", "alice");
    assert!(world.apply(&mut child), "{:?}", child.error);
    // Cancelled: the organisation was never touched.
    assert!(world.organisation.identity_ids().is_empty());
    // The same name is refused twice for the same server.
    let mut list = list;
    list.resume(&child, language, &world.catalog());
    let mut again = list
        .opens(Role::AddRule, language, &world.catalog())
        .unwrap();
    fill(&mut again, "Name", "Alice");
    assert!(!world.apply(&mut again));
    assert!(again.error.is_some());
}

#[test]
fn an_identity_made_from_a_new_folder_waits_for_it_and_belongs_to_it_alone() {
    use sgkterm_core::vault::SecretId;

    let mut world = World::new();
    let parent_folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let language = Language::English;
    let browser = world.browser();
    let mut parent = world.form(&browser, BrowserAction::NewFolder);
    choose(&mut parent, "Parent folder", "prod");
    fill(&mut parent, "Name", "db");
    let list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    let place = child
        .choices
        .iter()
        .find(|choice| choice.label == "Defined for")
        .unwrap();
    assert_eq!(place.chosen_text(), "This new folder");
    fill(&mut child, "Name", "alice");
    fill(&mut child, "Account", "alice");
    fill(&mut child, "Password", "not-a-real-password");
    assert!(world.apply(&mut child), "{:?}", child.error);
    // Not the folder above it, which is where it used to go.
    assert!(
        world
            .organisation
            .folder_identities(parent_folder)
            .unwrap()
            .is_empty()
    );
    let mut list = list;
    list.resume(&child, language, &world.catalog());
    parent.resume(&list, language, &world.catalog());
    assert!(world.apply(&mut parent), "{:?}", parent.error);
    let created = world
        .organisation
        .folders()
        .find(|folder| folder.name == "db")
        .map(|folder| folder.id)
        .expect("the folder");
    let held = world.organisation.folder_identities(created).unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].name, "alice");
    assert!(
        world
            .organisation
            .folder_identities(parent_folder)
            .unwrap()
            .is_empty()
    );
    let kept = parent.identity_passwords_to_keep();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].0,
        SecretId::Inventory {
            place: format!("identity:{}", held[0].id),
            account: String::new(),
        }
    );
}

fn copying(world: &World, name: &str) -> Dialog {
    let mut browser = world.browser();
    search(&mut browser, name);
    world.form(&browser, BrowserAction::CopyServer)
}

fn value(form: &Dialog, label: &str) -> String {
    let field = form.fields.iter().find(|field| field.label == label);
    field.map(|field| field.input.text().to_owned()).unwrap()
}

#[test]
fn a_server_is_copied_into_a_form_and_nothing_is_made_until_it_is_saved() {
    let mut world = World::new();
    let folder = world
        .organisation
        .add_folder(FolderId::ROOT, "prod")
        .unwrap();
    let id = world
        .organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            folder,
            tags: vec!["front".to_owned()],
            settings: ServerSettings {
                port: Some(2222),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let mut form = copying(&world, "web");
    assert_eq!(form.title, "New server");
    assert_eq!(value(&form, "Name"), "web copy");
    assert_eq!(value(&form, "Address"), "web.example.test");
    assert_eq!(value(&form, "Port"), "2222");
    assert!(form.notice.is_none(), "no identity, nothing to warn of");
    // Cancelled: nothing was made.
    assert_eq!(world.organisation.servers().count(), 1);
    // Saved: the copy exists beside the original, in the same folder.
    assert!(world.apply(&mut form), "{:?}", form.error);
    let names: Vec<_> = world
        .organisation
        .servers()
        .map(|server| (server.name.clone(), server.folder))
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&("web copy".to_owned(), folder)));
    assert!(world.organisation.server(id).is_some());
    let copy = world
        .organisation
        .servers()
        .find(|server| server.name == "web copy")
        .unwrap();
    assert_eq!(copy.tags, ["front"]);
    assert_eq!(copy.settings.port, Some(2222));
}

#[test]
fn the_identities_of_a_server_are_said_not_to_be_copied() {
    let mut world = World::new();
    let id = world
        .organisation
        .add_server(NewServer {
            name: "web".to_owned(),
            address: "web.example.test".to_owned(),
            settings: ServerSettings {
                identity: Some("alice".to_owned()),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    world
        .organisation
        .add_server_identity(&ServerId::Manual(id), identity("alice", "alice"))
        .unwrap();
    let mut form = copying(&world, "web");
    assert!(
        form.notice
            .as_deref()
            .is_some_and(|line| line.contains("alice") && line.contains("not duplicated")),
        "{:?}",
        form.notice
    );
    assert!(world.apply(&mut form), "{:?}", form.error);
    let copy = world
        .organisation
        .servers()
        .find(|server| server.name == "web copy")
        .unwrap();
    // It has no identity of its own, and does not default to one it lacks.
    assert!(copy.identities.is_empty());
    assert_eq!(copy.settings.identity, None);
    // The original keeps its own.
    let original = world.organisation.server(id).unwrap();
    assert_eq!(original.identities.len(), 1);
}

#[test]
fn a_copy_is_offered_for_one_server_only() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    world.server("db", ServerSettings::default());
    let mut browser = world.browser();
    search(&mut browser, "web");
    assert!(
        browser
            .buttons
            .iter()
            .any(|button| button.action == BrowserAction::CopyServer)
    );
    search(&mut browser, "example");
    browser.mark_all();
    assert!(
        !browser
            .buttons
            .iter()
            .any(|button| button.action == BrowserAction::CopyServer)
    );
}

/// The identity chosen as the default in the form of a server or of a folder.
fn default_of(form: &Dialog) -> String {
    form.choices
        .iter()
        .find(|choice| choice.label == "Default identity")
        .map(|choice| choice.chosen_text().to_owned())
        .expect("a default identity")
}

fn has_button(form: &Dialog, label: &str) -> bool {
    form.buttons.iter().any(|button| button.label == label)
}

#[test]
fn an_identity_made_from_a_server_is_not_taken_as_its_default_unasked() {
    let mut world = World::new();
    world.server("web", ServerSettings::default());
    let language = Language::English;
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut parent = world.form(&browser, BrowserAction::EditServer);
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    assert!(child.toggles.is_empty());
    fill(&mut child, "Name", "alice");
    assert!(world.apply(&mut child), "{:?}", child.error);
    list.resume(&child, language, &world.catalog());
    parent.resume(&list, language, &world.catalog());
    assert_eq!(default_of(&parent), "Inherited");
}

#[test]
fn the_list_offers_to_use_the_identity_selected_as_the_default_and_closes_on_it() {
    let mut world = World::new();
    let id = world.server("web", ServerSettings::default());
    world
        .organisation
        .add_server_identity(&id, identity("alice", "alice"))
        .unwrap();
    world
        .organisation
        .add_server_identity(&id, identity("bob", "bob"))
        .unwrap();
    let language = Language::English;
    let mut browser = world.browser();
    search(&mut browser, "web");
    let mut parent = world.form(&browser, BrowserAction::EditServer);
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    // The row highlighted is the one acted on, as for the other buttons.
    assert!(has_button(&list, "Use by default"));
    list.click_row(1);
    assert!(has_button(&list, "Use by default"));
    list.choose_default();
    parent.resume(&list, language, &world.catalog());
    assert_eq!(default_of(&parent), "bob");
    assert!(world.apply(&mut parent), "{:?}", parent.error);
}

#[test]
fn the_button_is_not_there_for_a_single_use_identity_or_from_the_home_page() {
    let mut world = World::new();
    let id = world.server("web", ServerSettings::default());
    world
        .organisation
        .add_server_identity(&id, identity("alice", "alice"))
        .unwrap();
    world
        .organisation
        .add_server_identity(
            &id,
            Identity {
                single_use: true,
                ..identity("rescue", "root")
            },
        )
        .unwrap();
    let language = Language::English;
    let mut browser = world.browser();
    search(&mut browser, "web");
    let parent = world.form(&browser, BrowserAction::EditServer);
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let single = list
        .table_rows()
        .iter()
        .position(|row| row.cells.iter().any(|cell| cell == "yes"))
        .unwrap();
    list.click_row(single);
    assert!(!has_button(&list, "Use by default"));
    list.click_row(1 - single);
    assert!(has_button(&list, "Use by default"));
    // From the home page there is nothing to be the default of.
    let browser = world.browser();
    let mut home = world.form(&browser, BrowserAction::Identities);
    home.click_row(0);
    assert!(!has_button(&home, "Use by default"));
}

#[test]
fn an_identity_for_a_new_server_waiting_in_the_list_may_be_used_as_its_default() {
    let mut world = World::new();
    let language = Language::English;
    let browser = world.browser();
    let mut parent = world.form(&browser, BrowserAction::NewServer);
    fill(&mut parent, "Name", "web");
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    fill(&mut child, "Name", "alice");
    assert!(world.apply(&mut child), "{:?}", child.error);
    list.resume(&child, language, &world.catalog());
    list.click_row(0);
    assert!(has_button(&list, "Use by default"));
    list.choose_default();
    parent.resume(&list, language, &world.catalog());
    assert_eq!(default_of(&parent), "alice");
}

#[test]
fn the_identity_just_made_is_the_one_selected_in_the_list() {
    let mut world = World::new();
    let id = world.server("web", ServerSettings::default());
    world
        .organisation
        .add_server_identity(&id, identity("alice", "alice"))
        .unwrap();
    let language = Language::English;
    let mut browser = world.browser();
    search(&mut browser, "web");
    let parent = world.form(&browser, BrowserAction::EditServer);
    let mut list = parent
        .opens(Role::ManageIdentities, language, &world.catalog())
        .expect("the list of the identities");
    let mut child = list
        .opens(Role::AddRule, language, &world.catalog())
        .expect("the identity form");
    fill(&mut child, "Name", "zoe");
    assert!(world.apply(&mut child), "{:?}", child.error);
    list.resume(&child, language, &world.catalog());
    let rows = list.table_rows();
    let current = rows.iter().find(|row| row.current).expect("a current row");
    assert_eq!(current.cells[0], "zoe");
    // So the button acts on it.
    list.choose_default();
    let mut parent = parent;
    parent.resume(&list, language, &world.catalog());
    assert_eq!(default_of(&parent), "zoe");
}
