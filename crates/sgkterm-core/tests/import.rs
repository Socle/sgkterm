// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Importing servers from a file the user provides: an SSH configuration or a
//! CSV file. Every file here is invented, and no test reads those of whoever
//! runs it.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Language,
    import::{Ignored, ImportError, ImportPlan, Reason, keep_copy, plan},
    inventory::{
        Catalog, FolderId, Inventory, Jump, ManualServer, MethodGroup, NewServer, Organisation,
        OrganisationError, ServerId,
    },
    settings::TicketDelegation,
    ssh::{Defaults, Delegation, SshConfig, route},
};

struct World {
    home: tempfile::TempDir,
    organisation: Organisation,
}

impl World {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".ssh")).unwrap();
        Self {
            home,
            organisation: Organisation::default(),
        }
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.home.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn plan(&self, file: &Path) -> ImportPlan {
        plan(file, FolderId::ROOT, &self.organisation, self.home.path()).unwrap()
    }

    fn failed(&self, file: &Path) -> ImportError {
        plan(file, FolderId::ROOT, &self.organisation, self.home.path()).unwrap_err()
    }

    fn csv(&self, content: &str) -> ImportPlan {
        self.plan(&self.write("import.csv", content))
    }

    /// Plans and applies.
    fn import(&mut self, file: &Path) -> ImportPlan {
        let plan = self.plan(file);
        plan.apply(&mut self.organisation).unwrap();
        plan
    }

    fn server(&self, name: &str) -> &ManualServer {
        self.organisation
            .servers()
            .find(|server| server.name == name)
            .unwrap_or_else(|| panic!("no server {name}"))
    }

    /// The identity a server opens with by default.
    fn identity_of(&self, name: &str) -> Option<&sgkterm_core::inventory::Identity> {
        self.identity_for(self.server(name))
    }

    fn identity_for<'a>(
        &'a self,
        server: &'a ManualServer,
    ) -> Option<&'a sgkterm_core::inventory::Identity> {
        let wanted = server.settings.identity.as_deref()?;
        server
            .identities
            .iter()
            .chain(
                self.organisation
                    .folder_identities(server.folder)
                    .into_iter()
                    .flatten(),
            )
            .chain(self.organisation.identities())
            .find(|identity| identity.name == wanted)
    }

    fn path_of(&self, name: &str) -> String {
        self.organisation.path(self.server(name).folder)
    }

    /// What a destination leaves unsaid, with the configuration of the user.
    fn defaults(&self) -> Defaults {
        let home = self.home.path().to_path_buf();
        let config = SshConfig::load(&home.join(".ssh/config"), &home).unwrap();
        Defaults {
            user: "local".to_owned(),
            home,
            agent: None,
            config,
            delegation: Delegation::Never,
            directory: Default::default(),
            directory_user: None,
            catalog: Catalog::new(&Inventory::default(), &self.organisation),
        }
    }

    fn accounts(&self, name: &str) -> Vec<String> {
        route(name, "", "", &self.defaults())
            .unwrap()
            .iter()
            .map(|hop| hop.account())
            .collect()
    }
}

fn refusals(plan: &ImportPlan) -> Vec<(Option<usize>, &str, &Reason)> {
    plan.refused
        .iter()
        .map(|refusal| (refusal.line, refusal.name.as_str(), &refusal.reason))
        .collect()
}

fn reference(server: &ManualServer) -> Jump {
    Jump::Server {
        server: ServerId::Manual(server.id),
        user: None,
        port: None,
    }
}

#[test]
fn a_csv_file_brings_its_servers_folders_tags_and_settings() {
    let mut world = World::new();
    let file = world.write(
        "servers.CSV",
        "name,address,port,account,folder,tags,jump_hosts,key_file\n\
         web,192.0.2.10,2222,deploy,Prod/Web,front|critical,\"gate, ops@far.test:2200\",~/keys/web\n\
         gate,gate.example.test,,,Prod,,,\n\
         bare.example.test,,,,,,,\n",
    );
    let plan = world.import(&file);
    assert_eq!(plan.added(), ["web", "gate", "bare.example.test"]);
    assert!(
        plan.refused.is_empty() && plan.ignored.is_empty(),
        "{plan:?}"
    );
    assert_eq!(world.path_of("web"), "Prod/Web");
    assert_eq!(world.path_of("gate"), "Prod");
    assert_eq!(world.path_of("bare.example.test"), "");
    // Without an address, the name is it.
    assert_eq!(
        world.server("bare.example.test").address,
        "bare.example.test"
    );
    let web = world.server("web");
    assert_eq!(web.address, "192.0.2.10");
    assert_eq!(web.tags, ["critical", "front"]);
    assert_eq!(web.settings.port, Some(2222));
    // The account and the key become an identity.
    let identity = world.identity_of("web").expect("an identity");
    assert_eq!(identity.user.as_deref(), Some("deploy"));
    assert_eq!(identity.key_file.as_deref(), Some("~/keys/web"));
    assert_eq!(web.settings.user, None);
    // A jump host of the file, written further down, is followed.
    assert_eq!(
        web.settings.jumps,
        Some(vec![
            reference(world.server("gate")),
            Jump::Written("ops@far.test:2200".to_owned()),
        ])
    );
}

