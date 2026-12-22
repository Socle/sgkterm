// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Quick connection and the questions of a session, without their drawing.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use sgkterm_core::{
    dialog::{Dialog, NameFor, Role, Target, TextField},
    edition::Edition,
    i18n::{Language, Text},
    kerberos::LoginError,
    recent::Destination,
    session::{Progress, SessionEnd},
    snippets::Snippets,
    ssh::{
        Answer, Defaults, Delegation, KerberosFailure, Method, Prompt, Question, RouteError,
        Secret, SshConfig, SshError, printable, route,
    },
    ticket::{Held, TicketPreferences, TicketStatus},
    vault::VaultState,
};

fn typed(text: &str) -> TextField {
    let mut field = TextField::default();
    field.insert(text);
    field
}

#[test]
fn a_field_edits_at_its_cursor() {
    let mut field = typed("héllo");
    field.left();
    field.left();
    field.insert("X");
    assert_eq!(field.text(), "hélXlo");
    field.backspace();
    field.delete();
    assert_eq!(field.text(), "hélo");
    field.home();
    field.backspace();
    field.right();
    field.right();
    field.backspace();
    assert_eq!(field.text(), "hlo");
    field.end();
    field.delete();
    field.right();
    assert_eq!(field.cursor(), 3);
}

#[test]
fn selecting_all_replaces_or_erases() {
    let mut field = typed("old");
    field.select_all();
    assert!(field.all_selected());
    field.insert("new");
    assert_eq!(field.text(), "new");
    field.select_all();
    field.backspace();
    assert_eq!(field.text(), "");
    field.insert("ab");
    field.select_all();
    field.left();
    assert!(!field.all_selected());
    assert_eq!(field.cursor(), 0);
    field.select_all();
    field.right();
    assert_eq!(field.cursor(), 2);
}

#[test]
fn a_field_holds_one_line_of_printable_text() {
    assert_eq!(typed("a\r\nb\tc\u{1b}d").text(), "abcd");
}

#[test]
fn a_masked_field_shows_dots_around_the_composition() {
    let mut field = typed("ab");
    assert_eq!(field.shown(""), ("ab".to_owned(), 2));
    field.left();
    assert_eq!(field.shown("^"), ("a^b".to_owned(), 2));
    field.masked = true;
    assert_eq!(field.shown(""), ("••".to_owned(), "•".len()));
    assert_eq!(field.shown("é"), ("•••".to_owned(), "••".len()));
}

#[test]
fn a_field_gives_up_its_content() {
    let mut field = typed("secret");
    assert_eq!(field.take(), "secret");
    assert_eq!((field.text(), field.cursor()), ("", 0));
}

fn password() -> Question {
    Question::Password {
        account: "alice@server".to_owned(),
        retry: false,
        vault: None,
    }
}

#[test]
fn a_server_key_is_never_accepted_by_a_stray_return() {
    let question = Question::HostKey {
        server: "server".to_owned(),
        algorithm: "ssh-ed25519".to_owned(),
        fingerprint: "SHA256:abc".to_owned(),
    };
    let mut dialog = Dialog::question(Language::English, &question);
    assert!(dialog.fields.is_empty());
    let body = dialog.body.join("\n");
    for shown in ["server", "ssh-ed25519", "SHA256:abc"] {
        assert!(body.contains(shown), "{body}");
    }
    // Return refuses unless the user moved to the other button.
    assert_eq!(dialog.target(), Target::Button(1));
    assert_eq!(dialog.submit(), Some(Role::Cancel));
    dialog.previous();
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(dialog.answer(Role::Accept), Answer::Accept);
    assert_eq!(dialog.answer(Role::Cancel), Answer::Cancel);
}

#[test]
fn a_password_is_typed_hidden_and_returned() {
    let mut dialog = Dialog::question(Language::French, &password());
    assert_eq!(dialog.target(), Target::Field(0));
    assert!(dialog.fields[0].input.masked);
    dialog.field_mut().unwrap().insert("open");
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(
        dialog.answer(Role::Accept),
        Answer::Secret(Secret::from("open"))
    );
    // The field keeps nothing of it.
    assert_eq!(dialog.fields[0].input.text(), "");
    assert_eq!(dialog.answer(Role::Skip), Answer::Skip);
}

#[test]
fn a_refused_secret_is_said_to_be_so() {
    let first = Dialog::question(Language::English, &password());
    let again = Dialog::question(
        Language::English,
        &Question::Password {
            account: "alice@server".to_owned(),
            retry: true,
            vault: None,
        },
    );
    assert_eq!(first.error, None);
    assert!(again.error.is_some());
    let key = Dialog::question(
        Language::Spanish,
        &Question::Passphrase {
            key: PathBuf::from("/home/test/.ssh/id"),
            retry: true,
            vault: None,
        },
    );
    assert!(key.body.join(" ").contains("/home/test/.ssh/id"));
    assert!(key.error.is_some() && key.fields[0].input.masked);
}

#[test]
fn typing_again_dismisses_the_error() {
    let mut dialog = Dialog::quick_connect(Language::English);
    dialog.error = Some("no server".to_owned());
    dialog.field_mut().unwrap().insert("a");
    assert_eq!(dialog.error, None);
    // Moving to a button keeps it.
    dialog.error = Some("no server".to_owned());
    dialog.focus(Target::Button(0));
    assert!(dialog.field_mut().is_none());
    assert!(dialog.error.is_some());
}

#[test]
fn a_server_asking_again_says_the_answer_was_refused() {
    let question = |retry| Question::Interactive {
        account: "alice@server".to_owned(),
        name: String::new(),
        instructions: String::new(),
        prompts: vec![Prompt {
            text: "Password: ".to_owned(),
            echo: false,
        }],
        retry,
        vault: None,
    };
    assert_eq!(
        Dialog::question(Language::English, &question(false)).error,
        None
    );
    assert!(
        Dialog::question(Language::English, &question(true))
            .error
            .is_some()
    );
}

#[test]
fn the_questions_of_a_server_are_cleaned() {
    let question = Question::Interactive {
        account: "alice@server".to_owned(),
        name: "Check\u{1b}[2J".to_owned(),
        instructions: "line one\nline two".to_owned(),
        prompts: vec![
            Prompt {
                text: "Name\u{7}: ".to_owned(),
                echo: true,
            },
            Prompt {
                text: "Code: ".to_owned(),
                echo: false,
            },
        ],
        retry: false,
        vault: None,
    };
    let mut dialog = Dialog::question(Language::English, &question);
    assert!(!format!("{}{:?}", dialog.title, dialog.body).contains('\u{1b}'));
    assert!(dialog.body.contains(&"line two".to_owned()));
    assert_eq!(dialog.fields[0].label, "Name: ");
    assert_eq!(
        [dialog.fields[0].input.masked, dialog.fields[1].input.masked],
        [false, true]
    );
    dialog.field_mut().unwrap().insert("al");
    // Return goes to the next field before submitting.
    assert_eq!(dialog.submit(), None);
    dialog.field_mut().unwrap().insert("42");
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(
        dialog.answer(Role::Accept),
        Answer::Responses(vec![Secret::from("al"), Secret::from("42")])
    );
}

#[test]
fn focus_goes_round_fields_and_buttons() {
    let mut dialog = Dialog::quick_connect(Language::English);
    let mut visited = vec![dialog.target()];
    for _ in 0..7 {
        dialog.next();
        visited.push(dialog.target());
    }
    assert_eq!(
        visited,
        [
            Target::Field(0),
            Target::Field(1),
            Target::Field(2),
            Target::Button(0),
            Target::Button(1),
            Target::Button(2),
            Target::Button(3),
            Target::Field(0),
        ]
    );
    dialog.previous();
    assert_eq!(dialog.target(), Target::Button(3));
    assert!(dialog.field_mut().is_none());
    dialog.focus(Target::Field(2));
    assert_eq!(dialog.target(), Target::Field(2));
}

#[test]
fn return_on_any_connection_field_connects() {
    let mut dialog = Dialog::quick_connect(Language::English);
    assert_eq!(dialog.submit(), Some(Role::Accept));
}

