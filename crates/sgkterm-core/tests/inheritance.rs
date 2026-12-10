// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Settings inherited from folders, their priority against what is typed and the
//! SSH configuration, and which server of the inventory a destination
//! designates. Every file here is invented.

use std::{collections::BTreeMap, fs, path::PathBuf};

use sgkterm_core::{
    discovery::{Access, DiscoveredServer, Discovery},
    inventory::{
        AlertColour, AlertLabel, Catalog, FolderId, Inventory, Jump, MethodGroup, NewServer,
        Organisation, ServerId, ServerSettings, Source,
    },
    recording::{Kind, Record},
    settings::TicketDelegation,
    ssh::{Defaults, Delegation, Hop, Method, RouteError, SshConfig, destination, route},
};

/// A home folder, an organisation and discovered servers.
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

    /// A world whose SSH configuration is `content`.
    fn configured(content: &str) -> Self {
        let world = Self::new();
        fs::write(world.home.path().join(".ssh/config"), content).unwrap();
        world
    }

    /// Discovers servers, by short name.
    fn discover(&mut self, names: &[&str]) {
        let discovery = Discovery {
            servers: names
                .iter()
                .map(|name| DiscoveredServer {
                    name: format!("{name}.sgkterm.test"),
                    keys: vec![format!("ssh-ed25519 {name}")],
                    groups: Vec::new(),
                    access: Access::Verified,
                })
                .collect(),
            rules_read: true,
            gaps: Vec::new(),
            kind: sgkterm_core::discovery::DirectoryKind::FreeIpa,
        };
        self.inventory
            .apply("SGKTERM.TEST", &discovery, std::time::SystemTime::now());
    }

    fn folder(&mut self, parent: FolderId, name: &str, settings: ServerSettings) -> FolderId {
        let folder = self.organisation.add_folder(parent, name).unwrap();
        self.organisation
            .set_folder_settings(folder, settings)
            .unwrap();
        folder
    }

    /// A manual server whose address is its name under `example.test`.
    fn server(&mut self, name: &str, folder: FolderId, settings: ServerSettings) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: format!("{name}.example.test"),
                folder,
                settings,
                ..NewServer::default()
            })
            .unwrap();
        ServerId::Manual(id)
    }

    /// A manual server linked to the SSH configuration.
    fn linked(&mut self, name: &str, folder: FolderId) -> ServerId {
        let id = self
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                link: Some(name.to_owned()),
                folder,
                ..NewServer::default()
            })
            .unwrap();
        ServerId::Manual(id)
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
            directory_user: Some("realmuser".to_owned()),
            catalog: Catalog::new(&self.inventory, &self.organisation),
        }
    }

    fn route(&self, server: &str) -> Vec<Hop> {
        route(server, "", "", &self.defaults()).unwrap()
    }

    fn target(&self, server: &str) -> Hop {
        self.route(server).pop().unwrap()
    }

    fn accounts(&self, server: &str) -> Vec<String> {
        self.route(server).iter().map(Hop::account).collect()
    }

    fn colour(&self, server: &str) -> Option<(AlertColour, AlertLabel)> {
        destination(server, "", "", &self.defaults())
            .unwrap()
            .alert
            .map(|alert| (alert.colour, alert.label))
    }
}

fn nothing() -> ServerSettings {
    ServerSettings::default()
}

fn user(user: &str) -> ServerSettings {
    ServerSettings {
        user: Some(user.to_owned()),
        ..nothing()
    }
}

fn port(port: u16) -> ServerSettings {
    ServerSettings {
        port: Some(port),
        ..nothing()
    }
}

fn through(jumps: Vec<Jump>) -> ServerSettings {
    ServerSettings {
        jumps: Some(jumps),
        ..nothing()
    }
}

fn of(server: &ServerId) -> Jump {
    Jump::Server {
        server: server.clone(),
        user: None,
        port: None,
    }
}

#[test]
fn each_setting_is_inherited_on_its_own_and_the_nearest_wins() {
    let mut world = World::new();
    let top = world.folder(
        FolderId::ROOT,
        "top",
        ServerSettings {
            user: Some("top".to_owned()),
            port: Some(2000),
            ..nothing()
        },
    );
    let low = world.folder(top, "low", port(3000));
    let web = world.server("web", low, user("own"));
    world.server("db", low, nothing());
    assert_eq!(world.target("web").account(), "own@web.example.test:3000");
    assert_eq!(world.target("db").account(), "top@db.example.test:3000");

    let catalog = world.defaults().catalog;
    // The account is an identity now: the one the server opens with.
    let effective = catalog
        .effective_as(catalog.entry(&web).unwrap(), None)
        .unwrap()
        .effective;
    let user = effective.user.unwrap();
    assert_eq!((user.value.as_str(), user.from), ("own", Source::Identity));
    let port = effective.port.unwrap();
    assert_eq!((port.value, port.from), (3000, Source::Folder(low)));
    assert!(effective.jumps.is_none());
}