#[test]
fn columns_come_in_any_order_and_either_separator() {
    let mut world = World::new();
    let file = world.write(
        "s.csv",
        "\u{feff}Folder ; NAME ;tags;address\nA ;\"db; one\"; x|y ;db.test\n",
    );
    let plan = world.import(&file);
    assert!(plan.refused.is_empty(), "{plan:?}");
    let server = world.server("db; one");
    assert_eq!(world.organisation.path(server.folder), "A");
    assert_eq!(server.tags, ["x", "y"]);
}

#[test]
fn the_folders_of_a_file_are_made_in_the_chosen_one() {
    let mut world = World::new();
    let inside = world
        .organisation
        .add_folder(FolderId::ROOT, "Imported")
        .unwrap();
    let prod = world.organisation.add_folder(inside, "prod").unwrap();
    let file = world.write("s.csv", "name,folder\na,PROD/db\nb,\n");
    let plan = plan(&file, inside, &world.organisation, world.home.path()).unwrap();
    plan.apply(&mut world.organisation).unwrap();
    // A folder already there is used, whatever its case.
    assert_eq!(world.path_of("a"), "Imported/prod/db");
    assert_eq!(world.server("b").folder, inside);
    assert_eq!(world.organisation.folders().count(), 3);
    let db = world.organisation.find_folder("Imported/prod/db").unwrap();
    assert_eq!(world.organisation.folder(db).unwrap().parent, prod);
}

#[test]
fn each_line_refused_says_where_and_why() {
    let world = World::new();
    let plan = world.csv(
        "name,address,port,account,folder,tags\n\
         ,empty.test,,,,\n\
         port,h.test,70000,,,\n\
         address,not an address,,,,\n\
         account,h.test,,a b,,\n\
         a/b,h.test,,,,\n\
         folder,h.test,,,a@b,\n\
         twice,h.test,,,,\n\
         TWICE,other.test,,,,\n\
         long,h.test,,,,,,,\n\
         -x,h.test,,,,\n\
         good,h.test,,,,\n",
    );
    assert_eq!(plan.added(), ["twice", "good"]);
    let wrong = |error| Reason::BadValue(error);
    assert_eq!(
        refusals(&plan),
        [
            (Some(2), "", &Reason::MissingName),
            (Some(3), "port", &wrong(OrganisationError::BadPort)),
            (
                Some(4),
                "address",
                &wrong(OrganisationError::BadAddress("not an address".to_owned()))
            ),
            (
                Some(5),
                "account",
                &wrong(OrganisationError::BadAccount("a b".to_owned()))
            ),
            (
                Some(6),
                "a/b",
                &wrong(OrganisationError::BadName("a/b".to_owned()))
            ),
            (
                Some(7),
                "folder",
                &wrong(OrganisationError::BadName("a@b".to_owned()))
            ),
            (Some(9), "TWICE", &Reason::Twice),
            (Some(10), "long", &Reason::TooManyFields),
            (
                Some(11),
                "-x",
                &wrong(OrganisationError::BadName("-x".to_owned()))
            ),
        ]
    );
}

#[test]
fn columns_not_taken_are_named_and_secrets_never_read() {
    let mut world = World::new();
    let file = world.write(
        "s.csv",
        "name,Password,colour,Mot de passe,passphrase,API token,secret\n\
         a,hunter2,red,hunter3,hunter4,hunter5,hunter6\n",
    );
    let plan = world.import(&file);
    assert_eq!(
        plan.ignored,
        [
            Ignored::SecretColumn("Password".to_owned()),
            Ignored::Column("colour".to_owned()),
            Ignored::SecretColumn("Mot de passe".to_owned()),
            Ignored::SecretColumn("passphrase".to_owned()),
            Ignored::SecretColumn("API token".to_owned()),
            Ignored::SecretColumn("secret".to_owned()),
        ]
    );
    let kept = world.home.path().join("organisation.toml");
    world.organisation.save(&kept).unwrap();
    let report = Dialog::import_preview(Language::English, &plan, &Catalog::default());
    let said = format!("{plan:?} {report:?} {}", fs::read_to_string(kept).unwrap());
    assert!(!said.contains("hunter"), "{said}");
}