#[test]
fn a_connection_may_open_beside_the_current_terminal() {
    let mut dialog = Dialog::quick_connect(Language::French);
    let labels: Vec<&str> = dialog.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Se connecter", "Ouvrir à côté", "Diagnostiquer", "Annuler"]
    );
    dialog.focus(Target::Button(1));
    assert_eq!(dialog.submit(), Some(Role::Beside));
}

#[test]
fn a_typed_destination_may_be_diagnosed() {
    let mut dialog = Dialog::quick_connect(Language::English);
    dialog.focus(Target::Button(2));
    assert_eq!(dialog.submit(), Some(Role::Diagnose));
}

#[test]
fn a_workspace_is_named_in_a_field_filled_with_its_name() {
    let mut new = Dialog::workspace_name(Language::French, None);
    assert_eq!(new.fields[0].input.text(), "");
    // Saying that a name already taken is replaced.
    assert!(
        new.body.iter().any(|line| line.contains("remplac")),
        "{:?}",
        new.body
    );
    new.field_mut().unwrap().insert(" Frontaux ");
    assert_eq!(new.workspace_form(), " Frontaux ");
    assert_eq!(new.submit(), Some(Role::Accept));

    for language in Language::ALL {
        let renamed = Dialog::workspace_name(language, Some("base"));
        assert_eq!(renamed.fields[0].input.text(), "base");
        assert!(renamed.body.is_empty(), "{language:?}");
        assert_ne!(renamed.title, Dialog::workspace_name(language, None).title);
    }
}

#[test]
fn closing_a_tab_of_running_sessions_is_confirmed_and_return_does_not() {
    for language in Language::ALL {
        let mut dialog = Dialog::close_tab(language, 3);
        assert!(
            dialog.body.iter().any(|line| line.contains('3')),
            "{language:?}"
        );
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept), "{language:?}");
    }
}

fn defaults() -> Defaults {
    Defaults {
        user: "local".to_owned(),
        home: PathBuf::from("/home/test"),
        agent: Some(PathBuf::from("/run/agent")),
        config: SshConfig::default(),
        delegation: Delegation::Never,
        directory: Default::default(),
        directory_user: None,
        catalog: Default::default(),
    }
}

#[test]
fn a_destination_may_name_the_account_and_the_port() {
    let hops = route("alice@server.example:2222", "", "", &defaults()).unwrap();
    assert_eq!(hops.len(), 1);
    assert_eq!(hops[0].account(), "alice@server.example:2222");
    let hops = route("  server.example ", "", "", &defaults()).unwrap();
    assert_eq!(hops[0].account(), "local@server.example");
    let hops = route("user@domain@[2001:db8::1]:2200", "", "", &defaults()).unwrap();
    assert_eq!(hops[0].user, "user@domain");
    assert_eq!(hops[0].address.port(), 2200);
}

#[test]
fn jump_hosts_come_first_in_their_order() {
    let hops = route("alice@target", "bob@first:2222, second", "", &defaults()).unwrap();
    let accounts: Vec<_> = hops.iter().map(|hop| hop.account()).collect();
    assert_eq!(accounts, ["bob@first:2222", "local@second", "alice@target"]);
}

#[test]
fn every_hop_gets_the_agent_and_the_usual_keys() {
    let hops = route("target", "jump", "", &defaults()).unwrap();
    for hop in &hops {
        assert_eq!(hop.agent.as_deref(), Some(Path::new("/run/agent")));
        assert_eq!(
            hop.identity_files,
            ["id_ed25519", "id_ecdsa", "id_rsa"]
                .map(|name| PathBuf::from("/home/test/.ssh").join(name))
        );
        assert_eq!(hop.methods[0], Method::Kerberos);
    }
}

#[test]
fn a_chosen_key_is_set_apart_to_be_tried_first() {
    for (typed, path) in [
        ("~/keys/work", "/home/test/keys/work"),
        (" /srv/key ", "/srv/key"),
    ] {
        let hops = route("target", "jump", typed, &defaults()).unwrap();
        for hop in &hops {
            assert_eq!(hop.chosen_key.as_deref(), Some(Path::new(path)));
            assert_eq!(hop.identity_files.len(), 3);
        }
    }
    let hops = route("target", "", " ", &defaults()).unwrap();
    assert_eq!(hops[0].chosen_key, None);
}

#[test]
fn a_destination_that_cannot_be_read_is_named() {
    let cases = [
        ("", "", RouteError::NoServer),
        ("alice@", "", RouteError::Invalid("alice@".to_owned())),
        ("@server", "", RouteError::Invalid("@server".to_owned())),
        ("a server", "", RouteError::Invalid("a server".to_owned())),
        ("server:0", "", RouteError::Invalid("server:0".to_owned())),
        (
            "-oX@server",
            "",
            RouteError::Invalid("-oX@server".to_owned()),
        ),
        ("server", "a,,b", RouteError::Invalid(String::new())),
    ];
    for (server, jumps, expected) in cases {
        let error = route(server, jumps, "", &defaults()).unwrap_err();
        assert_eq!(error, expected, "{server:?} {jumps:?}");
        for language in Language::ALL {
            assert!(!language.route_error(&error).is_empty());
        }
    }
}

#[test]
fn text_from_outside_loses_its_control_characters() {
    assert_eq!(printable("a\u{1b}]52;c;eA==\u{7}b\r\n"), "a]52;c;eA==b");
    assert_eq!(printable("a\u{202e}b\u{2066}c"), "abc");
    assert_eq!(printable(&"x".repeat(5000)).chars().count(), 500);
}

fn failures() -> Vec<SshError> {
    let server = || "server.example".to_owned();
    vec![
        SshError::NoServer,
        SshError::Unreachable {
            server: server(),
            reason: "refused\u{1b}".to_owned(),
        },
        SshError::TimedOut { server: server() },
        SshError::HostKeyRefused { server: server() },
        SshError::HostKeyChanged {
            server: server(),
            file: PathBuf::from("/home/test/.ssh/known_hosts"),
            line: 12,
            fingerprint: "SHA256:abc".to_owned(),
        },
        SshError::HostKeyNotInDirectory {
            server: server(),
            fingerprint: "SHA256:abc".to_owned(),
        },
        SshError::HostKeyRevoked {
            server: server(),
            file: PathBuf::from("/etc/ssh/ssh_known_hosts"),
            line: 3,
        },
        SshError::KnownHosts {
            reason: "denied".to_owned(),
        },
        SshError::AuthenticationFailed {
            server: server(),
            tried: vec![
                Method::PublicKey,
                Method::KeyboardInteractive,
                Method::Password,
            ],
            kerberos: None,
        },
        SshError::AuthenticationFailed {
            server: server(),
            tried: Vec::new(),
            kerberos: None,
        },
        SshError::AuthenticationFailed {
            server: server(),
            tried: vec![Method::Kerberos],
            kerberos: Some(KerberosFailure::Expired),
        },
        SshError::Cancelled,
        SshError::ConnectionLost { server: server() },
        SshError::Protocol {
            server: server(),
            reason: "bad packet".to_owned(),
        },
    ]
}

#[test]
fn every_failure_is_explained_in_every_language() {
    for error in failures() {
        for language in Language::ALL {
            let message = language.ssh_error(&error);
            assert!(
                !message.is_empty() && !message.contains('\u{1b}'),
                "{message}"
            );
            if !matches!(
                error,
                SshError::NoServer | SshError::Cancelled | SshError::KnownHosts { .. }
            ) {
                assert!(message.contains("server.example"), "{message}");
            }
        }
    }
}

#[test]
fn a_changed_key_says_where_the_recorded_one_is() {
    let message = Language::English.ssh_error(&failures()[4]);
    for part in ["/home/test/.ssh/known_hosts:12", "SHA256:abc"] {
        assert!(message.contains(part), "{message}");
    }
}