#[test]
fn typed_wins_over_the_server_which_wins_over_folders_configuration_and_application() {
    let config =
        "Host *.example.test\n  User configured\n  Port 1000\n  IdentityFile ~/.ssh/file\n";
    let mut world = World::configured(config);
    let bare = world.server("bare", FolderId::ROOT, nothing());
    assert_eq!(
        world.target("bare").account(),
        "configured@bare.example.test:1000"
    );
    let folder = world.folder(
        FolderId::ROOT,
        "f",
        ServerSettings {
            user: Some("folder".to_owned()),
            port: Some(2000),
            key_file: Some("keys/folder".to_owned()),
            ..nothing()
        },
    );
    world.organisation.place(&[bare], folder).unwrap();
    let hop = world.target("bare");
    assert_eq!(hop.account(), "folder@bare.example.test:2000");
    let home = world.home.path();
    assert_eq!(hop.chosen_key, Some(home.join("keys/folder")));
    // The files of the configuration still follow.
    assert_eq!(hop.identity_files, [home.join(".ssh/file")]);

    world.server(
        "own",
        folder,
        ServerSettings {
            user: Some("own".to_owned()),
            port: Some(3000),
            key_file: Some("~/keys/own".to_owned()),
            ..nothing()
        },
    );
    let hop = world.target("own");
    assert_eq!(hop.account(), "own@own.example.test:3000");
    assert_eq!(hop.chosen_key, Some(world.home.path().join("keys/own")));

    let typed = route("typed@own:4000", "", "keys/typed", &world.defaults())
        .unwrap()
        .remove(0);
    assert_eq!(typed.account(), "typed@own.example.test:4000");
    assert_eq!(typed.chosen_key, Some(world.home.path().join("keys/typed")));
}

#[test]
fn none_differs_from_inherited() {
    let config = "Host *.example.test\n  ProxyJump configured.test\n";
    let mut world = World::configured(config);
    let folder = world.folder(
        FolderId::ROOT,
        "f",
        ServerSettings {
            jumps: Some(vec![Jump::Written("gate.test".to_owned())]),
            key_file: Some("keys/folder".to_owned()),
            colour: Some(AlertColour::Red),
            ..nothing()
        },
    );
    world.server("inherits", folder, nothing());
    world.server(
        "refuses",
        folder,
        ServerSettings {
            jumps: Some(Vec::new()),
            key_file: Some(String::new()),
            colour: Some(AlertColour::Off),
            ..nothing()
        },
    );
    assert_eq!(
        world.accounts("inherits"),
        ["local@gate.test", "local@inherits.example.test"]
    );
    assert!(world.colour("inherits").is_some());
    // Directly, whatever the configuration says.
    assert_eq!(world.accounts("refuses"), ["local@refuses.example.test"]);
    assert_eq!(world.target("refuses").chosen_key, None);
    assert_eq!(world.colour("refuses"), None);
}

#[test]
fn jump_hosts_of_the_inventory_replace_those_of_the_configuration() {
    let config = "Host web.example.test\n  ProxyCommand nc %h %p\n";
    let mut world = World::configured(config);
    assert!(matches!(
        route("web.example.test", "", "", &world.defaults()),
        Err(RouteError::ProxyCommand(_))
    ));
    let gate = world.server("gate", FolderId::ROOT, user("jumper"));
    world.server("web", FolderId::ROOT, through(vec![of(&gate)]));
    assert_eq!(
        world.accounts("web"),
        ["jumper@gate.example.test", "local@web.example.test"]
    );
    // Typed jump hosts replace them.
    let typed = route("web", "other.test", "", &world.defaults()).unwrap();
    assert_eq!(typed[0].account(), "local@other.test");
}

#[test]
fn a_jump_host_may_be_crossed_with_another_account_and_port() {
    let mut world = World::new();
    let gate = world.server("gate", FolderId::ROOT, user("own"));
    let jump = Jump::Server {
        server: gate,
        user: Some("other".to_owned()),
        port: Some(2200),
    };
    world.server("web", FolderId::ROOT, through(vec![jump]));
    assert_eq!(world.accounts("web")[0], "other@gate.example.test:2200");
}