#[test]
fn a_file_that_cannot_be_read_as_a_whole_is_said_so() {
    let world = World::new();
    assert_eq!(
        world.failed(&world.write("a.csv", "address,port\nh.test,22\n")),
        ImportError::NoNameColumn
    );
    assert_eq!(
        world.failed(&world.write("b.csv", "")),
        ImportError::NoNameColumn
    );
    assert_eq!(
        world.failed(&world.write("c.csv", b"name\n\xff\xfe\n")),
        ImportError::NotText
    );
    assert_eq!(
        world.failed(&world.write("d.csv", vec![b'a'; 5 * 1024 * 1024])),
        ImportError::TooLarge
    );
    let many = format!("name\n{}", "a\n".repeat(20_001));
    assert_eq!(
        world.failed(&world.write("e.csv", many)),
        ImportError::TooMany
    );
    assert!(matches!(
        world.failed(&world.home.path().join("absent.csv")),
        ImportError::Unreadable(_)
    ));
    assert_eq!(
        plan(
            &world.write("f.csv", "name\na\n"),
            FolderId::UNSORTED,
            &world.organisation,
            world.home.path()
        )
        .unwrap_err(),
        ImportError::Folder
    );
}

#[test]
fn hostile_values_are_refused_or_cleaned() {
    let mut world = World::new();
    let file = world.write(
        "s.csv",
        "name,address,jump_hosts,key_file,\u{1b}[31mbad\n\
         option,-oProxyCommand=x,,,\n\
         jump,h.test,-oProxyCommand=x,,\n\
         \"line\nbreak\",h.test,,,\n\
         escape\u{1b},h.test,,,\n\
         nul\0,h.test,,,\n\
         key,h.test,,\"a\nb\",\n",
    );
    let plan = world.import(&file);
    assert!(plan.added().is_empty(), "{plan:?}");
    assert_eq!(plan.refused.len(), 6);
    assert_eq!(world.organisation, Organisation::default());
    for language in Language::ALL {
        let report = Dialog::import_preview(language, &plan, &Catalog::default());
        let said = report.body.join("");
        assert!(!said.contains('\u{1b}') && !said.contains('\0'), "{said:?}");
    }
}

#[test]
fn importing_again_adds_only_what_is_new() {
    let mut world = World::new();
    let file = world.write("s.csv", "name,folder,account\nweb,a,first\n");
    world.import(&file);
    let before = world.organisation.clone();
    let again = world.import(&file);
    assert!(again.added().is_empty());
    assert_eq!(again.existing, ["a/web"]);
    assert_eq!(world.organisation, before);
    // What is there is left as it is; the same name elsewhere is another.
    let file = world.write("s.csv", "name,folder,account\nWEB,A,second\nweb,b,second\n");
    let more = world.import(&file);
    assert_eq!(more.added(), ["web"]);
    assert_eq!(more.existing, ["a/web"]);
    assert_eq!(world.organisation.servers().count(), 2);
    assert_eq!(
        world
            .organisation
            .servers()
            .filter(
                |server| world.identity_for(server).and_then(|i| i.user.as_deref())
                    == Some("first")
            )
            .count(),
        1
    );
}

#[test]
fn an_import_applies_whole_or_not_at_all() {
    let mut world = World::new();
    let file = world.write("s.csv", "name\na\nb\n");
    let plan = world.plan(&file);
    // Added meanwhile by hand.
    world
        .organisation
        .add_server(NewServer {
            name: "b".to_owned(),
            address: "b.test".to_owned(),
            ..NewServer::default()
        })
        .unwrap();
    let before = world.organisation.clone();
    assert_eq!(
        plan.apply(&mut world.organisation),
        Err(OrganisationError::NameTaken("b".to_owned()))
    );
    assert_eq!(world.organisation, before);
}