#[test]
fn the_steps_and_the_end_of_a_session_are_told() {
    for language in Language::ALL {
        for step in [
            Progress::Connecting {
                server: "server.example".to_owned(),
            },
            Progress::Authenticating {
                server: "server.example".to_owned(),
            },
        ] {
            let message = language.progress(&step).unwrap();
            assert!(message.contains("server.example"), "{message}");
        }
        assert_eq!(language.progress(&Progress::Connected), None);
        let failed = SessionEnd::Failed(SshError::Cancelled);
        assert_eq!(
            language.session_ended(&failed),
            language.ssh_error(&SshError::Cancelled)
        );
        assert_eq!(
            language.session_ended(&SessionEnd::Exited(Some(2))),
            language.process_ended(Some(2))
        );
    }
    assert_eq!(
        Language::French.text(Text::QuickConnect),
        "Connexion rapide…"
    );
}

#[test]
fn a_request_reads_the_known_hosts_of_openssh_and_writes_its_own() {
    use sgkterm_core::ssh::{KnownHosts, SshRequest};

    let known = KnownHosts::standard(Path::new("/home/test"), Path::new("/config/sgkterm"));
    assert_eq!(
        known.read,
        [
            "/home/test/.ssh/known_hosts",
            "/home/test/.ssh/known_hosts2",
            "/etc/ssh/ssh_known_hosts",
            "/etc/ssh/ssh_known_hosts2",
        ]
        .map(PathBuf::from)
    );
    assert_eq!(known.write, Path::new("/config/sgkterm/known_hosts"));

    let hops = route("target", "", "", &defaults()).unwrap();
    let request = SshRequest::new(hops.clone(), known.clone());
    assert_eq!((request.route, request.known_hosts), (hops, known));
    assert!(request.keepalive.is_some());
    assert!(request.connect_timeout.as_secs() >= 10);
}

fn with_hosts() -> Dialog {
    let hosts = ["web", "web-two", "db", "Gate"].map(str::to_owned);
    Dialog::quick_connect(Language::English).suggesting(hosts.to_vec())
}

#[test]
fn the_dialog_offers_the_servers_that_match() {
    let mut dialog = with_hosts();
    assert_eq!(dialog.suggestions(), ["web", "web-two", "db", "Gate"]);
    dialog.field_mut().unwrap().insert("WEB");
    assert_eq!(dialog.suggestions(), ["web", "web-two"]);
    dialog.field_mut().unwrap().select_all();
    // The account typed before the server does not narrow the list.
    dialog.field_mut().unwrap().insert("root@gat");
    assert_eq!(dialog.suggestions(), ["Gate"]);
    // An exact name needs no list.
    dialog.field_mut().unwrap().select_all();
    dialog.field_mut().unwrap().insert("db");
    assert!(dialog.suggestions().is_empty());
    dialog.focus(Target::Field(1));
    assert!(dialog.suggestions().is_empty());
}

#[test]
fn arrows_walk_the_suggestions_and_return_takes_one() {
    let mut dialog = with_hosts();
    assert_eq!(dialog.suggested(), None);
    dialog.suggest_next();
    dialog.suggest_next();
    assert_eq!(dialog.suggested(), Some(1));
    dialog.suggest_previous();
    dialog.suggest_previous();
    assert_eq!(dialog.suggested(), Some(3));
    dialog.suggest_next();
    assert_eq!(dialog.suggested(), Some(0));
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(dialog.fields[0].input.text(), "web");
}

#[test]
fn a_suggestion_keeps_the_account_typed() {
    let mut dialog = with_hosts();
    dialog.field_mut().unwrap().insert("root@we");
    dialog.take_suggestion(1);
    assert_eq!(dialog.fields[0].input.text(), "root@web-two");
    assert_eq!(dialog.target(), Target::Field(0));
}

/// Two servers of the configuration, one of them also connected to lately,
/// after another one.
fn with_recents() -> Dialog {
    Dialog::quick_connect(Language::English)
        .suggesting(["web", "db"].map(str::to_owned).to_vec())
        .recalling(vec![
            Destination::new("alice@old", "bastion", "~/.ssh/work"),
            Destination::new("db", "", ""),
        ])
}

fn field_texts(dialog: &Dialog) -> Vec<&str> {
    dialog
        .fields
        .iter()
        .map(|field| field.input.text())
        .collect()
}

fn write_server(dialog: &mut Dialog, text: &str) {
    let field = dialog.field_mut().unwrap();
    field.select_all();
    field.insert(text);
}

#[test]
fn the_recent_destinations_are_offered_first_and_once() {
    assert_eq!(with_recents().suggestions(), ["alice@old", "db", "web"]);
}

#[test]
fn a_recent_destination_is_found_by_its_account_or_server() {
    let mut dialog = with_recents();
    for (typed, offered) in [
        ("OL", &["alice@old"][..]),
        ("ali", &["alice@old"]),
        ("alice@ol", &["alice@old"]),
        // Another account was asked for.
        ("bob@ol", &[]),
        ("bob@d", &["db"]),
        // An exact destination needs no list.
        ("alice@old", &[]),
        ("db", &[]),
    ] {
        write_server(&mut dialog, typed);
        assert_eq!(dialog.suggestions(), offered, "{typed}");
    }
}

#[test]
fn a_recent_destination_comes_back_with_its_route_and_key() {
    let mut dialog = with_recents();
    dialog.suggest_next();
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(
        field_texts(&dialog),
        ["alice@old", "bastion", "~/.ssh/work"]
    );
}

#[test]
fn a_server_of_the_configuration_leaves_the_other_fields() {
    let mut dialog = with_recents();
    dialog.focus(Target::Field(1));
    dialog.field_mut().unwrap().insert("gate");
    dialog.focus(Target::Field(0));
    write_server(&mut dialog, "root@we");
    dialog.take_suggestion(0);
    assert_eq!(field_texts(&dialog), ["root@web", "gate", ""]);
    // A recent one reached directly says so.
    write_server(&mut dialog, "bob@d");
    dialog.take_suggestion(0);
    assert_eq!(field_texts(&dialog), ["bob@db", "", ""]);
}

#[test]
fn only_a_recent_destination_can_be_forgotten() {
    let dialog = with_recents();
    let forgettable: Vec<bool> = (0..4).map(|rank| dialog.is_recent(rank)).collect();
    assert_eq!(forgettable, [true, true, false, false]);

    let mut dialog = with_recents();
    dialog.forget_suggestion(2, Language::English, |_| panic!("not a recent one"));
    assert_eq!(dialog.suggestions(), ["alice@old", "db", "web"]);
}

#[test]
fn a_forgotten_destination_leaves_the_list() {
    let mut dialog = with_recents();
    dialog.suggest_next();
    let mut removed = Vec::new();
    let mut remove = |server: &str| {
        removed.push(server.to_owned());
        Ok(())
    };
    dialog.forget_suggestion(0, Language::English, &mut remove);
    assert_eq!(dialog.suggestions(), ["db", "web"]);
    assert_eq!(dialog.suggested(), None);
    // A server of the configuration stays offered, among the others.
    dialog.forget_suggestion(0, Language::English, &mut remove);
    assert_eq!(dialog.suggestions(), ["web", "db"]);
    assert!(!dialog.is_recent(1));
    assert_eq!(removed, ["alice@old", "db"]);
    // Nothing was typed or chosen.
    assert_eq!(field_texts(&dialog), ["", "", ""]);
    assert_eq!(dialog.error, None);
}

#[test]
fn a_destination_that_cannot_be_forgotten_stays_and_is_said_so() {
    for language in Language::ALL {
        let mut dialog = with_recents();
        dialog.forget_suggestion(0, language, |_| Err(std::io::Error::other("full")));
        assert_eq!(dialog.suggestions(), ["alice@old", "db", "web"]);
        assert_eq!(
            dialog.error.as_deref(),
            Some(language.text(Text::RecentNotRemoved))
        );
    }
}

#[test]
fn typing_forgets_the_highlighted_suggestion() {
    let mut dialog = with_hosts();
    dialog.suggest_next();
    dialog.field_mut().unwrap().insert("d");
    assert_eq!(dialog.suggested(), None);
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(dialog.fields[0].input.text(), "d");
}

