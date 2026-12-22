// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a diagnosis shows, and the report that may be copied from it.

use std::{
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use sgkterm_core::{
    diagnosis::{Diagnosis, Outcome},
    i18n::Language,
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation, ServerId, ServerSettings},
    recent::Destination,
    session::{Progress, SessionEnd, SessionEvent},
    settings::TicketDelegation,
    ssh::{
        Defaults, Delegation, KerberosFailure, KeyPlace, KeySource, Method, Question, SshConfig,
        SshError, Step,
    },
    ticket::{Held, TicketStatus},
};

const SERVER: &str = "db.example.test:22";
const GATE: &str = "gate.example.test:2222";

fn step(step: Step) -> SessionEvent {
    SessionEvent::Progress(Progress::Step(step))
}

fn target(server: &str, user: &str) -> SessionEvent {
    step(Step::Target {
        server: server.to_owned(),
        user: user.to_owned(),
        methods: Method::USUAL.to_vec(),
    })
}

/// A connection through a jump host that the destination refuses.
fn refused() -> Diagnosis {
    let mut diagnosis = Diagnosis::new("al@db", Path::new("/home/someone"));
    let events = [
        target(GATE, "al"),
        step(Step::Resolved {
            addresses: vec!["192.0.2.7".to_owned(), "2001:db8::7".to_owned()],
        }),
        step(Step::Reached { millis: 12 }),
        step(Step::HostKey {
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint: "SHA256:AbCdEf0123456789".to_owned(),
            source: KeySource::Recorded,
        }),
        step(Step::Opened { method: None }),
        target(SERVER, "root"),
        step(Step::Reached { millis: 30 }),
        step(Step::Offered {
            methods: vec!["gssapi-with-mic".to_owned(), "password".to_owned()],
        }),
        step(Step::Trying {
            method: Method::Kerberos,
        }),
        SessionEvent::Progress(Progress::KerberosFailed {
            server: SERVER.to_owned(),
            failure: KerberosFailure::Other {
                reason: "no key for host/db.example.test at 198.51.100.9, see /home/someone/krb"
                    .to_owned(),
            },
        }),
        step(Step::Refused {
            method: Method::Kerberos,
        }),
        SessionEvent::Closed(SessionEnd::Failed(SshError::AuthenticationFailed {
            server: SERVER.to_owned(),
            tried: vec![Method::Kerberos],
            kerberos: None,
        })),
    ];
    for event in &events {
        diagnosis.follow(event, Duration::ZERO);
    }
    diagnosis
}

const HIDDEN: [&str; 9] = [
    "db.example.test",
    "gate.example.test",
    "root",
    "192.0.2.7",
    "2001:db8::7",
    "198.51.100.9",
    "AbCdEf0123456789",
    "/home/someone",
    "@db",
];