#[test]
fn the_configuration_of_the_user_is_linked_not_copied() {
    let mut world = World::new();
    world.write(
        ".ssh/config",
        "Include more\n\
         Host web\n  HostName web.example.test\n  User deploy\n\
         Host tunnel\n  ProxyCommand nc %h %p\n\
         Host forge\n  HostName github.com\n\
         Match host x\n  User y\n\
         Host *.lab !x.lab\n  User lab\n",
    );
    world.write(".ssh/more", "Host db a:b\n  ProxyJump web\n");
    // Written another way, it is the same file.
    let file = world.home.path().join(".ssh/./config");
    let plan = world.import(&file);
    assert!(plan.linked);
    assert_eq!(plan.added(), ["db", "web"]);
    let web = world.server("web");
    assert_eq!(web.link.as_deref(), Some("web"));
    assert!(web.address.is_empty() && web.settings.is_default());
    assert_eq!(
        refusals(&plan),
        [
            (
                Some(1),
                "a:b",
                &Reason::BadValue(OrganisationError::BadName("a:b".to_owned()))
            ),
            (Some(5), "tunnel", &Reason::ProxyCommand),
            (Some(7), "forge", &Reason::ForGit),
        ]
    );
    assert_eq!(plan.ignored, [Ignored::Match]);
    let files: Vec<_> = plan
        .files
        .iter()
        .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["config", "more"]);
    // Nothing is copied: what the file says later applies.
    assert_eq!(world.accounts("web"), ["deploy@web.example.test"]);
    world.write(".ssh/config", "Host web\n  HostName new.example.test\n");
    assert_eq!(world.accounts("web"), ["local@new.example.test"]);
}

#[test]
fn another_configuration_file_is_copied() {
    let mut world = World::new();
    let file = world.write(
        "elsewhere/hosts.conf",
        "Host web\n  HostName %h.example.test\n  User deploy\n  Port 2222\n\
         \x20 IdentityFile ~/keys/%r\n  IdentityFile ~/keys/other\n\
         \x20 ProxyJump gate,root@far.test:2200\n\
         \x20 PreferredAuthentications publickey,password\n\
         \x20 ServerAliveInterval 10\n  ForwardAgent yes\n\
         \x20 GSSAPIDelegateCredentials yes\n\
         Host gate\n  HostName 192.0.2.1\n  GSSAPIDelegateCredentials no\n\
         \x20 GSSAPIAuthentication no\n\
         Host lost\n  ProxyJump tunnel\n\
         Host broken\n  Port many\n\
         Host tunnel\n  ProxyCommand nc %h %p\n\
         Host direct\n  ProxyJump none\n",
    );
    let plan = world.import(&file);
    assert!(!plan.linked);
    assert_eq!(plan.added(), ["web", "gate", "lost", "direct"]);
    let web = world.server("web");
    assert_eq!(web.link, None);
    assert_eq!(web.address, "web.example.test");
    let identity = world.identity_of("web").expect("an identity");
    assert_eq!(identity.user.as_deref(), Some("deploy"));
    assert_eq!(web.settings.port, Some(2222));
    let key = world.home.path().join("keys/deploy");
    assert_eq!(identity.key_file, Some(key.display().to_string()));
    assert_eq!(
        identity.methods,
        Some(vec![MethodGroup::Keys, MethodGroup::Password])
    );
    assert_eq!(web.settings.delegation, None);
    assert_eq!(web.settings.forward_agent, Some(true));
    assert_eq!(
        web.settings.jumps,
        Some(vec![
            reference(world.server("gate")),
            Jump::Written("root@far.test:2200".to_owned()),
        ])
    );
    let gate = world.server("gate");
    assert_eq!(gate.settings.delegation, Some(TicketDelegation::Never));
    assert_eq!(gate.settings.forward_agent, None);
    assert_eq!(
        world.identity_of("gate").and_then(|i| i.methods.clone()),
        Some(vec![MethodGroup::Keys, MethodGroup::Password])
    );
    assert_eq!(world.server("direct").settings.jumps, Some(Vec::new()));
    // Nothing is said of what the file does not say.
    assert_eq!(world.server("lost").settings.port, None);
    assert_eq!(world.identity_of("lost"), None);

    let option = |server: &str, option: &str| Ignored::Option {
        server: server.to_owned(),
        option: option.to_owned(),
    };
    assert!(!plan.ignored.contains(&option("web", "ForwardAgent")));
    for expected in [
        option("web", "ServerAliveInterval"),
        option("web", "GSSAPIDelegateCredentials"),
        option("web", "IdentityFile"),
        Ignored::MissingJump {
            server: "lost".to_owned(),
            jump: "tunnel".to_owned(),
        },
    ] {
        assert!(plan.ignored.contains(&expected), "{expected:?} {plan:?}");
    }
    assert_eq!(plan.refused.len(), 2);
    assert_eq!(plan.refused[0].name, "broken");
    assert!(matches!(
        plan.refused[0].reason,
        Reason::UnreadableOption { line: 19, .. }
    ));
    assert_eq!(plan.refused[1].reason, Reason::ProxyCommand);
    // The file may now go: the inventory holds what it said.
    fs::remove_file(file).unwrap();
    assert_eq!(
        world.accounts("web"),
        [
            "local@192.0.2.1",
            "root@far.test:2200",
            "deploy@web.example.test:2222"
        ]
    );
}