#[test]
fn a_jump_host_follows_its_server_and_a_missing_one_is_said_so() {
    let mut world = World::new();
    let gate = world.server("gate", FolderId::ROOT, nothing());
    world.server("web", FolderId::ROOT, through(vec![of(&gate)]));
    let ServerId::Manual(id) = gate else {
        unreachable!()
    };
    let renamed = NewServer {
        name: "front".to_owned(),
        address: "front.example.test".to_owned(),
        ..NewServer::default()
    };
    world.organisation.update_server(id, renamed).unwrap();
    assert_eq!(world.accounts("web")[0], "local@front.example.test");

    // A discovered server gone from the inventory keeps its name.
    let gone = ServerId::Discovered("old.sgkterm.test".to_owned());
    world.server("db", FolderId::ROOT, through(vec![of(&gone)]));
    assert_eq!(world.accounts("db")[0], "local@old.sgkterm.test");
}

#[test]
fn an_inherited_jump_host_does_not_apply_to_itself_nor_to_those_before_it() {
    let mut world = World::new();
    let folder = world.folder(FolderId::ROOT, "f", nothing());
    let first = world.server("first", folder, nothing());
    let second = world.server("second", folder, nothing());
    world.server("web", folder, nothing());
    world
        .organisation
        .set_folder_settings(folder, through(vec![of(&first), of(&second)]))
        .unwrap();
    assert_eq!(world.accounts("first"), ["local@first.example.test"]);
    assert_eq!(
        world.accounts("second"),
        ["local@first.example.test", "local@second.example.test"]
    );
    assert_eq!(
        world.accounts("web"),
        [
            "local@first.example.test",
            "local@second.example.test",
            "local@web.example.test"
        ]
    );
    // Written by name or address, it is recognised as well.
    for written in ["first", "root@first.example.test"] {
        world
            .organisation
            .set_folder_settings(folder, through(vec![Jump::Written(written.to_owned())]))
            .unwrap();
        assert_eq!(world.accounts("first"), ["local@first.example.test"]);
    }
}

#[test]
fn jump_hosts_leading_back_are_refused() {
    let mut world = World::new();
    let a = world.server("a", FolderId::ROOT, nothing());
    let b = world.server("b", FolderId::ROOT, through(vec![of(&a)]));
    world
        .organisation
        .set_settings(&a, through(vec![of(&b)]))
        .unwrap();
    assert!(matches!(
        route("a", "", "", &world.defaults()),
        Err(RouteError::JumpLoop(_))
    ));
    world
        .organisation
        .set_settings(&a, through(vec![of(&a)]))
        .unwrap();
    assert!(matches!(
        route("a", "", "", &world.defaults()),
        Err(RouteError::JumpLoop(_))
    ));
}

#[test]
fn two_servers_of_one_name_may_follow_each_other() {
    let mut world = World::new();
    let outer = world.folder(FolderId::ROOT, "outer", nothing());
    let gate = world.server("gate", outer, nothing());
    world.server("gate", FolderId::ROOT, through(vec![of(&gate)]));
    assert_eq!(world.route("/gate").len(), 2);
}

#[test]
fn the_order_of_the_folder_is_that_of_the_methods_tried() {
    let config = "Host *.example.test\n  PreferredAuthentications password,publickey\n";
    let mut world = World::configured(config);
    let folder = world.folder(
        FolderId::ROOT,
        "f",
        ServerSettings {
            methods: Some(vec![MethodGroup::Keys, MethodGroup::Kerberos]),
            ..nothing()
        },
    );
    world.server("web", folder, nothing());
    assert_eq!(
        world.target("web").methods,
        [Method::PublicKey, Method::Kerberos]
    );
    world.server(
        "other",
        folder,
        ServerSettings {
            methods: Some(vec![MethodGroup::Password, MethodGroup::Keys]),
            ..nothing()
        },
    );
    assert_eq!(
        world.target("other").methods,
        [
            Method::KeyboardInteractive,
            Method::Password,
            Method::PublicKey
        ]
    );
}

#[test]
fn a_method_the_configuration_cuts_stays_cut() {
    let config = "Host *\n  PubkeyAuthentication no\n  GSSAPIAuthentication no\n";
    let mut world = World::configured(config);
    world.server(
        "web",
        FolderId::ROOT,
        ServerSettings {
            methods: Some(vec![
                MethodGroup::Kerberos,
                MethodGroup::Keys,
                MethodGroup::Password,
            ]),
            ..nothing()
        },
    );
    assert_eq!(
        world.target("web").methods,
        [Method::KeyboardInteractive, Method::Password]
    );
}

