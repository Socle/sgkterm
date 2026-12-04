// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Saved tunnels, those the SSH configuration writes, their state and their
//! screen. Every file here is invented.

use std::{fs, path::PathBuf};

use sgkterm_core::{
    dialog::{Dialog, Role, Target},
    i18n::Language,
    inventory::{Catalog, FolderId, Inventory, LoadError, NewServer, Organisation, ServerId},
    origin::Origin,
    recent::Destination,
    session::{Progress, SessionEnd, SessionEvent},
    ssh::{Defaults, Delegation, Forward, SshConfig, SshError},
    tunnel_list::{Light, TunnelAction, TunnelList, offered},
    tunnels::{
        Activity, NewTunnel, State, Tunnel, TunnelError, TunnelKey, Tunnels, exposed_address,
    },
};

fn remote(server: &str) -> Origin {
    Origin::Remote {
        typed: Destination::new(server, "", ""),
        server: None,
    }
}

fn local(port: u16, host: &str, host_port: u16) -> Forward {
    Forward::Local {
        bind: None,
        port,
        host: host.to_owned(),
        host_port,
    }
}

fn tunnel(name: &str, forward: Forward) -> NewTunnel {
    NewTunnel {
        name: name.to_owned(),
        origin: remote("gate"),
        forward,
    }
}

#[test]
fn tunnels_are_written_and_read_back() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("tunnels.toml");
    assert!(Tunnels::load(&file).unwrap().all().is_empty());
    let mut tunnels = Tunnels::default();
    tunnels
        .add(NewTunnel {
            origin: Origin::Remote {
                typed: Destination::new("bob@gate:2222", "hop", "~/.ssh/other"),
                server: Some(ServerId::Manual(4)),
            },
            ..tunnel(" web ", local(8080, "web.example.test", 80))
        })
        .unwrap();
    tunnels
        .add(tunnel(
            "back",
            Forward::Remote {
                bind: Some("0.0.0.0".to_owned()),
                port: 0,
                host: "::1".to_owned(),
                host_port: 3000,
            },
        ))
        .unwrap();
    tunnels
        .add(tunnel("proxy", Forward::Dynamic { port: 1080 }))
        .unwrap();
    tunnels.save(&file).unwrap();
    let read = Tunnels::load(&file).unwrap();
    assert_eq!(read, tunnels);
    let names: Vec<&str> = read.all().iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["back", "proxy", "web"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_tunnel_that_cannot_be_opened_is_refused() {
    let mut tunnels = Tunnels::default();
    let id = tunnels.add(tunnel("a", local(1, "db", 5432))).unwrap();
    let refused = |new| tunnels.clone().add(new).unwrap_err();
    assert_eq!(
        refused(tunnel(" ", local(1, "db", 1))),
        TunnelError::BadName
    );
    assert_eq!(
        refused(tunnel("A", local(2, "db", 1))),
        TunnelError::NameTaken
    );
    for server in ["", "-x", " ", "x\u{7}"] {
        let new = NewTunnel {
            origin: remote(server),
            ..tunnel("b", local(1, "db", 1))
        };
        assert_eq!(refused(new), TunnelError::BadServer, "{server:?}");
    }
    let new = NewTunnel {
        origin: Origin::Local,
        ..tunnel("b", local(1, "db", 1))
    };
    assert_eq!(refused(new), TunnelError::BadServer);
    for host in ["", "a b", "x\u{1b}", "-o"] {
        assert_eq!(
            refused(tunnel("b", local(1, host, 1))),
            TunnelError::BadDestination,
            "{host:?}"
        );
    }
    assert_eq!(
        refused(tunnel("b", local(1, "db", 0))),
        TunnelError::BadDestination
    );
    let bound = Forward::Local {
        bind: Some("a b".to_owned()),
        port: 1,
        host: "db".to_owned(),
        host_port: 1,
    };
    assert_eq!(refused(tunnel("b", bound)), TunnelError::BadAddress);
    assert_eq!(tunnels.remove(id).unwrap().name, "a");
    assert_eq!(tunnels.remove(id), None);
    assert_eq!(
        tunnels.update(id, tunnel("a", local(1, "db", 1))),
        Err(TunnelError::Gone)
    );
}

#[test]
fn a_damaged_or_newer_file_is_not_taken_for_an_empty_one() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("tunnels.toml");
    let one =
        "[[tunnel]]\nid = 1\nname = \"a\"\nserver = \"gate\"\nkind = \"dynamic\"\nport = 1080\n";
    for damaged in [
        "[".to_owned(),
        one.to_owned(),
        format!("version = 1\n{one}{one}"),
        format!("version = 1\n{one}surprise = 1\n"),
        // A proxy neither listens elsewhere nor has a destination.
        format!("version = 1\n{one}listen = \"0.0.0.0\"\n"),
        format!("version = 1\n{one}host = \"db\"\n"),
        format!("version = 1\n{}", one.replace("dynamic", "local")),
    ] {
        fs::write(&file, &damaged).unwrap();
        assert!(
            matches!(Tunnels::load(&file), Err(LoadError::Damaged(_))),
            "{damaged}"
        );
    }
    fs::write(&file, "version = 2\nx = 1\n").unwrap();
    assert_eq!(Tunnels::load(&file), Err(LoadError::Newer));
    fs::write(&file, format!("version = 1\n{one}")).unwrap();
    assert_eq!(Tunnels::load(&file).unwrap().all().len(), 1);
}