/// A closed vault is proposed at once, once: not after a refusal, nor when
/// there is none to open or the prompt is not for a kept secret.
#[test]
fn a_closed_vault_is_proposed_as_soon_as_a_secret_is_asked() {
    let asked = |retry, vault| Question::Password {
        account: "alice@server".to_owned(),
        retry,
        vault,
    };
    assert!(asked(false, Some(VaultState::Locked)).proposes_vault());
    assert!(!asked(true, Some(VaultState::Locked)).proposes_vault());
    assert!(!asked(false, Some(VaultState::Open)).proposes_vault());
    assert!(!asked(false, Some(VaultState::Absent)).proposes_vault());
    assert!(!asked(false, None).proposes_vault());
}

fn password_with(vault: Option<VaultState>) -> Dialog {
    let question = Question::Password {
        account: "alice@server".to_owned(),
        retry: false,
        vault,
    };
    Dialog::question(Language::English, &question)
}

fn roles(dialog: &Dialog) -> Vec<Role> {
    dialog.buttons.iter().map(|button| button.role).collect()
}

#[test]
fn an_open_vault_offers_to_keep_the_secret() {
    let mut dialog = password_with(Some(VaultState::Open));
    assert_eq!(
        dialog.toggles.iter().map(|t| t.on).collect::<Vec<_>>(),
        [false]
    );
    assert_eq!(roles(&dialog), [Role::Accept, Role::Skip, Role::Cancel]);
    dialog.field_mut().unwrap().insert("open");
    assert_eq!(
        dialog.answer(Role::Accept),
        Answer::Secret(Secret::from("open"))
    );

    let mut dialog = password_with(Some(VaultState::Open));
    dialog.field_mut().unwrap().insert("open");
    dialog.next();
    assert_eq!(dialog.target(), Target::Toggle(0));
    assert!(dialog.field_mut().is_none());
    // Return on the box ticks it, as the space bar does.
    assert_eq!(dialog.submit(), None);
    dialog.next();
    assert_eq!(dialog.target(), Target::Button(0));
    assert_eq!(
        dialog.answer(Role::Accept),
        Answer::Remember(Secret::from("open"))
    );
}

#[test]
fn a_vault_not_open_offers_to_open_it() {
    for (state, label) in [
        (VaultState::Locked, "Unlock the vault…"),
        (VaultState::Absent, "Create a vault…"),
    ] {
        let mut dialog = password_with(Some(state));
        assert_eq!(
            roles(&dialog),
            [Role::Accept, Role::Vault, Role::Skip, Role::Cancel]
        );
        assert_eq!(dialog.buttons[1].label, label);
        assert_eq!(dialog.answer(Role::Vault), Answer::UseVault);
    }
    let without = password_with(None);
    assert!(without.toggles.is_empty() && !roles(&without).contains(&Role::Vault));
}

#[test]
fn a_password_may_be_kept_before_the_vault_is_open() {
    for state in [VaultState::Locked, VaultState::Absent] {
        let mut dialog = password_with(Some(state));
        dialog.field_mut().unwrap().insert("open");
        assert!(!dialog.needs_vault(Role::Accept));
        dialog.toggle_option(0);
        // The vault is opened, or created, before the answer is given.
        assert!(dialog.needs_vault(Role::Accept));
        assert!(!dialog.needs_vault(Role::Skip));
        assert_eq!(
            dialog.answer(Role::Accept),
            Answer::Remember(Secret::from("open"))
        );
    }
    let mut open = password_with(Some(VaultState::Open));
    open.toggle_option(0);
    assert!(!open.needs_vault(Role::Accept));
}

#[test]
fn the_password_asked_by_a_server_may_be_kept_too() {
    let question = Question::Interactive {
        account: "alice@server".to_owned(),
        name: String::new(),
        instructions: String::new(),
        prompts: vec![Prompt {
            text: "Password: ".to_owned(),
            echo: false,
        }],
        retry: false,
        vault: Some(VaultState::Open),
    };
    let mut dialog = Dialog::question(Language::English, &question);
    dialog.field_mut().unwrap().insert("open");
    dialog.toggle_option(0);
    assert_eq!(
        dialog.answer(Role::Accept),
        Answer::Remember(Secret::from("open"))
    );
}

#[test]
fn a_new_vault_asks_for_its_password_twice() {
    let mut dialog = Dialog::create_vault(Language::English);
    assert!(dialog.fields.iter().all(|field| field.input.masked));
    dialog.field_mut().unwrap().insert("long enough");
    assert_eq!(dialog.submit(), None);
    dialog.field_mut().unwrap().insert("long enouh");
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(dialog.new_password(Language::English), None);
    assert!(dialog.error.is_some());

    let mut dialog = Dialog::create_vault(Language::English);
    for _ in 0..2 {
        dialog.field_mut().unwrap().insert("short");
        dialog.next();
    }
    assert_eq!(dialog.new_password(Language::English), None);
    assert!(dialog.error.as_ref().unwrap().contains('8'));

    let mut dialog = Dialog::create_vault(Language::French);
    for _ in 0..2 {
        dialog.field_mut().unwrap().insert("long enough");
        dialog.next();
    }
    assert_eq!(
        dialog.new_password(Language::French),
        Some(Secret::from("long enough"))
    );
}

#[test]
fn a_vault_is_unlocked_with_one_field() {
    let mut dialog = Dialog::unlock_vault(Language::Spanish);
    assert_eq!(dialog.fields.len(), 1);
    dialog.field_mut().unwrap().insert("master");
    assert_eq!(dialog.submit(), Some(Role::Accept));
    assert_eq!(dialog.secret(0), Secret::from("master"));
}

#[test]
fn a_new_key_is_described_before_it_is_made() {
    let mut dialog = Dialog::new_key(Language::English);
    assert_eq!(dialog.fields[0].input.text(), "id_ed25519");
    assert_eq!(
        dialog
            .fields
            .iter()
            .map(|f| f.input.masked)
            .collect::<Vec<_>>(),
        [false, false, true, true]
    );
    for rank in 0..3 {
        assert_eq!(dialog.submit(), None, "{rank}");
    }
    assert_eq!(dialog.submit(), Some(Role::Accept));
    // An empty passphrase, twice, is a choice.
    assert_eq!(dialog.key_passphrase(Language::English), Some(None));
    dialog.focus(Target::Field(2));
    dialog.field_mut().unwrap().insert("phrase");
    assert_eq!(dialog.key_passphrase(Language::English), None);
    assert!(dialog.error.is_some());
}

#[test]
fn the_refusals_of_the_vault_and_of_keys_are_explained() {
    use sgkterm_core::{key_files::KeyError, vault::VaultError};

    for language in Language::ALL {
        for error in [
            VaultError::Absent,
            VaultError::Exists,
            VaultError::Locked,
            VaultError::TooShort,
            VaultError::WrongPassword,
            VaultError::Corrupt,
            VaultError::Unsupported,
            VaultError::File("denied".to_owned()),
            VaultError::Device("no chip".to_owned()),
        ] {
            assert!(!language.vault_error(&error).is_empty());
        }
        for error in [
            KeyError::Name,
            KeyError::Exists,
            KeyError::Failed("no".to_owned()),
        ] {
            assert!(!language.key_error(&error).is_empty());
        }
        assert!(language.progress(&Progress::SecretNotSaved).is_some());
    }
}

#[test]
fn disabling_touch_id_asks_for_the_master_password() {
    for language in Language::ALL {
        let mut dialog = Dialog::disable_touch_id(language);
        assert!(dialog.body.join(" ").len() > 20);
        assert_eq!(dialog.fields.len(), 1);
        assert!(dialog.typing_secret());
        assert_eq!(roles(&dialog), [Role::Accept, Role::Cancel]);
        assert_eq!(dialog.buttons[0].label, dialog.title);
        assert_eq!(dialog.submit(), Some(Role::Accept));
        // No session asked anything.
        assert_eq!(dialog.answer(Role::Accept), Answer::Cancel);
    }
}