#[test]
fn inherited_delegation_reaches_the_destination_never_a_jump_host() {
    let config = "Host said.example.test\n  GSSAPIDelegateCredentials yes\n";
    let mut world = World::configured(config);
    let folder = world.folder(
        FolderId::ROOT,
        "f",
        ServerSettings {
            delegation: Some(TicketDelegation::TrustedServers),
            ..nothing()
        },
    );
    let gate = world.server("gate", folder, nothing());
    world.server("web", folder, through(vec![of(&gate)]));
    let route = world.route("web");
    assert_eq!(route[0].delegation, Delegation::Never);
    assert_eq!(route[1].delegation, Delegation::IfTrusted);
    // The inventory wins over the file, and over the application.
    world.server(
        "said",
        FolderId::ROOT,
        ServerSettings {
            delegation: Some(TicketDelegation::Never),
            ..nothing()
        },
    );
    assert_eq!(world.target("said").delegation, Delegation::Never);
}

#[test]
fn an_inherited_agent_forwarding_reaches_the_destination_never_a_jump_host() {
    let config = "Host said.example.test\n  ForwardAgent yes\n";
    let mut world = World::configured(config);
    let lent = |lent| ServerSettings {
        forward_agent: Some(lent),
        ..nothing()
    };
    let folder = world.folder(FolderId::ROOT, "f", lent(true));
    let gate = world.server("gate", folder, nothing());
    world.server("web", folder, through(vec![of(&gate)]));
    let route = world.route("web");
    assert!(!route[0].forward_agent);
    assert!(route[1].forward_agent);
    // Nothing said anywhere: the agent is not lent.
    world.server("plain", FolderId::ROOT, nothing());
    assert!(!world.target("plain").forward_agent);
    // The inventory wins over the file.
    world.server("said", FolderId::ROOT, lent(false));
    assert!(!world.target("said").forward_agent);
}

#[test]
fn a_summary_on_connecting_is_asked_by_a_server_or_a_folder() {
    let mut world = World::new();
    let said = |summary| ServerSettings {
        summary: Some(summary),
        ..nothing()
    };
    let folder = world.folder(FolderId::ROOT, "f", said(true));
    world.server("web", folder, nothing());
    world.server("quiet", folder, said(false));
    world.server("plain", FolderId::ROOT, nothing());
    let defaults = world.defaults();
    let summary = |name: &str| destination(name, "", "", &defaults).unwrap().summary;
    assert!(summary("web"));
    assert!(!summary("quiet"));
    // Nothing is read unless something asks for it.
    assert!(!summary("plain"));
    assert!(!summary("alice@elsewhere.example.test"));
}

#[test]
fn filling_the_prompts_of_sudo_and_su_is_off_unless_a_server_or_folder_asks() {
    let mut world = World::new();
    let said = |fill| ServerSettings {
        fill_passwords: Some(fill),
        ..nothing()
    };
    let folder = world.folder(FolderId::ROOT, "f", said(true));
    world.server("web", folder, nothing());
    world.server("quiet", folder, said(false));
    world.server("plain", FolderId::ROOT, nothing());
    let defaults = world.defaults();
    let fill = |name: &str| destination(name, "", "", &defaults).unwrap().fill_passwords;
    assert!(fill("web"));
    assert!(!fill("quiet"));
    assert!(!fill("plain"));
    assert!(!fill("alice@elsewhere.example.test"));
}

#[test]
fn filling_can_be_asked_everywhere_and_refused_by_a_server_or_folder() {
    let mut world = World::new();
    let said = |fill| ServerSettings {
        fill_passwords: Some(fill),
        ..nothing()
    };
    let refusing = world.folder(FolderId::ROOT, "f", said(false));
    world.server("quiet", refusing, nothing());
    world.server("loud", refusing, said(true));
    world.server("plain", FolderId::ROOT, nothing());
    world.organisation.set_fill_everywhere(true);
    let defaults = world.defaults();
    let fill = |name: &str| destination(name, "", "", &defaults).unwrap().fill_passwords;
    assert!(fill("plain"));
    // Also a server typed by hand, which no folder holds.
    assert!(fill("alice@elsewhere.example.test"));
    assert!(!fill("quiet"));
    assert!(fill("loud"));
}

const TMUX: &str = "command -v tmux >/dev/null 2>&1 && exec tmux new-session -A -s 'sgkterm-NAME' \
|| echo 'SGKterm: tmux is not installed on this server.'";

fn tmux_for(name: &str) -> String {
    TMUX.replace("NAME", name)
}