#[test]
fn only_listening_beyond_this_computer_exposes_a_tunnel() {
    let local = |bind: Option<&str>| Forward::Local {
        bind: bind.map(str::to_owned),
        port: 1,
        host: "db".to_owned(),
        host_port: 1,
    };
    for within in [
        None,
        Some("127.0.0.1"),
        Some("::1"),
        Some("localhost"),
        Some("127.8.0.1"),
    ] {
        assert_eq!(exposed_address(&local(within)), None, "{within:?}");
    }
    for beyond in ["0.0.0.0", "::", "192.0.2.7", "gateway.example.test"] {
        assert_eq!(exposed_address(&local(Some(beyond))), Some(beyond));
    }
    assert_eq!(exposed_address(&Forward::Dynamic { port: 1 }), None);
    let remote = Forward::Remote {
        bind: Some("0.0.0.0".to_owned()),
        port: 1,
        host: "db".to_owned(),
        host_port: 1,
    };
    assert_eq!(exposed_address(&remote), Some("0.0.0.0"));
}

fn config(content: &str) -> (tempfile::TempDir, SshConfig) {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config");
    fs::write(&file, content).unwrap();
    let config = SshConfig::load(&file, home.path()).unwrap();
    (home, config)
}

#[test]
fn the_forwardings_of_the_configuration_are_read() {
    let (_home, config) = config(
        "Host db\n  LocalForward 5432 localhost:5432\n  \
         LocalForward 127.0.0.1:8080 web.example.test:80\n  \
         RemoteForward [::1]:9000 [2001:db8::1]:22\n  DynamicForward 1080\n  \
         LocalForward *:7000 inner:7\n  \
         # What cannot be read or opened is left aside.\n  \
         LocalForward 70000 a:1\n  LocalForward 1 /run/socket\n  RemoteForward 1234\n  \
         LocalForward 2 %h:2\n  DynamicForward 0.0.0.0:1081\n\
         Host other\n  User someone\n",
    );
    let forwards = config.forwards("db");
    assert_eq!(
        forwards,
        [
            local(5432, "localhost", 5432),
            Forward::Local {
                bind: Some("127.0.0.1".to_owned()),
                port: 8080,
                host: "web.example.test".to_owned(),
                host_port: 80,
            },
            Forward::Remote {
                bind: Some("::1".to_owned()),
                port: 9000,
                host: "2001:db8::1".to_owned(),
                host_port: 22,
            },
            Forward::Dynamic { port: 1080 },
            Forward::Local {
                bind: Some("0.0.0.0".to_owned()),
                port: 7000,
                host: "inner".to_owned(),
                host_port: 7,
            },
        ]
    );
    assert!(config.forwards("other").is_empty());
}