#[test]
fn touch_id_is_offered_beside_the_master_password() {
    let with = Dialog::unlock_vault(Language::English).with_touch_id(true);
    assert_eq!(
        roles(&with),
        [Role::Accept, Role::Device, Role::Forgotten, Role::Cancel]
    );
    assert_eq!(with.buttons[1].label, "Touch ID");
    // The vault never opens by itself: the field keeps the focus.
    assert_eq!(with.target(), Target::Field(0));
    let without = Dialog::unlock_vault(Language::English).with_touch_id(false);
    assert_eq!(
        roles(&without),
        [Role::Accept, Role::Forgotten, Role::Cancel]
    );
}

#[test]
fn a_forgotten_password_is_answered_by_an_empty_vault_after_a_warning() {
    for language in Language::ALL {
        assert_eq!(
            Dialog::unlock_vault(language).main_role(),
            Some(Role::Accept)
        );
        let mut first = Dialog::forgotten_vault(language, false);
        let mut again = Dialog::forgotten_vault(language, true);
        for dialog in [&first, &again] {
            assert!(dialog.fields.is_empty());
            assert_eq!(roles(dialog), [Role::Accept, Role::Cancel]);
            let said = dialog.body.join(" ");
            assert!(said.contains("vault.previous.toml"), "{said}");
        }
        // Only one former vault is kept: losing the one before is said.
        assert_eq!(again.body.len(), first.body.len() + 1);
        // A stray Return replaces nothing.
        assert_eq!(first.submit(), Some(Role::Cancel));
        assert_eq!(again.submit(), Some(Role::Cancel));
    }
}

#[test]
fn the_vault_that_takes_its_place_asks_for_its_password_twice() {
    for language in Language::ALL {
        let mut dialog = Dialog::replace_vault(language);
        assert_ne!(dialog.title, Dialog::create_vault(language).title);
        assert_eq!(dialog.fields.len(), 2);
        assert!(dialog.fields.iter().all(|field| field.input.masked));
        assert_eq!(roles(&dialog), [Role::Accept, Role::Cancel]);
        dialog.field_mut().unwrap().insert("long enough");
        assert_eq!(dialog.submit(), None);
        dialog.field_mut().unwrap().insert("long enough");
        assert_eq!(dialog.submit(), Some(Role::Accept));
        assert_eq!(
            dialog.new_password(language),
            Some(Secret::from("long enough"))
        );
    }
}

fn changing(language: Language, entries: [&str; 3]) -> Dialog {
    let mut dialog = Dialog::change_password(language, false);
    for (rank, entry) in entries.into_iter().enumerate() {
        dialog.focus(Target::Field(rank));
        dialog.field_mut().unwrap().insert(entry);
    }
    dialog
}

#[test]
fn the_master_password_is_changed_with_the_current_one_and_a_new_one_twice() {
    for language in Language::ALL {
        let mut dialog = Dialog::change_password(language, false);
        assert_eq!(dialog.fields.len(), 3);
        assert!(dialog.fields.iter().all(|field| field.input.masked));
        assert!(dialog.typing_secret());
        assert_eq!(roles(&dialog), [Role::Accept, Role::Cancel]);
        // Return goes down the fields before it accepts.
        assert_eq!(dialog.submit(), None);
        assert_eq!(dialog.submit(), None);
        assert_eq!(dialog.submit(), Some(Role::Accept));
        // That Touch ID goes is said only where it was trusted.
        let trusted = Dialog::change_password(language, true);
        assert_eq!(trusted.body.len(), dialog.body.len() + 1);
        assert!(trusted.body.last().unwrap().contains("Touch ID"));

        let mut dialog = changing(language, ["the current", "long enough", "long enough"]);
        assert_eq!(
            dialog.changed_password(language),
            Some((Secret::from("the current"), Secret::from("long enough")))
        );
        // Should the current one be refused, nothing typed is left behind.
        assert!(
            dialog
                .fields
                .iter()
                .all(|field| field.input.text().is_empty())
        );
        // And typing starts over from the first field.
        assert_eq!(dialog.target(), Target::Field(0));
        for wrong in [
            ["the current", "long enough", "long enouh"],
            ["the current", "short", "short"],
        ] {
            let mut dialog = changing(language, wrong);
            assert_eq!(dialog.changed_password(language), None);
            assert!(dialog.error.is_some());
        }
    }
}

#[test]
fn a_changed_master_password_is_confirmed() {
    for language in Language::ALL {
        let mut dialog = Dialog::password_changed(language, false);
        assert_eq!(roles(&dialog), [Role::Cancel]);
        assert!(!dialog.title.is_empty());
        let trusted = Dialog::password_changed(language, true);
        assert_eq!(trusted.body.len(), dialog.body.len() + 1);
        assert_eq!(dialog.submit(), Some(Role::Cancel));
    }
}

#[test]
fn enabling_touch_id_warns_and_refuses_by_default() {
    for language in Language::ALL {
        let mut dialog = Dialog::trust_touch_id(language);
        assert!(dialog.fields.is_empty());
        assert!(dialog.body.join(" ").contains("Touch ID"));
        assert_eq!(dialog.submit(), Some(Role::Cancel));
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept));
    }
}

#[test]
fn a_dialog_knows_when_a_secret_is_being_typed() {
    let mut master = Dialog::unlock_vault(Language::English).with_touch_id(true);
    assert!(master.typing_secret());
    master.next();
    assert!(!master.typing_secret(), "a button has the focus");
    assert!(!Dialog::quick_connect(Language::English).typing_secret());
    assert!(!Dialog::trust_touch_id(Language::English).typing_secret());
}

/// Every reason Kerberos may have for not opening a session.
fn kerberos_failures() -> [KerberosFailure; 6] {
    [
        KerberosFailure::NoTicket,
        KerberosFailure::Expired,
        KerberosFailure::UnknownService {
            service: "host@elsewhere.example".to_owned(),
        },
        KerberosFailure::NoKdc,
        KerberosFailure::Refused,
        KerberosFailure::Other {
            reason: "clock\u{1b}skew".to_owned(),
        },
    ]
}

#[test]
fn every_kerberos_failure_is_told_apart_in_every_language() {
    for language in Language::ALL {
        let mut said = Vec::new();
        for failure in kerberos_failures() {
            let step = Progress::KerberosFailed {
                server: "server.example".to_owned(),
                failure: failure.clone(),
            };
            let notice = language.progress(&step).unwrap();
            assert!(
                notice.contains("server.example") && !notice.contains('\u{1b}'),
                "{notice}"
            );
            let refusal = language.ssh_error(&SshError::AuthenticationFailed {
                server: "server.example".to_owned(),
                tried: vec![Method::Kerberos],
                kerberos: Some(failure.clone()),
            });
            let reason = language.kerberos_failure(&failure);
            assert!(refusal.contains(&reason), "{refusal}");
            assert!(!said.contains(&reason), "{reason}");
            said.push(reason);
        }
        // The name asked to the realm tells why it did not know the server.
        assert!(said[2].contains("host@elsewhere.example"), "{}", said[2]);
    }
}

fn ticket_dialog(status: &TicketStatus, preferences: &TicketPreferences) -> Dialog {
    Dialog::ticket(
        Language::English,
        status,
        preferences,
        SystemTime::UNIX_EPOCH,
    )
}

#[test]
fn the_ticket_dialog_signs_in_and_keeps_what_was_chosen() {
    let mut dialog = ticket_dialog(&TicketStatus::Absent, &TicketPreferences::default());
    assert_eq!(
        roles(&dialog),
        [
            Role::Accept,
            Role::SaveTicketChoices,
            Role::KerberosSetup,
            Role::Cancel
        ]
    );
    assert_eq!(dialog.target(), Target::Field(0));
    let masked: Vec<_> = dialog.fields.iter().map(|f| f.input.masked).collect();
    assert_eq!(masked, [false, true, true, false]);

    dialog.field_mut().unwrap().insert(" alice@SGKTERM.TEST ");
    dialog.focus(Target::Field(1));
    dialog.field_mut().unwrap().insert("open");
    dialog.toggle_option(1);
    assert_eq!(dialog.submit(), Some(Role::Accept));
    let form = dialog.ticket_form();
    assert_eq!(
        form.preferences,
        TicketPreferences {
            managed: false,
            principal: Some("alice@SGKTERM.TEST".to_owned()),
            code: false,
            remember: true,
            cache: None,
        }
    );
    assert_eq!(form.password, Some(Secret::from("open")));
    assert_eq!(form.code, None);
    // Secrets leave the dialog once taken.
    assert_eq!(dialog.fields[1].input.text(), "");
}