#[test]
fn resuming_with_tmux_is_off_unless_a_server_or_folder_asks_and_comes_last() {
    let mut world = World::new();
    let said = |resume| ServerSettings {
        resume: Some(resume),
        ..nothing()
    };
    let script = |text: &str| ServerSettings {
        script: Some(text.to_owned()),
        ..nothing()
    };
    let folder = world.folder(FolderId::ROOT, "f", said(true));
    let inner = world.folder(folder, "inner", script("cd /srv"));
    world.server("web", inner, nothing());
    world.server("quiet", folder, said(false));
    world.server("plain", FolderId::ROOT, nothing());
    // Typed after every line of the script, which the shell of the server runs
    // before it is replaced.
    world.server(
        "own",
        folder,
        ServerSettings {
            script: Some(String::new()),
            ..nothing()
        },
    );
    let defaults = world.defaults();
    let lines = |name: &str| destination(name, "", "", &defaults).unwrap().script;
    assert_eq!(lines("web"), ["cd /srv".to_owned(), tmux_for("web")]);
    assert!(lines("quiet").is_empty());
    assert!(lines("plain").is_empty());
    assert_eq!(lines("own"), [tmux_for("own")]);
    assert!(lines("alice@elsewhere.example.test").is_empty());
    // The server whose session is looked at for other clients: only when resuming.
    let session = |name: &str| destination(name, "", "", &defaults).unwrap().tmux_session;
    assert_eq!(session("web").as_deref(), Some("web"));
    assert_eq!(session("own").as_deref(), Some("own"));
    assert_eq!(session("quiet"), None);
    assert_eq!(session("plain"), None);
    assert_eq!(session("alice@elsewhere.example.test"), None);
}

#[test]
fn recording_is_off_unless_a_server_or_folder_asks_and_off_cuts_it() {
    let mut world = World::new();
    let said = |record| ServerSettings {
        record: Some(record),
        ..nothing()
    };
    let folder = world.folder(FolderId::ROOT, "f", said(Record::Text));
    world.server("web", folder, nothing());
    world.server("quiet", folder, said(Record::Off));
    world.server("replayed", folder, said(Record::Replay));
    world.server("plain", FolderId::ROOT, nothing());
    let defaults = world.defaults();
    let record = |name: &str| destination(name, "", "", &defaults).unwrap().record;
    assert_eq!(record("web"), Some(Kind::Text));
    assert_eq!(record("quiet"), None);
    assert_eq!(record("replayed"), Some(Kind::Replay));
    assert_eq!(record("plain"), None);
    assert_eq!(record("alice@elsewhere.example.test"), None);
}

#[test]
fn an_agent_comes_from_a_server_or_folder_before_the_ssh_configuration() {
    let said = |agent: &str| ServerSettings {
        agent: Some(agent.to_owned()),
        ..nothing()
    };
    let mut world =
        World::configured("Host configured.example.test\n  IdentityAgent /run/from-file\n");
    let folder = world.folder(FolderId::ROOT, "f", said("/run/folder.sock"));
    world.server("web", folder, nothing());
    world.server("own", folder, said("~/agents/own.sock"));
    world.server("none", folder, said("none"));
    world.server("configured", folder, nothing());
    world.server("plain", FolderId::ROOT, nothing());
    let home = world.home.path().to_path_buf();
    // A server and then its folders say; the file and the usual agent follow.
    assert_eq!(
        world.target("web").agent,
        Some(PathBuf::from("/run/folder.sock"))
    );
    assert_eq!(
        world.target("own").agent,
        Some(home.join("agents/own.sock"))
    );
    assert_eq!(world.target("none").agent, None);
    assert_eq!(
        world.target("configured").agent,
        Some(PathBuf::from("/run/folder.sock")),
        "the inventory outranks IdentityAgent"
    );
    assert_eq!(
        world.target("plain").agent,
        Some(PathBuf::from("/run/agent"))
    );
    // Without a word from the inventory, the file still says.
    let mut world =
        World::configured("Host configured.example.test\n  IdentityAgent /run/from-file\n");
    world.server("configured", FolderId::ROOT, nothing());
    assert_eq!(
        world.target("configured").agent,
        Some(PathBuf::from("/run/from-file"))
    );
}

#[test]
fn an_agent_that_cannot_be_applied_is_refused() {
    let mut world = World::new();
    let folder = world.organisation.add_folder(FolderId::ROOT, "f").unwrap();
    let mut set = |agent: &str| {
        let settings = ServerSettings {
            agent: Some(agent.to_owned()),
            ..nothing()
        };
        world.organisation.set_folder_settings(folder, settings)
    };
    for bad in ["relative/agent.sock", "/run/a\nb", "~other/agent"] {
        assert!(set(bad).is_err(), "{bad:?} was accepted");
    }
    for good in ["/run/agent.sock", "~/agent.sock", "none", ""] {
        assert!(set(good).is_ok(), "{good:?} was refused");
    }
}