#[test]
fn the_screen_offers_the_saved_tunnels_then_those_of_the_configuration() {
    let (_home, config) = config(
        "Host gate\n  LocalForward 5432 db:5432\n  DynamicForward 1080\nHost idle\n  User a\n",
    );
    let mut tunnels = Tunnels::default();
    let id = tunnels.add(tunnel("web", local(8080, "web", 80))).unwrap();
    let offered = offered(&tunnels, &config);
    let keys: Vec<&TunnelKey> = offered.iter().map(|one| &one.key).collect();
    assert_eq!(
        keys,
        [
            &TunnelKey::Saved(id),
            &TunnelKey::Configured("gate".to_owned(), 0),
            &TunnelKey::Configured("gate".to_owned(), 1),
        ]
    );
    assert_eq!(offered[1].tunnel.origin, remote("gate"));
    assert_eq!(offered[1].tunnel.name, "gate");
}

fn listed() -> (Vec<Tunnel>, TunnelList) {
    let mut tunnels = Tunnels::default();
    tunnels.add(tunnel("a", local(1, "db", 5432))).unwrap();
    tunnels
        .add(tunnel("b", Forward::Dynamic { port: 1080 }))
        .unwrap();
    let list = TunnelList::new(offered(&tunnels, &SshConfig::default()));
    (tunnels.all().to_vec(), list)
}

#[test]
fn each_row_says_where_a_tunnel_leads_and_how_it_is() {
    let (_, mut list) = listed();
    let mut activity = Activity::default();
    let rows = list.rows(Language::English, |_| None);
    assert_eq!(rows[0].title, "a");
    assert_eq!(
        rows[0].detail,
        "This computer:1 → db:5432, through gate — stopped"
    );
    assert_eq!(
        rows[1].detail,
        "SOCKS proxy on port 1080, through gate — stopped"
    );

    let opening = SessionEvent::Progress(Progress::Connecting {
        server: "gate".to_owned(),
    });
    assert!(activity.follow(&opening));
    let running = |activity: &Activity, list: &TunnelList| {
        let shown = list.rows(Language::English, |_| Some(activity));
        shown[0].detail.clone()
    };
    assert!(running(&activity, &list).ends_with("— connecting"));
    activity.follow(&SessionEvent::Progress(Progress::Listening { port: 4000 }));
    assert!(running(&activity, &list).ends_with("— open on port 4000"));
    assert_eq!(activity.state, State::Listening(4000));
    assert!(activity.is_active());
    activity.follow(&SessionEvent::Progress(Progress::ForwardFailed {
        destination: "db:5432".to_owned(),
    }));
    assert!(running(&activity, &list).ends_with("— open on port 4000; could not reach db:5432"));
    // Output and questions change nothing here.
    assert!(!activity.follow(&SessionEvent::Output(Vec::new())));

    let lost = SshError::ConnectionLost {
        server: "gate".to_owned(),
    };
    activity.follow(&SessionEvent::Closed(SessionEnd::Failed(lost.clone())));
    assert_eq!(activity.state, State::Failed(lost));
    assert!(!activity.is_active());
    assert!(running(&activity, &list).contains("gate"));
    // Stopped by the user, it is merely stopped.
    activity.follow(&SessionEvent::Closed(SessionEnd::Failed(
        SshError::Cancelled,
    )));
    assert_eq!(activity.state, State::Stopped);
    list.choose(1);
    assert_eq!(list.selected(), Some(1));
}