#[test]
fn the_screen_tells_each_step_and_how_it_ended() {
    let diagnosis = refused();
    assert_eq!(diagnosis.outcome(), Outcome::Failed);
    for language in Language::ALL {
        let lines = diagnosis.lines(language);
        let text = lines.join("\n");
        for said in [
            GATE,
            SERVER,
            "192.0.2.7",
            "SHA256:AbCdEf0123456789",
            "12 ms",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
        // One line for each step, then the end.
        assert_eq!(lines.len(), 12, "{text}");
    }
}

#[test]
fn the_report_hides_names_addresses_accounts_and_keys() {
    let diagnosis = refused();
    for language in Language::ALL {
        let report = diagnosis.report(language, "1.2.3", true);
        for hidden in HIDDEN {
            assert!(!report.contains(hidden), "{hidden}: {report}");
        }
        assert!(report.contains("1.2.3"), "{report}");
        // What stands for one name stays the same throughout.
        assert!(
            report.contains("<server 1>") && report.contains("<server 2>"),
            "{report}"
        );
        assert!(report.contains("<account 1>"), "{report}");
        // The ports and the account "al" inside other words stay readable.
        assert!(report.contains(":2222"), "{report}");
    }
    let report = diagnosis.report(Language::English, "1.2.3", true);
    assert!(report.contains("password"), "{report}");
}

#[test]
fn the_complete_report_says_everything_the_screen_does() {
    let diagnosis = refused();
    let report = diagnosis.report(Language::English, "1.2.3", false);
    for line in diagnosis.lines(Language::English) {
        assert!(report.contains(&line), "{line}: {report}");
    }
}

#[test]
fn a_diagnosis_runs_until_its_session_ends() {
    let mut diagnosis = Diagnosis::new("db", Path::new("/home/someone"));
    assert_eq!(diagnosis.outcome(), Outcome::Running);
    assert!(diagnosis.lines(Language::English).is_empty());
    diagnosis.follow(&target(SERVER, "alice"), Duration::ZERO);
    // What a session prints or asks is not a step.
    diagnosis.follow(&SessionEvent::Output(b"noise".to_vec()), Duration::ZERO);
    assert_eq!(diagnosis.lines(Language::English).len(), 1);
    diagnosis.follow(
        &SessionEvent::Closed(SessionEnd::Exited(Some(0))),
        Duration::ZERO,
    );
    assert_eq!(diagnosis.outcome(), Outcome::Succeeded);
}

fn milliseconds(count: u64) -> Duration {
    Duration::from_millis(count)
}

#[test]
fn each_answer_of_a_server_says_how_long_it_took() {
    let mut diagnosis = Diagnosis::new("db", Path::new("/home/someone"));
    let offered = step(Step::Offered {
        methods: vec!["password".to_owned()],
    });
    let trying = step(Step::Trying {
        method: Method::Password,
    });
    let refused = step(Step::Refused {
        method: Method::Password,
    });
    diagnosis.follow(&target(SERVER, "alice"), milliseconds(1));
    diagnosis.follow(&step(Step::Reached { millis: 40 }), milliseconds(41));
    diagnosis.follow(&offered, milliseconds(66));
    diagnosis.follow(&trying, milliseconds(66));
    // The time the user takes to answer is not that of the server.
    diagnosis.follow(
        &SessionEvent::Question {
            id: 1,
            question: Question::Password {
                account: "alice".to_owned(),
                retry: false,
                vault: None,
            },
        },
        milliseconds(70),
    );
    diagnosis.answered(milliseconds(9_070));
    diagnosis.follow(&refused, milliseconds(9_100));
    let lines = diagnosis.lines(Language::English);
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(lines[2].ends_with("(+25 ms)"), "{lines:?}");
    assert!(lines[4].ends_with("(+30 ms)"), "{lines:?}");
    // What announces a step took no time of its own.
    for announced in [0, 1, 3] {
        assert!(!lines[announced].contains("(+"), "{lines:?}");
    }
}

#[test]
fn an_unanswered_question_leaves_the_next_step_untimed() {
    let mut diagnosis = Diagnosis::new("db", Path::new("/home/someone"));
    diagnosis.follow(&target(SERVER, "alice"), Duration::ZERO);
    diagnosis.follow(
        &SessionEvent::Question {
            id: 1,
            question: Question::Password {
                account: "alice".to_owned(),
                retry: false,
                vault: None,
            },
        },
        milliseconds(5),
    );
    diagnosis.follow(
        &SessionEvent::Closed(SessionEnd::Failed(SshError::Cancelled)),
        milliseconds(8_000),
    );
    let lines = diagnosis.lines(Language::English);
    assert!(!lines[1].contains("(+"), "{lines:?}");
}

#[test]
fn the_ticket_held_comes_first_and_is_hidden_in_the_report() {
    let now = UNIX_EPOCH + Duration::from_secs(1_000);
    let held = Held {
        cache: "FILE:/tmp/nothing".to_owned(),
        principal: "carol/admin@LAB".to_owned(),
        starts: std::time::SystemTime::UNIX_EPOCH,
        ends: now + Duration::from_secs(3_600),
        renewable_until: None,
    };
    let diagnosis = Diagnosis::new("db", Path::new("/home/someone"))
        .with_ticket(TicketStatus::Valid(held), now);
    // Nothing has happened yet.
    assert_eq!(diagnosis.outcome(), Outcome::Running);
    let lines = diagnosis.lines(Language::English);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("carol/admin@LAB"), "{lines:?}");
    let report = diagnosis.report(Language::English, "1.2.3", true);
    for hidden in ["carol", "LAB", "/tmp/nothing"] {
        assert!(!report.contains(hidden), "{hidden}: {report}");
    }
    assert!(report.contains("<account 1>@<realm>"), "{report}");
}