#[test]
fn a_proxy_comes_from_a_server_or_folder_and_empty_cuts_it() {
    use sgkterm_core::ssh::{ProxyKind, ProxySpec};
    let mut world = World::new();
    let said = |proxy: &str| ServerSettings {
        proxy: Some(proxy.to_owned()),
        ..nothing()
    };
    let folder = world.folder(
        FolderId::ROOT,
        "f",
        said("socks5://alice@proxy.example.test"),
    );
    world.server("web", folder, nothing());
    world.server("direct", folder, said(""));
    world.server("own", folder, said("http://other.example.test:8080"));
    world.server("plain", FolderId::ROOT, nothing());
    let defaults = world.defaults();
    let proxy = |name: &str| destination(name, "", "", &defaults).unwrap().proxy;
    assert_eq!(
        proxy("web"),
        Some(ProxySpec {
            kind: ProxyKind::Socks5,
            user: Some("alice".to_owned()),
            host: "proxy.example.test".to_owned(),
            port: 1080
        })
    );
    assert_eq!(proxy("direct"), None);
    assert_eq!(proxy("own").unwrap().port, 8080);
    assert_eq!(proxy("plain"), None);
    assert_eq!(proxy("alice@elsewhere.example.test"), None);
}

#[test]
fn the_name_of_the_tmux_session_keeps_only_what_tmux_and_a_shell_accept() {
    let mut world = World::new();
    let resume = ServerSettings {
        resume: Some(true),
        ..nothing()
    };
    let name = "Web 1.exa'mple-é";
    world
        .organisation
        .add_server(NewServer {
            name: name.to_owned(),
            address: "odd.example.test".to_owned(),
            settings: resume,
            ..NewServer::default()
        })
        .unwrap();
    let defaults = world.defaults();
    let lines = destination(name, "", "", &defaults).unwrap().script;
    assert_eq!(lines, [tmux_for("Web-1-exa-mple--")]);
    assert!(lines[0].chars().all(|c| !c.is_control()));
}

#[test]
fn opening_scripts_add_up_from_the_top_folder_to_the_server() {
    let mut world = World::new();
    let script = |text: &str| ServerSettings {
        script: Some(text.to_owned()),
        ..nothing()
    };
    let top = world.folder(FolderId::ROOT, "top", script("cd /srv"));
    let inner = world.folder(top, "inner", script("ls"));
    world.server("web", inner, script("pwd"));
    world.server("plain", inner, nothing());
    world.server("alone", FolderId::ROOT, nothing());
    let defaults = world.defaults();
    let lines = |name: &str| destination(name, "", "", &defaults).unwrap().script;
    assert_eq!(lines("web"), ["cd /srv", "ls", "pwd"]);
    assert_eq!(lines("plain"), ["cd /srv", "ls"]);
    assert!(lines("alone").is_empty());
    assert!(lines("alice@elsewhere.example.test").is_empty());
}

#[test]
fn an_empty_script_cuts_what_the_folders_above_add() {
    let mut world = World::new();
    let script = |text: &str| ServerSettings {
        script: Some(text.to_owned()),
        ..nothing()
    };
    let top = world.folder(FolderId::ROOT, "top", script("cd /srv"));
    let cut = world.folder(top, "cut", script(""));
    let below = world.folder(cut, "below", script("ls"));
    world.server("web", below, nothing());
    world.server("bare", cut, nothing());
    world.server("own", top, script(""));
    let defaults = world.defaults();
    let lines = |name: &str| destination(name, "", "", &defaults).unwrap().script;
    // What is under the cut adds up again.
    assert_eq!(lines("web"), ["ls"]);
    assert!(lines("bare").is_empty());
    assert!(lines("own").is_empty());
}

#[test]
fn a_discovered_server_inherits_too_and_keeps_the_keys_of_the_directory() {
    let mut world = World::new();
    world.discover(&["web", "db"]);
    // Without anything set, the account is that of the realm.
    assert_eq!(world.target("web").account(), "realmuser@web.sgkterm.test");
    world
        .organisation
        .set_folder_settings(FolderId::UNSORTED, port(2222))
        .unwrap();
    assert_eq!(
        world.target("web").account(),
        "realmuser@web.sgkterm.test:2222"
    );
    let folder = world.folder(FolderId::ROOT, "f", user("operator"));
    world
        .organisation
        .place(
            &[ServerId::Discovered("web.sgkterm.test".to_owned())],
            folder,
        )
        .unwrap();
    // By its full name, its short name, or any case.
    for written in ["web.sgkterm.test", "web", "WEB.SGKterm.test"] {
        let hop = world.target(written);
        assert_eq!(hop.account(), "operator@web.sgkterm.test", "{written}");
        assert_eq!(hop.directory_keys, ["ssh-ed25519 web"]);
        assert_eq!(hop.alias.as_deref(), Some("web.sgkterm.test"));
    }
}