#[test]
fn the_list_keeps_its_choice_and_asks_before_removing() {
    let (tunnels, mut list) = listed();
    assert_eq!(list.chosen().unwrap().key, TunnelKey::Saved(tunnels[0].id));
    list.next();
    list.next();
    list.previous();
    assert_eq!(list.chosen().unwrap().tunnel.name, "b");
    assert_eq!(list.request_removal(), None);
    list.previous();
    assert!(!list.armed());
    list.request_removal();
    assert_eq!(list.request_removal(), Some(tunnels[0].id));
    // Shown anew, the choice stays on the same tunnel.
    list.choose(1);
    let mut kept = Tunnels::default();
    for one in [&tunnels[1], &tunnels[0]] {
        kept.add(NewTunnel {
            name: format!("z-{}", one.name),
            origin: one.origin.clone(),
            forward: one.forward.clone(),
        })
        .unwrap();
    }
    list.show(offered(&kept, &SshConfig::default()));
    assert!(list.chosen().is_some());
    // What the configuration writes is not removed here.
    let (_home, config) = config("Host gate\n  DynamicForward 1080\n");
    list.show(offered(&Tunnels::default(), &config));
    assert_eq!(list.request_removal(), None);
    assert!(!list.armed());
}

fn defaults(organisation: &Organisation) -> Defaults {
    Defaults {
        user: "local".to_owned(),
        home: PathBuf::from("/nowhere"),
        agent: None,
        config: SshConfig::default(),
        delegation: Delegation::Never,
        directory: Default::default(),
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), organisation),
    }
}

fn fill(form: &mut Dialog, rank: usize, text: &str) {
    form.focus(Target::Field(rank));
    let field = form.field_mut().unwrap();
    field.select_all();
    field.backspace();
    field.insert(text);
}

#[test]
fn a_tunnel_is_written_in_a_form_tied_to_a_server_of_the_inventory() {
    let mut organisation = Organisation::default();
    let gate = organisation
        .add_server(NewServer {
            name: "gate".to_owned(),
            address: "gate.example.test".to_owned(),
            folder: FolderId::ROOT,
            ..NewServer::default()
        })
        .unwrap();
    let mut tunnels = Tunnels::default();
    for language in Language::ALL {
        let form = Dialog::tunnel_form(language, None, &tunnels);
        assert_eq!(form.fields.len(), 7, "{language:?}");
        assert_eq!(form.choices.len(), 1);
    }
    let mut form = Dialog::tunnel_form(Language::English, None, &tunnels);
    // Name, server, listening port, destination.
    fill(&mut form, 0, "base");
    fill(&mut form, 1, "gate");
    fill(&mut form, 2, "15432");
    fill(&mut form, 3, "db.example.test:5432");
    assert!(
        form.save_tunnel(Language::English, &mut tunnels, &defaults(&organisation)),
        "{:?}",
        form.error
    );
    let saved = &tunnels.all()[0];
    assert_eq!(saved.forward, local(15432, "db.example.test", 5432));
    assert_eq!(
        saved.origin,
        Origin::Remote {
            typed: Destination::new("gate", "", ""),
            server: Some(ServerId::Manual(gate)),
        }
    );

    // Read back into its form, saved unchanged, nothing changes.
    let id = saved.id;
    let before = tunnels.clone();
    let mut form = Dialog::tunnel_form(Language::English, Some(id), &tunnels);
    assert_eq!(form.fields[3].input.text(), "db.example.test:5432");
    assert!(form.save_tunnel(Language::English, &mut tunnels, &defaults(&organisation)));
    assert_eq!(tunnels, before);

    // A proxy has no destination; a wrong port is said.
    let mut form = Dialog::tunnel_form(Language::English, None, &tunnels);
    fill(&mut form, 0, "proxy");
    fill(&mut form, 1, "gate");
    fill(&mut form, 2, "99999");
    form.cycle_choice(0, true);
    form.cycle_choice(0, true);
    assert!(!form.save_tunnel(Language::English, &mut tunnels, &defaults(&organisation)));
    assert!(form.error.is_some());
    fill(&mut form, 2, "1080");
    assert!(form.save_tunnel(Language::English, &mut tunnels, &defaults(&organisation)));
    assert_eq!(tunnels.all()[1].forward, Forward::Dynamic { port: 1080 });
}