#[test]
fn the_ticket_dialog_starts_from_what_is_known() {
    let held = Held {
        cache: "FILE:/tmp/ticket".to_owned(),
        principal: "alice@SGKTERM.TEST".to_owned(),
        starts: SystemTime::UNIX_EPOCH,
        ends: SystemTime::UNIX_EPOCH + Duration::from_secs(3600),
        renewable_until: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(7200)),
    };
    let preferences = TicketPreferences {
        managed: true,
        code: true,
        cache: Some("FILE:/tmp/chosen".to_owned()),
        ..TicketPreferences::default()
    };
    let mut dialog = ticket_dialog(&TicketStatus::Valid(held), &preferences);
    assert_eq!(
        roles(&dialog),
        [
            Role::Accept,
            Role::Renew,
            Role::Stop,
            Role::SaveTicketChoices,
            Role::KerberosSetup,
            Role::Cancel
        ]
    );
    assert!(dialog.body[0].contains("alice@SGKTERM.TEST"));
    // The account is that of the ticket: the password comes next.
    assert_eq!(dialog.fields[0].input.text(), "alice@SGKTERM.TEST");
    assert_eq!(dialog.target(), Target::Field(1));
    assert_eq!(dialog.fields[3].input.text(), "FILE:/tmp/chosen");
    assert_eq!(
        dialog.toggles.iter().map(|t| t.on).collect::<Vec<_>>(),
        [true, false]
    );
    dialog.field_mut().unwrap().insert("open");
    dialog.focus(Target::Field(2));
    dialog.field_mut().unwrap().insert("123456");
    let form = dialog.ticket_form();
    assert!(form.preferences.code);
    assert_eq!(form.code, Some(Secret::from("123456")));
}

#[test]
fn every_refusal_of_a_ticket_is_explained_in_every_language() {
    let error = sgkterm_core::kerberos::caches(Some("a\0b")).unwrap_err();
    let failures = [
        LoginError::WrongPassword,
        LoginError::UnknownAccount,
        LoginError::PasswordExpired,
        LoginError::CodeRequired,
        LoginError::Revoked,
        LoginError::ClockSkew,
        LoginError::NoKdc,
        LoginError::NoArmor(error.clone()),
        LoginError::Other(error),
    ];
    for language in Language::ALL {
        let said: std::collections::BTreeSet<_> = failures
            .iter()
            .map(|failure| language.login_error(failure))
            .collect();
        assert_eq!(said.len(), failures.len(), "{said:?}");
    }
}

#[test]
fn the_ticket_dialog_waits_for_the_realm_and_says_what_it_refused() {
    let mut dialog = ticket_dialog(&TicketStatus::Absent, &TicketPreferences::default());
    assert!(!dialog.is_waiting());
    dialog.waiting(Language::English);
    assert!(dialog.is_waiting() && dialog.body.len() == 2);
    dialog.refused("wrong".to_owned());
    assert!(!dialog.is_waiting());
    assert_eq!(dialog.error.as_deref(), Some("wrong"));
    assert_eq!(dialog.target(), Target::Field(1));
}

#[test]
fn the_ticket_dialog_can_say_that_the_directory_waits_for_it() {
    let mut said = std::collections::BTreeSet::new();
    for language in Language::ALL {
        let mut dialog = Dialog::ticket(
            language,
            &TicketStatus::Absent,
            &TicketPreferences::default(),
            SystemTime::UNIX_EPOCH,
        );
        dialog.needed_for_directory(language);
        said.insert(dialog.error.clone().unwrap());
        // The account is still what is typed first.
        assert_eq!(dialog.target(), Target::Field(0));
        assert!(!dialog.is_waiting());
    }
    assert_eq!(said.len(), Language::ALL.len());
}

#[test]
fn about_tells_the_version_and_where_the_licences_are() {
    for language in Language::ALL {
        let published = Dialog::about(language, "1.2.3", Edition::Published, true);
        assert!(published.title.contains("SGKterm"), "{}", published.title);
        let body = published.body.join(" ");
        assert!(body.contains("1.2.3"), "{body}");
        let roles: Vec<Role> = published.buttons.iter().map(|b| b.role).collect();
        assert_eq!(roles, [Role::Licences, Role::Cancel]);
        // A build for trying says so, and one run outside an application has no
        // licences to show.
        let trial = Dialog::about(language, "1.2.3", Edition::Trial, false);
        assert!(trial.title.contains("SGKterm Dev"), "{}", trial.title);
        assert!(trial.body.len() > published.body.len());
        let roles: Vec<Role> = trial.buttons.iter().map(|b| b.role).collect();
        assert_eq!(roles, [Role::Cancel]);
    }
}

#[test]
fn a_second_instance_only_says_why_it_leaves() {
    for language in Language::ALL {
        let dialog = Dialog::already_open(language, Edition::Trial);
        let roles: Vec<Role> = dialog.buttons.iter().map(|b| b.role).collect();
        assert_eq!(roles, [Role::Cancel]);
        assert!(dialog.body.join(" ").contains("SGKterm Dev"));
    }
}

#[test]
fn a_new_folder_is_offered_the_files_of_another_which_is_named() {
    for language in Language::ALL {
        let dialog = Dialog::copy_data(language, "SGKterm");
        let roles: Vec<Role> = dialog.buttons.iter().map(|b| b.role).collect();
        assert_eq!(roles, [Role::Accept, Role::Cancel]);
        assert!(dialog.title.contains("SGKterm"));
        assert!(dialog.body.join(" ").contains("SGKterm"));
    }
}

#[test]
fn the_button_most_often_wanted_stands_out_unless_the_dialog_opens_on_giving_up() {
    let language = Language::English;
    // A form to fill: what saves it.
    let form = Dialog::snippet_form(language, None, &Snippets::default());
    assert_eq!(form.main_role(), Some(Role::Accept));
    // A few servers open in panes on a Return; many do not.
    let few = Dialog::open_group(language, None, 3, 1);
    assert_eq!(few.main_role(), Some(Role::Accept));
    // What a stray Return must not do is not offered above the rest.
    let many = Dialog::open_group(language, None, 30, 2);
    assert_eq!(many.main_role(), None);
    assert_eq!(Dialog::close_tab(language, 3).main_role(), None);
}

#[test]
fn what_the_application_is_is_said_under_its_logo() {
    for language in Language::ALL {
        let about = Dialog::about(language, "0.1.0", Edition::Published, false);
        assert!(about.logo);
        // Nothing else carries it.
        assert!(!Dialog::already_open(language, Edition::Published).logo);
        assert!(!Dialog::close_tab(language, 2).logo);
    }
}

#[test]
fn quitting_while_files_are_transferred_is_asked_first() {
    for language in Language::ALL {
        let mut dialog = Dialog::quit_transfers(language);
        assert!(!dialog.title.is_empty() && !dialog.body.is_empty());
        // It is not the question of closing one terminal.
        assert_ne!(dialog.title, Dialog::cut_transfers(language).title);
        // A stray Return quits nothing.
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept), "{language:?}");
    }
}

#[test]
fn closing_while_files_are_transferred_is_asked_first() {
    for language in Language::ALL {
        let mut dialog = Dialog::cut_transfers(language);
        assert!(!dialog.title.is_empty() && !dialog.body.is_empty());
        // A stray Return cuts nothing.
        assert_eq!(dialog.submit(), Some(Role::Cancel), "{language:?}");
        dialog.previous();
        assert_eq!(dialog.submit(), Some(Role::Accept), "{language:?}");
    }
}