#[test]
fn the_report_hides_the_names_of_key_files() {
    let mut diagnosis = Diagnosis::new("db", Path::new("/home/someone"));
    diagnosis.follow(&target(SERVER, "alice"), Duration::ZERO);
    for place in [
        KeyPlace::File(PathBuf::from("/home/someone/.ssh/id_payroll")),
        KeyPlace::File(PathBuf::from("/srv/keys/backup key")),
        KeyPlace::Agent,
    ] {
        diagnosis.follow(
            &step(Step::Key {
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint: "SHA256:AbCdEf0123456789".to_owned(),
                place,
            }),
            Duration::ZERO,
        );
    }
    let report = diagnosis.report(Language::English, "1.2.3", true);
    for hidden in ["payroll", "backup", "/srv", "AbCdEf0123456789"] {
        assert!(!report.contains(hidden), "{hidden}: {report}");
    }
    assert!(
        report.contains("<key file 1>") && report.contains("<key file 2>"),
        "{report}"
    );
    assert!(report.contains("agent"), "{report}");
    let complete = diagnosis.report(Language::English, "1.2.3", false);
    assert!(
        complete.contains("/home/someone/.ssh/id_payroll"),
        "{complete}"
    );
}

/// A server `db` in a folder setting the account, with what applies to it.
fn of_an_inventory() -> (ServerId, Defaults) {
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "Payroll").unwrap();
    let settings = ServerSettings {
        user: Some("carol".to_owned()),
        delegation: Some(TicketDelegation::TrustedServers),
        ..ServerSettings::default()
    };
    organisation.set_folder_settings(folder, settings).unwrap();
    let id = organisation
        .add_server(NewServer {
            name: "db".to_owned(),
            address: "db.example.test".to_owned(),
            folder,
            ..NewServer::default()
        })
        .unwrap();
    let defaults = Defaults {
        user: "local".to_owned(),
        home: PathBuf::from("/home/someone"),
        agent: None,
        config: SshConfig::default(),
        delegation: Delegation::Never,
        directory: Default::default(),
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), &organisation),
    };
    (ServerId::Manual(id), defaults)
}

fn line<'a>(lines: &'a [String], start: &str) -> &'a str {
    lines
        .iter()
        .find(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("no line {start}: {lines:?}"))
}

#[test]
fn each_setting_of_a_server_says_where_it_comes_from() {
    let (server, defaults) = of_an_inventory();
    let typed = Destination::new("db:2200", "", "");
    let diagnosis = Diagnosis::new("db:2200", Path::new("/home/someone"))
        .with_settings(&server, &typed, &defaults);
    let lines = diagnosis.lines(Language::English);
    assert!(line(&lines, "Account").contains("identity"), "{lines:?}");
    assert!(line(&lines, "Port").contains("typed"), "{lines:?}");
    assert!(
        line(&lines, "Ticket delegation").contains("folder Payroll"),
        "{lines:?}"
    );
    for usual in [
        "Go through (jump hosts)",
        "Key file",
        "Sign-in order",
        "Agent forwarding",
    ] {
        assert!(line(&lines, usual).contains("usual value"), "{lines:?}");
    }
    assert!(
        line(&lines, "Ticket delegation").contains("Trusted servers"),
        "{lines:?}"
    );
    // The values that tell whom it is about are left to the steps.
    assert!(!lines.join("\n").contains("carol"), "{lines:?}");

    let report = diagnosis.report(Language::English, "1.2.3", true);
    assert!(!report.contains("Payroll"), "{report}");
    assert!(report.contains("folder <folder 1>"), "{report}");
}

#[test]
fn what_is_typed_comes_before_the_settings() {
    let (server, defaults) = of_an_inventory();
    let typed = Destination::new("al@db", "gate", "~/.ssh/other");
    let diagnosis = Diagnosis::new("al@db", Path::new("/home/someone"))
        .with_settings(&server, &typed, &defaults);
    let lines = diagnosis.lines(Language::French);
    for given in ["Compte", "Passer par (rebond)", "Fichier de clé"] {
        assert!(line(&lines, given).contains("saisi"), "{lines:?}");
    }
    assert!(line(&lines, "Port").contains("valeur usuelle"), "{lines:?}");
}

#[test]
fn the_diagnosis_says_which_agent_was_asked_and_when_none_answers() {
    use sgkterm_core::i18n::Language;
    let said = |socket: Option<&str>, keys: Option<usize>| {
        let step = Step::Agent {
            socket: socket.map(PathBuf::from),
            keys,
        };
        Language::English.diagnosis_step(&step)
    };
    assert_eq!(
        said(Some("/run/pass.sock"), Some(3)),
        "SSH agent /run/pass.sock: 3 key(s)."
    );
    assert_eq!(
        said(Some("/run/pass.sock"), None),
        "SSH agent /run/pass.sock: no answer; the key files are used."
    );
    assert_eq!(said(None, None), "No SSH agent is asked.");
}