#[test]
fn a_server_is_designated_by_its_name_or_its_path() {
    let mut world = World::new();
    let a = world.folder(FolderId::ROOT, "a", nothing());
    let b = world.folder(a, "b c", nothing());
    let only = world.server("only", b, user("only"));
    let deep = world.server("db", b, user("deep"));
    let top = world.server("db", FolderId::ROOT, user("top"));
    assert_eq!(world.target("ONLY").user, "only");
    assert_eq!(world.target("a/B C/db").user, "deep");
    assert_eq!(world.target("/db").user, "top");
    assert_eq!(
        world.target("root@/db:2200").account(),
        "root@db.example.test:2200"
    );
    assert_eq!(
        route("db", "", "", &world.defaults()),
        Err(RouteError::Ambiguous {
            name: "db".to_owned(),
            candidates: vec!["/db".to_owned(), "a/b c/db".to_owned()],
        })
    );
    assert_eq!(
        route("a/db", "", "", &world.defaults()),
        Err(RouteError::Invalid("a/db".to_owned()))
    );
    let catalog = world.defaults().catalog;
    let written = |id: &ServerId| catalog.designation(catalog.entry(id).unwrap());
    assert_eq!(written(&only), "only");
    assert_eq!(written(&deep), "a/b c/db");
    assert_eq!(written(&top), "/db");
}

#[test]
fn the_full_name_of_a_discovered_server_is_always_its_own() {
    let mut world = World::new();
    world.discover(&["web"]);
    let manual = world.server("web.sgkterm.test", FolderId::ROOT, user("manual"));
    assert_eq!(world.target("web.sgkterm.test").user, "realmuser");
    assert_eq!(world.target("/web.sgkterm.test").user, "manual");
    let catalog = world.defaults().catalog;
    assert_eq!(
        catalog.designation(catalog.entry(&manual).unwrap()),
        "/web.sgkterm.test"
    );
}

#[test]
fn a_name_of_the_inventory_comes_before_the_configuration_and_short_names() {
    let config = "Host web\n  HostName configured.test\n";
    let mut world = World::configured(config);
    world.discover(&["db"]);
    assert_eq!(world.target("web").address.host(), "configured.test");
    world.server("web", FolderId::ROOT, nothing());
    world.server("db", FolderId::ROOT, nothing());
    // A block written for the name is not for this other machine.
    assert_eq!(world.target("web").address.host(), "web.example.test");
    assert_eq!(world.target("db").address.host(), "db.example.test");
}

#[test]
fn a_linked_server_is_read_from_the_configuration_under_its_name() {
    let config = "Host web\n  HostName 192.0.2.7\n  User deploy\n  Port 2222\n";
    let mut world = World::configured(config);
    let folder = world.folder(FolderId::ROOT, "f", nothing());
    world.linked("web", folder);
    let hop = world.target("f/web");
    assert_eq!(hop.account(), "deploy@192.0.2.7:2222");
    assert_eq!(hop.alias.as_deref(), Some("web"));
    // The inventory wins over the block written for it.
    world
        .organisation
        .set_folder_settings(folder, user("folder"))
        .unwrap();
    assert_eq!(world.target("web").account(), "folder@192.0.2.7:2222");
    // Its address designates it.
    assert_eq!(world.target("192.0.2.7:2222").user, "folder");
    // Gone from the file, it is not guessed.
    world.linked("lost", folder);
    assert_eq!(
        route("lost", "", "", &world.defaults()),
        Err(RouteError::Unlinked("lost".to_owned()))
    );
}

#[test]
fn an_address_designates_the_only_server_at_that_port() {
    let mut world = World::new();
    world.server(
        "web",
        FolderId::ROOT,
        ServerSettings {
            user: Some("deploy".to_owned()),
            port: Some(2222),
            ..nothing()
        },
    );
    assert_eq!(
        world.target("WEB.example.test:2222").account(),
        "deploy@WEB.example.test:2222"
    );
    // Another port, another server.
    assert_eq!(world.target("web.example.test").user, "local");
    // Two candidates: nothing is guessed.
    world.server("again", FolderId::ROOT, nothing());
    world
        .organisation
        .update_server(
            3,
            NewServer {
                name: "again".to_owned(),
                address: "web.example.test".to_owned(),
                settings: port(2222),
                ..NewServer::default()
            },
        )
        .unwrap();
    assert_eq!(world.target("web.example.test:2222").user, "local");
}