#[test]
fn a_name_for_a_file_or_a_new_folder_is_typed_in_a_field() {
    for language in Language::ALL {
        let mut rename = Dialog::file_name(language, NameFor::Rename, "old.txt");
        assert_eq!(rename.typed_name(), "old.txt");
        assert!(rename.body.is_empty());
        let new = Dialog::file_name(language, NameFor::NewFolder, "");
        assert_eq!(new.typed_name(), "");
        assert_ne!(rename.title, new.title, "{language:?}");
        // The name is selected: what is typed is the new one, not an addition.
        assert!(rename.field_mut().unwrap().all_selected());
        rename.field_mut().unwrap().insert("new.txt");
        assert_eq!(rename.typed_name(), "new.txt");
        assert_eq!(rename.submit(), Some(Role::Accept));
    }
}

#[test]
fn the_way_to_write_an_edited_file_back_is_asked_with_what_each_costs() {
    let dialog = Dialog::edit_way(Language::English, "app.conf");
    let roles: Vec<_> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Apart, Role::Cancel]);
    assert!(dialog.body.iter().any(|line| line == "app.conf"));
    assert!(dialog.body.iter().any(|line| line.contains("renaming")));
    // A stray Return writes nothing.
    assert_eq!(dialog.main_role(), None);
}

#[test]
fn a_command_on_sensitive_servers_names_them_and_runs_nothing_by_a_stray_return() {
    let dialog = Dialog::confirm_group_run(Language::English, "uptime", &["prod", "db"]);
    assert!(dialog.body.iter().any(|line| line == "uptime"));
    assert!(dialog.body.iter().any(|line| line == "prod"));
    assert_eq!(dialog.main_role(), None);
}

#[test]
fn the_synchronisation_asks_for_a_folder_a_passphrase_it_twice_and_the_vault() {
    for language in Language::ALL {
        let mut dialog = Dialog::synchronise(language, "/cloud/SGKterm", true);
        assert_eq!(dialog.fields.len(), 3);
        assert_eq!(dialog.toggles.len(), 2);
        let roles: Vec<_> = dialog.buttons.iter().map(|button| button.role).collect();
        assert_eq!(roles, [Role::Accept, Role::Cancel]);
        let form = dialog.sync_form();
        assert_eq!(form.folder, "/cloud/SGKterm");
        assert!(form.vault);
        assert_eq!(form.passphrase.expose(), "");
    }
    let mut dialog = Dialog::synchronise(Language::English, "", false);
    dialog.fields[1].input.insert("correct horse");
    dialog.fields[2].input.insert("correct horse");
    let form = dialog.sync_form();
    assert!(!form.vault);
    assert_eq!(form.passphrase.expose(), "correct horse");
    assert_eq!(form.confirm.expose(), "correct horse");
    // What was typed is gone once taken.
    assert_eq!(dialog.sync_form().passphrase.expose(), "");
    // The secrets are never shown.
    assert!(dialog.fields[1].input.masked && dialog.fields[2].input.masked);
    assert!(!dialog.fields[0].input.masked);
}

#[test]
fn the_shared_folder_may_be_chosen_rather_than_typed() {
    let mut dialog = Dialog::synchronise(Language::English, "/old", false);
    assert!(dialog.fields[0].picks_folder);
    assert!(!dialog.fields[1].picks_folder && !dialog.fields[2].picks_folder);
    // What to choose is said under the field, concretely.
    let hint = dialog.fields[0].hint.clone().unwrap();
    assert!(hint.contains("iCloud Drive"), "{hint}");
    dialog.folder_chosen(0, "/cloud/SGKterm");
    assert_eq!(dialog.target(), Target::Field(1));
    assert_eq!(dialog.sync_form().folder, "/cloud/SGKterm");
    // A field that takes no folder is left as it is.
    dialog.folder_chosen(1, "/elsewhere");
    dialog.folder_chosen(9, "/elsewhere");
    assert_eq!(dialog.sync_form().passphrase.expose(), "");
}

#[test]
fn a_return_in_a_field_of_the_synchronisation_goes_to_the_next_one() {
    let mut dialog = Dialog::synchronise(Language::English, "", false);
    assert_eq!(dialog.submit(), None);
    assert_eq!(dialog.target(), Target::Field(1));
}

#[test]
fn files_changed_on_both_sides_are_listed_and_a_stray_return_decides_nothing() {
    let dialog = Dialog::sync_conflicts(Language::English, &["Inventory", "Snippets"]);
    let roles: Vec<_> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Skip, Role::Cancel]);
    assert!(dialog.body.iter().any(|line| line == "Inventory"));
    assert!(
        dialog
            .body
            .iter()
            .any(|line| line.contains("changed here and in the folder"))
    );
    assert_eq!(dialog.main_role(), None);
}

#[test]
fn the_report_offers_to_restart_only_when_files_were_received() {
    let received = Dialog::sync_report(Language::French, &["Réglages : reçus"], true);
    let roles: Vec<_> = received.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Cancel]);
    assert!(received.body.iter().any(|line| line == "Réglages : reçus"));
    let sent = Dialog::sync_report(Language::French, &["Réglages : envoyés"], false);
    let roles: Vec<_> = sent.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Cancel]);
}

#[test]
fn synchronising_by_itself_is_a_box_that_starts_unticked() {
    let mut dialog = Dialog::synchronise(Language::English, "/cloud", false);
    assert_eq!(dialog.toggles.len(), 2);
    assert!(!dialog.toggles[1].on);
    let form = dialog.sync_form();
    assert!(!form.automatic && !form.replace);
}

#[test]
fn changing_a_synchronisation_may_replace_the_folder_only_when_ticked() {
    let mut dialog = Dialog::synchronise(Language::English, "/cloud", true).changing();
    assert_eq!(dialog.toggles.len(), 3);
    // It was on: it stays so. Replacing is never chosen for the user.
    assert!(dialog.toggles[1].on && !dialog.toggles[2].on);
    let form = dialog.sync_form();
    assert!(form.vault && form.automatic && !form.replace);
}

#[test]
fn once_on_the_synchronisation_says_so_and_asks_no_passphrase() {
    let dialog = Dialog::sync_state(Language::English, "/cloud/SGKterm", false);
    assert!(dialog.fields.is_empty());
    assert!(dialog.body.iter().any(|line| line.contains("on")));
    assert!(
        dialog
            .body
            .iter()
            .any(|line| line.contains("/cloud/SGKterm"))
    );
    let roles: Vec<_> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Apart, Role::Stop, Role::Cancel]);
}

#[test]
fn what_arrived_while_running_offers_a_restart_without_forcing_it() {
    let dialog = Dialog::sync_arrived(Language::English, &["Snippets"]);
    let roles: Vec<_> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(roles, [Role::Accept, Role::Cancel]);
    assert!(dialog.body.iter().any(|line| line.contains("Snippets")));
}

#[test]
fn what_is_added_under_the_ticket_does_not_pass_for_waiting() {
    let mut dialog = ticket_dialog(&TicketStatus::Absent, &TicketPreferences::default());
    dialog.suggest_kerberos(Language::English);
    assert!(
        dialog
            .body
            .last()
            .unwrap()
            .contains("Kerberos configuration")
    );
    // The ticket can still be asked for.
    assert!(!dialog.is_waiting());
    dialog.waiting(Language::English);
    assert!(dialog.is_waiting());
    dialog.refused("no".into());
    dialog.suggest_kerberos(Language::English);
    assert!(!dialog.is_waiting());
}

#[test]
fn return_alone_does_not_replace_a_server_key() {
    let question = Question::HostKeyChanged {
        server: "web.sgkterm.test:22".to_owned(),
        algorithm: "ssh-ed25519".to_owned(),
        fingerprint: "SHA256:new".to_owned(),
        previous: vec!["SHA256:old".to_owned()],
        file: "known_hosts".into(),
        line: 3,
    };
    let mut dialog = Dialog::question(Language::English, &question);
    let said = dialog.body.join(" ");
    for part in ["SHA256:old", "SHA256:new", "known_hosts:3"] {
        assert!(said.contains(part), "{said}");
    }
    assert_eq!(dialog.submit(), Some(Role::Cancel));
    assert_eq!(dialog.answer(Role::Accept), Answer::Accept);
}