#[test]
fn a_question_says_which_tunnel_asks() {
    assert_eq!(Language::French.tunnel_asking("base\u{7}"), "Tunnel : base");
    assert_eq!(Language::English.tunnel_asking("base"), "Tunnel: base");
    assert_eq!(Language::Spanish.tunnel_asking("base"), "Túnel: base");
}

#[test]
fn listening_beyond_this_computer_is_confirmed_and_return_does_not() {
    for language in Language::ALL {
        let mut dialog = Dialog::expose_tunnel(language, "0.0.0.0\u{7}");
        let body = dialog.body.join(" ");
        assert!(body.contains("0.0.0.0") && !body.contains('\u{7}'));
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept), "{language:?}");
    }
}

#[test]
fn each_entry_of_the_panel_offers_what_can_be_done_with_its_tunnel() {
    let (tunnels, mut list) = listed();
    let first = TunnelKey::Saved(tunnels[0].id);
    let actions = |list: &TunnelList, activity: Option<&Activity>, asking: bool| {
        let entries = list.entries(
            Language::English,
            |key| activity.filter(|_| *key == first),
            |key| asking && *key == first,
        );
        let entry = &entries[0];
        let actions: Vec<_> = entry.buttons.iter().map(|button| button.action).collect();
        assert!(
            entry
                .buttons
                .iter()
                .all(|button| !button.tooltip.is_empty())
        );
        (entry.light, actions)
    };
    use TunnelAction::{Answer, Edit, Remove, Start, Stop};
    assert_eq!(
        actions(&list, None, false),
        (Light::Off, vec![Start, Edit, Remove])
    );
    let mut activity = Activity::default();
    activity.follow(&SessionEvent::Progress(Progress::Connecting {
        server: "gate".to_owned(),
    }));
    assert_eq!(
        actions(&list, Some(&activity), false),
        (Light::Opening, vec![Stop])
    );
    // A question may be answered, or its tunnel given up.
    assert_eq!(
        actions(&list, Some(&activity), true),
        (Light::Asking, vec![Answer, Stop])
    );
    activity.follow(&SessionEvent::Progress(Progress::Listening { port: 4000 }));
    assert_eq!(
        actions(&list, Some(&activity), false),
        (Light::Open, vec![Stop])
    );
    activity.follow(&SessionEvent::Closed(SessionEnd::Failed(
        SshError::ConnectionLost {
            server: "gate".to_owned(),
        },
    )));
    assert_eq!(
        actions(&list, Some(&activity), false),
        (Light::Failed, vec![Start, Edit, Remove])
    );
    // Removed by its own button, pressed twice.
    let second = TunnelKey::Saved(tunnels[1].id);
    list.choose(0);
    assert_eq!(list.request_removal_of(&second), None);
    let entries = list.entries(Language::English, |_| None, |_| false);
    assert!(entries[1].chosen && !entries[0].chosen);
    assert!(entries[1].buttons.iter().any(|button| button.armed));
    assert!(!entries[0].buttons.iter().any(|button| button.armed));
    assert_eq!(list.request_removal_of(&second), Some(tunnels[1].id));
}

#[test]
fn a_tunnel_of_the_configuration_is_only_started_and_stopped() {
    let (_home, config) = config("Host gate\n  DynamicForward 1080\n");
    let list = TunnelList::new(offered(&Tunnels::default(), &config));
    let entries = list.entries(Language::English, |_| None, |_| false);
    let actions: Vec<_> = entries[0]
        .buttons
        .iter()
        .map(|button| button.action)
        .collect();
    assert_eq!(actions, [TunnelAction::Start]);
    assert_eq!(entries[0].title, "gate (ssh_config)");
}