#[test]
fn a_session_takes_the_colour_of_its_server() {
    let mut world = World::new();
    world.discover(&["web"]);
    let red = ServerSettings {
        colour: Some(AlertColour::Red),
        ..nothing()
    };
    let production = world.folder(FolderId::ROOT, "Production", red.clone());
    let inner = world.folder(production, "Inner", nothing());
    world.server("db", inner, nothing());
    let named = |name: &str| AlertLabel::Folder(name.to_owned());
    assert_eq!(world.colour("db"), Some((AlertColour::Red, named("Inner"))));
    // Typed by hand, by its address.
    assert_eq!(
        world.colour("root@db.example.test"),
        Some((AlertColour::Red, named("Inner")))
    );
    world.server("alone", FolderId::ROOT, red.clone());
    assert_eq!(
        world.colour("alone"),
        Some((AlertColour::Red, AlertLabel::Server("alone".to_owned())))
    );
    world
        .organisation
        .set_folder_settings(FolderId::UNSORTED, red.clone())
        .unwrap();
    assert_eq!(
        world.colour("web"),
        Some((AlertColour::Red, AlertLabel::Unsorted))
    );
    assert_eq!(world.colour("elsewhere.test"), None);
}

#[test]
fn candidates_colour_a_session_only_when_they_agree() {
    let mut world = World::new();
    let colour = |colour| ServerSettings {
        colour: Some(colour),
        ..nothing()
    };
    let same_address = |world: &mut World, name: &str, settings| {
        world
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: "shared.test".to_owned(),
                settings,
                ..NewServer::default()
            })
            .unwrap()
    };
    same_address(&mut world, "a", colour(AlertColour::Red));
    let b = same_address(&mut world, "b", colour(AlertColour::Red));
    assert_eq!(
        world.colour("shared.test"),
        Some((
            AlertColour::Red,
            AlertLabel::Server("shared.test".to_owned())
        ))
    );
    world
        .organisation
        .set_settings(&ServerId::Manual(b), colour(AlertColour::Blue))
        .unwrap();
    assert_eq!(world.colour("shared.test"), None);
}

#[test]
fn the_names_of_the_inventory_are_offered() {
    let config = "Host configured\n  HostName configured.test\n";
    let mut world = World::configured(config);
    world.discover(&["web"]);
    let a = world.folder(FolderId::ROOT, "a", nothing());
    world.server("db", a, nothing());
    world.server("db", FolderId::ROOT, nothing());
    world.server("configured", FolderId::ROOT, nothing());
    let mut names = world.defaults().offered_names();
    names.sort();
    assert_eq!(names, ["/db", "a/db", "configured", "web.sgkterm.test"]);
}

#[test]
fn an_empty_catalog_changes_nothing() {
    let mut defaults = World::new().defaults();
    defaults.directory = BTreeMap::new();
    assert_eq!(
        route("host.test", "", "", &defaults).unwrap()[0].account(),
        "local@host.test"
    );
}

fn sensitive(sensitive: bool) -> ServerSettings {
    ServerSettings {
        sensitive: Some(sensitive),
        ..nothing()
    }
}

#[test]
fn the_sensitive_mark_is_inherited_and_may_be_taken_back_below() {
    let mut world = World::new();
    let production = world.folder(FolderId::ROOT, "production", sensitive(true));
    world.server("db", production, nothing());
    world.server("sandbox", production, sensitive(false));
    world.server("tool", FolderId::ROOT, nothing());
    let marked = |server: &str| {
        destination(server, "", "", &world.defaults())
            .unwrap()
            .sensitive
    };
    assert!(marked("db"));
    assert!(marked("bob@db:2222"));
    assert!(!marked("sandbox"));
    assert!(!marked("tool"));
    assert!(!marked("unknown.example.test"));
    // Its address names it too.
    assert!(marked("db.example.test"));
}

#[test]
fn an_address_that_may_be_a_sensitive_server_is_treated_as_one() {
    let mut world = World::new();
    let production = world.folder(FolderId::ROOT, "production", sensitive(true));
    let other = world.folder(FolderId::ROOT, "other", nothing());
    for (name, folder) in [("one", production), ("two", other)] {
        world
            .organisation
            .add_server(NewServer {
                name: name.to_owned(),
                address: "shared.example.test".to_owned(),
                folder,
                ..NewServer::default()
            })
            .unwrap();
    }
    let opening = destination("shared.example.test", "", "", &world.defaults()).unwrap();
    assert!(opening.sensitive);
    // Crossing a sensitive server does not make the destination one.
    world.server(
        "behind",
        other,
        through(vec![Jump::Written("one".to_owned())]),
    );
    assert!(
        !destination("behind", "", "", &world.defaults())
            .unwrap()
            .sensitive
    );
}