#[test]
fn the_ticket_dialog_says_whether_the_vault_holds_the_password() {
    use sgkterm_core::vault::VaultState;

    let preferences = TicketPreferences {
        principal: Some("alice@SGKTERM.TEST".into()),
        remember: true,
        ..TicketPreferences::default()
    };
    let note = |preferences: &TicketPreferences, state, kept| {
        let mut dialog = ticket_dialog(&TicketStatus::Absent, preferences);
        dialog.note_kept_password(Language::English, state, kept);
        dialog
    };
    // Open and holding it: the field says it is saved, and it can be erased.
    let dialog = note(&preferences, VaultState::Open, Some(true));
    assert!(dialog.ticket_keeps_password());
    assert!(
        dialog.fields[1]
            .hint
            .as_ref()
            .is_some_and(|text| text.contains("Empty"))
    );
    // Locked, but noted as kept: still said, with the vault to be opened.
    let dialog = note(&preferences, VaultState::Locked, Some(true));
    assert!(dialog.ticket_keeps_password());
    assert!(
        dialog.fields[1]
            .hint
            .as_ref()
            .is_some_and(|text| text.contains("locked"))
    );
    // Locked and not known: only the vault is said to open.
    let dialog = note(&preferences, VaultState::Locked, None);
    assert!(!dialog.ticket_keeps_password());
    assert!(dialog.fields[1].hint.is_some());
    // Nothing kept, or not to be kept: nothing is promised.
    assert!(!note(&preferences, VaultState::Open, Some(false)).ticket_keeps_password());
    let forgetting = TicketPreferences {
        remember: false,
        ..preferences
    };
    assert!(!note(&forgetting, VaultState::Open, Some(true)).ticket_keeps_password());
    // Erasing is asked and taken back.
    let mut dialog = note(&forgetting, VaultState::Open, Some(true));
    dialog.toggle_ticket_forget();
    assert!(dialog.ticket_forgets());
    dialog.toggle_ticket_forget();
    assert!(!dialog.ticket_forgets());
}

#[test]
fn the_form_of_a_theme_is_filled_with_its_colours_and_read_back() {
    use sgkterm_core::{
        theme::{Rgb, Theme},
        themes::ThemeError,
    };

    let theme = Theme::dark();
    let mut form = Dialog::theme_form(Language::English, "Night", &theme, false);
    assert_eq!(form.title, "Edit theme");
    assert!(form.notice.is_none());
    // The name, the four colours, the opacity, then the sixteen of the palette.
    assert_eq!(form.fields.len(), 22);
    assert_eq!(form.fields[0].input.text(), "Night");
    // Each colour says what it is for, and a sample shows it.
    assert!(form.sample);
    for (rank, field) in form.fields.iter().enumerate().skip(1) {
        assert!(field.hint.is_some(), "{rank}");
        assert_eq!(field.swatch, rank != 5, "{rank}");
    }
    // The opacity is a number, not a colour: no swatch, nor picker.
    assert!(!form.fields[5].swatch);
    assert_eq!(form.fields[5].input.text(), "100");
    let hex = |colour: Rgb| format!("#{:02x}{:02x}{:02x}", colour.r, colour.g, colour.b);
    assert_eq!(form.fields[1].input.text(), hex(theme.foreground));
    assert_eq!(form.fields[2].input.text(), hex(theme.background));
    assert_eq!(form.fields[21].input.text(), hex(theme.ansi[15]));
    // Left as it is, the theme comes back as it was, the bar included.
    assert_eq!(
        form.theme_values(Language::English),
        Ok(("Night".to_owned(), theme))
    );

    // Typed over: the name and a colour.
    form.focus(Target::Field(0));
    form.field_mut().unwrap().select_all();
    form.field_mut().unwrap().insert("Dusk");
    form.focus(Target::Field(2));
    form.field_mut().unwrap().select_all();
    form.field_mut().unwrap().insert("102030");
    let (name, edited) = form.theme_values(Language::English).unwrap();
    assert_eq!(name, "Dusk");
    assert_eq!(edited.background, Rgb::hex(0x0010_2030));
    assert_eq!(edited.foreground, theme.foreground);
    // The bar follows a background that changed.
    assert_ne!(edited.chrome, theme.chrome);

    // A colour that is none says which.
    form.focus(Target::Field(3));
    form.field_mut().unwrap().select_all();
    form.field_mut().unwrap().insert("blue");
    assert!(matches!(
        form.theme_values(Language::English),
        Err(ThemeError::BadColour(label)) if label == form.fields[3].label
    ));
}

#[test]
fn the_opacity_of_a_theme_is_typed_as_a_percentage_within_bounds() {
    use sgkterm_core::{theme::Theme, themes::ThemeError};

    let mut form = Dialog::theme_form(Language::English, "Glass", &Theme::dark(), false);
    let mut type_opacity = |text: &str| {
        form.focus(Target::Field(5));
        form.field_mut().unwrap().select_all();
        form.field_mut().unwrap().insert(text);
        form.theme_values(Language::English)
    };
    assert_eq!(type_opacity("60").unwrap().1.opacity, 60);
    assert_eq!(type_opacity(" 85 % ").unwrap().1.opacity, 85);
    assert_eq!(type_opacity("10").unwrap().1.opacity, 10);
    assert_eq!(type_opacity("100").unwrap().1.opacity, 100);
    for refused in ["9", "101", "0", "-5", "half", "", "60.5"] {
        assert!(
            matches!(type_opacity(refused), Err(ThemeError::BadOpacity)),
            "{refused:?}"
        );
    }
}

#[test]
fn customising_a_shipped_theme_says_it_makes_a_new_one() {
    use sgkterm_core::theme::Theme;

    let form = Dialog::theme_form(Language::English, "SGKterm Dark", &Theme::dark(), true);
    assert_eq!(form.title, "Customise theme");
    assert!(
        form.notice
            .as_deref()
            .is_some_and(|text| text.contains("new one"))
    );
    assert_eq!(form.fields[0].input.text(), "SGKterm Dark");
}

#[test]
fn a_form_knows_whether_it_was_changed_since_it_was_shown() {
    use sgkterm_core::{settings::Settings, settings_page::Category};

    let mut form =
        Dialog::settings_page(Language::English, Category::Security, &Settings::default());
    let shown = form.state();
    assert_eq!(form.state(), shown);
    // Typing in a field changes it, and typing it back does not.
    form.focus(Target::Field(0));
    let before = form.field_mut().unwrap().text().to_owned();
    form.field_mut().unwrap().insert("9");
    assert_ne!(form.state(), shown);
    form.field_mut().unwrap().select_all();
    form.field_mut().unwrap().insert(&before);
    assert_eq!(form.state(), shown);
    // A choice changes it too.
    form.choices[0].chosen = 1;
    assert_ne!(form.state(), shown);
    form.choices[0].chosen = 0;
    assert_eq!(form.state(), shown);
}

#[test]
fn a_dialog_is_closed_from_outside_only_where_it_can_be_cancelled() {
    use sgkterm_core::{settings::Settings, settings_page::Category, theme::Theme};

    // A form with a Cancel button.
    // A page of the settings is part of a window that has its own way out.
    assert!(
        !Dialog::settings_page(Language::English, Category::Terminal, &Settings::default())
            .can_be_dismissed()
    );
    assert!(
        Dialog::theme_form(Language::English, "Night", &Theme::dark(), false).can_be_dismissed()
    );
    // What only informs, or whose Cancel button quits, is not: a click beside
    // it must not do that.
    let about = Dialog::about(Language::English, "1.0", Edition::Trial, false);
    assert!(!about.can_be_dismissed());
    assert!(!Dialog::already_open(Language::English, Edition::Trial).can_be_dismissed());
}