#[test]
fn a_file_of_five_thousand_lines_is_imported_at_once() {
    let mut world = World::new();
    let mut content = String::from("name,address,folder,tags,jump_hosts\ngate,gate.test,,,\n");
    for rank in 0..5000 {
        let folder = rank % 100;
        content.push_str(&format!(
            "server-{rank:05},server-{rank:05}.test,f{folder},t{folder},gate\n"
        ));
    }
    let file = world.write("many.csv", content);
    let start = Instant::now();
    let plan = world.import(&file);
    let spent = start.elapsed();
    assert_eq!(plan.added().len(), 5001);
    assert_eq!(world.organisation.folders().count(), 100);
    // Generous: tests are not optimised.
    assert!(spent < Duration::from_secs(20), "{spent:?}");
    assert!(world.import(&file).added().is_empty());
}

#[test]
fn the_preview_says_everything_and_asks_before_doing() {
    let mut world = World::new();
    let target = world
        .organisation
        .add_folder(FolderId::ROOT, "Target")
        .unwrap();
    let old = world.write("old.csv", "name\nold\n");
    plan(&old, target, &world.organisation, world.home.path())
        .unwrap()
        .apply(&mut world.organisation)
        .unwrap();
    let file = world.write("s.csv", "name,port,colour\nnew,,\nbad,x,\nold,,\n");
    let planned = plan(&file, target, &world.organisation, world.home.path()).unwrap();
    let catalog = Catalog::new(&Inventory::default(), &world.organisation);
    for language in Language::ALL {
        let preview = Dialog::import_preview(language, &planned, &catalog);
        let body = preview.body.join("\n");
        for expected in ["Target", "new", "bad", "3", "colour"] {
            assert!(body.contains(expected), "{expected} not in {body}");
        }
        let roles: Vec<Role> = preview.buttons.iter().map(|button| button.role).collect();
        assert_eq!(roles, [Role::Accept, Role::Cancel]);
    }
    let mut preview = Dialog::import_preview(Language::English, &planned, &catalog);
    assert!(preview.is_import());
    assert!(preview.apply(Language::English, &catalog, &mut world.organisation));
    assert_eq!(world.path_of("new"), "Target");

    // Nothing to add: nothing to confirm.
    let nothing = plan(&old, target, &world.organisation, world.home.path()).unwrap();
    let preview = Dialog::import_preview(Language::English, &nothing, &catalog);
    let roles: Vec<Role> = preview.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Cancel]);
}

#[test]
fn a_long_report_is_cut_and_says_how_much() {
    let world = World::new();
    let content = format!("name,port\n{}", "a,x\n".repeat(900));
    let plan = world.csv(&content);
    let preview = Dialog::import_preview(Language::English, &plan, &Catalog::default());
    assert!(preview.body.len() < 520, "{}", preview.body.len());
    assert!(preview.body.last().unwrap().contains("400"));
}

#[test]
fn every_reason_is_explained_in_every_language() {
    let world = World::new();
    let file = world.write(
        "hosts",
        "Host a\n  Port x\nHost b\n  ProxyCommand c\nHost c\n  User git\n\
         Host d\n  ForwardAgent yes\n  ProxyJump e\nMatch all\n",
    );
    let from_config = world.plan(&file);
    let from_csv = world.csv("name,password,x\n,,\na,,,,\nb,,\nb,,\n");
    for plan in [from_config, from_csv] {
        let said: std::collections::BTreeSet<String> = Language::ALL
            .iter()
            .map(|&language| {
                Dialog::import_preview(language, &plan, &Catalog::default())
                    .body
                    .join("\n")
            })
            .collect();
        assert_eq!(said.len(), 3);
    }
    for error in [
        ImportError::Unreadable("x".to_owned()),
        ImportError::TooLarge,
        ImportError::NotText,
        ImportError::NoNameColumn,
        ImportError::TooMany,
        ImportError::Folder,
    ] {
        let said: std::collections::BTreeSet<String> = Language::ALL
            .iter()
            .map(|language| language.import_error(&error))
            .collect();
        assert_eq!(said.len(), 3, "{error:?}");
    }
}

#[test]
fn the_organisation_is_copied_before_an_import() {
    let world = World::new();
    let file = world.home.path().join("organisation.toml");
    // Nothing to copy yet.
    keep_copy(&file).unwrap();
    let copy = world.home.path().join("organisation.toml.before-import");
    assert!(!copy.exists());
    fs::write(&file, "version = 1\n").unwrap();
    keep_copy(&file).unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), "version = 1\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
