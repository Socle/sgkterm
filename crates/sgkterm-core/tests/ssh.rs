// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SSH sessions against a server in memory.

#![cfg(unix)]

mod support;

use std::{
    fs,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use russh::keys::{Algorithm, HashAlg, PrivateKey, ssh_key::LineEnding};
use sgkterm_core::{
    ServerAddress,
    session::{Progress, SessionEnd, SessionEvent},
    sftp::{Bounds, FetchError, FilesError, Kind, UploadError, Way},
    ssh::{
        Answer, Hop, KerberosFailure, KeyPlace, KeySource, KnownHosts, Method, PasswordTurns,
        Question, Secret, SshError, SshRequest, Step, connect, diagnose,
    },
    terminal::TerminalSize,
    transfers::{Arrived, Choice, Job, Marker, News, Order, TransferError, Transfers},
    vault::{Cost, SecretId, SharedVault, Vault, VaultState},
};
use support::{Client, FileService, Rules, Server, new_key, no_question};

struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn own_known_hosts(&self) -> PathBuf {
        self.folder.path().join("known_hosts")
    }

    fn request(&self, route: Vec<Hop>) -> SshRequest {
        SshRequest {
            env: Vec::new(),
            signal_commands: false,
            route,
            known_hosts: KnownHosts {
                read: Vec::new(),
                write: self.own_known_hosts(),
            },
            connect_timeout: Duration::from_secs(5),
            keepalive: Some(Duration::from_secs(30)),
            vault: None,
            kept_passwords: PasswordTurns::default(),
            summary: false,
            script: Vec::new(),
            tmux_session: None,
            proxy: None,
            // No test may look at the tickets of whoever runs it.
            ticket_cache: Some(format!(
                "FILE:{}",
                self.folder.path().join("no-tickets").display()
            )),
        }
    }

    fn open(&self, route: Vec<Hop>) -> Client {
        Client::new(connect(self.request(route), TerminalSize::new(80, 24)))
    }

    /// Records the key of a server, so that no question is asked about it.
    fn trust(&self, server: &Server) {
        let known = self.request(Vec::new()).known_hosts;
        known
            .record(
                "127.0.0.1",
                server.address.port(),
                server.host_key.public_key(),
            )
            .unwrap();
    }

    fn key_file(&self, name: &str, key: &PrivateKey) -> PathBuf {
        let path = self.folder.path().join(name);
        fs::write(&path, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        path
    }
}

fn hop(address: SocketAddr) -> Hop {
    let address: ServerAddress = address.to_string().parse().unwrap();
    Hop::new("alice", address)
}

fn secret(text: &str) -> Answer {
    Answer::Secret(Secret::from(text))
}

/// Accepts host keys and gives `password`.
fn with_password(password: &'static str) -> impl FnMut(&Question) -> Answer {
    move |question| match question {
        Question::HostKey { .. } => Answer::Accept,
        Question::Password { .. } => secret(password),
        other => panic!("unexpected question: {other:?}"),
    }
}

fn failure(end: SessionEnd) -> SshError {
    match end {
        SessionEnd::Failed(error) => error,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn an_unknown_server_is_shown_then_recorded() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));

    let fingerprint = server
        .host_key
        .public_key()
        .fingerprint(HashAlg::Sha256)
        .to_string();
    assert_eq!(
        client.questions[0],
        Question::HostKey {
            server: server.address.to_string(),
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint,
        }
    );
    assert_eq!(
        client.questions[1],
        Question::Password {
            account: format!("alice@{}", server.address),
            retry: false,
            vault: None,
        }
    );
    let connected = SessionEvent::Progress(Progress::Connected);
    assert!(client.events.contains(&connected), "{:?}", client.events);

    client.type_line("hello");
    client.expect("got: hello", no_question);
    client.type_line("exit 4");
    assert_eq!(client.end(no_question), SessionEnd::Exited(Some(4)));
    assert!(
        server
            .log()
            .contains(&"pty xterm-256color 80x24".to_owned())
    );

    // The second time, the server is known.
    let mut again = home.open(vec![hop(server.address)]);
    again.expect("welcome", with_password("open"));
    assert!(matches!(again.questions[..], [Question::Password { .. }]));
}

/// Nothing was asked of the server that would let it open anything.
#[test]
fn every_channel_the_server_opens_is_refused() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));

    client.type_line("intrude");
    client.expect("intrusion over", no_question);

    let text = client.text();
    for kind in [
        "session",
        "direct-tcpip",
        "direct-streamlocal",
        "forwarded-tcpip",
        "forwarded-streamlocal",
        "agent",
        "x11",
    ] {
        assert!(
            text.contains(&format!("\n{kind} refused")),
            "{kind}: {text}"
        );
    }
    // The shell goes on.
    client.type_line("hello");
    client.expect("got: hello", no_question);
}

#[test]
fn a_refused_server_key_is_not_recorded() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut client = home.open(vec![hop(server.address)]);
    let end = client.end(|_| Answer::Cancel);
    assert_eq!(
        failure(end),
        SshError::HostKeyRefused {
            server: server.address.to_string()
        }
    );
    assert!(!home.own_known_hosts().exists());
    assert!(server.log().is_empty(), "{:?}", server.log());
}

#[test]
fn a_changed_server_key_is_refused_unless_replaced() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let other = new_key();
    let known_hosts = home.request(Vec::new()).known_hosts;
    let port = server.address.port();
    known_hosts
        .record("127.0.0.1", port, other.public_key())
        .unwrap();
    let recorded = fs::read(home.own_known_hosts()).unwrap();

    // Refused: the error says where the other key is, nothing is sent or kept.
    let mut client = home.open(vec![hop(server.address)]);
    let mut asked = Vec::new();
    let error = failure(client.end(|question| {
        asked.push(question.clone());
        Answer::Cancel
    }));
    assert!(
        matches!(&asked[..], [Question::HostKeyChanged { line: 1, previous, .. }]
            if previous.len() == 1),
        "{asked:?}"
    );
    assert!(
        matches!(&error, SshError::HostKeyChanged { line: 1, file, .. }
            if *file == home.own_known_hosts()),
        "{error:?}"
    );
    assert!(server.log().is_empty());
    assert_eq!(fs::read(home.own_known_hosts()).unwrap(), recorded);

    // Replaced: the new key is the one trusted, the former one no longer.
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", |question| match question {
        Question::HostKeyChanged { .. } => Answer::Accept,
        _ => secret("open"),
    });
    assert!(!server.log().is_empty());
    let check = |key: &PrivateKey| {
        known_hosts
            .check("127.0.0.1", port, key.public_key())
            .unwrap()
    };
    assert!(
        matches!(
            check(&other),
            sgkterm_core::ssh::HostKeyVerdict::Changed { .. }
        ),
        "{:?}",
        check(&other)
    );

    // And it can come back.
    known_hosts
        .replace("127.0.0.1", port, other.public_key())
        .unwrap();
    assert_eq!(check(&other), sgkterm_core::ssh::HostKeyVerdict::Trusted);
}

#[test]
fn the_server_is_asked_for_the_kind_of_key_already_recorded() {
    let ecdsa = PrivateKey::random(
        &mut rand::rng(),
        Algorithm::Ecdsa {
            curve: russh::keys::EcdsaCurve::NistP256,
        },
    )
    .unwrap();
    // Ed25519 comes first by default.
    let server = Server::start_with_keys(Rules::password("open"), vec![new_key(), ecdsa.clone()]);
    let home = Home::new();
    home.request(Vec::new())
        .known_hosts
        .record("127.0.0.1", server.address.port(), ecdsa.public_key())
        .unwrap();
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));
    assert!(matches!(client.questions[..], [Question::Password { .. }]));
}

#[test]
fn a_revoked_server_key_blocks() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let line = format!(
        "@revoked * {}\n",
        server.host_key.public_key().to_openssh().unwrap()
    );
    fs::write(home.own_known_hosts(), line).unwrap();
    let mut client = home.open(vec![hop(server.address)]);
    let error = failure(client.end(no_question));
    assert!(
        matches!(error, SshError::HostKeyRevoked { .. }),
        "{error:?}"
    );
}

#[test]
fn an_unreadable_known_hosts_file_blocks() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut request = home.request(vec![hop(server.address)]);
    request.known_hosts.read = vec![home.folder.path().to_path_buf()];
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let error = failure(client.end(no_question));
    assert!(matches!(error, SshError::KnownHosts { .. }), "{error:?}");
}

#[test]
fn a_wrong_password_is_asked_again_three_times() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    let error = failure(client.end(|_| secret("wrong")));
    assert_eq!(
        error,
        SshError::AuthenticationFailed {
            server: server.address.to_string(),
            tried: vec![Method::Password],
            kerberos: None,
        }
    );
    let retries: Vec<_> = client
        .questions
        .iter()
        .map(|q| matches!(q, Question::Password { retry: true, .. }))
        .collect();
    assert_eq!(retries, [false, true, true]);
}

#[test]
fn a_server_that_gives_up_after_one_password_reports_a_refusal() {
    let server = Server::start(Rules {
        one_password_only: true,
        ..Rules::password("open")
    });
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    let error = failure(client.end(|_| secret("wrong")));
    assert!(
        matches!(error, SshError::AuthenticationFailed { .. }),
        "{error:?}"
    );
    assert_eq!(client.questions.len(), 1);
}

#[test]
fn a_wrong_interactive_answer_may_be_corrected() {
    let server = Server::start(Rules {
        interactive: Some(("al".to_owned(), "123456".to_owned())),
        ..Rules::default()
    });
    let home = Home::new();
    home.trust(&server);
    let mut codes = ["000000", "123456"].into_iter();
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", |_| {
        let code = codes.next().unwrap();
        Answer::Responses(vec![Secret::from("al"), Secret::from(code)])
    });
    let retries: Vec<_> = client
        .questions
        .iter()
        .map(|q| matches!(q, Question::Interactive { retry: true, .. }))
        .collect();
    assert_eq!(retries, [false, true]);
}

#[test]
fn answers_keyboard_interactive_prompts() {
    let server = Server::start(Rules {
        interactive: Some(("al".to_owned(), "123456".to_owned())),
        ..Rules::default()
    });
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", |_| {
        Answer::Responses(vec![Secret::from("al"), Secret::from("123456")])
    });
    let Question::Interactive {
        instructions,
        prompts,
        ..
    } = &client.questions[0]
    else {
        panic!("{:?}", client.questions);
    };
    assert_eq!(instructions, "Answer both");
    assert_eq!(
        (prompts[0].text.as_str(), prompts[0].echo),
        ("Name: ", true)
    );
    assert!(!prompts[1].echo);
}

#[test]
fn a_key_file_opens_the_session_without_a_secret() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    // A missing file and a file that is no key are skipped.
    let junk = home.folder.path().join("junk");
    fs::write(&junk, "not a key").unwrap();
    hop.identity_files = vec![
        home.folder.path().join("absent"),
        junk,
        home.key_file("id", &key),
    ];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", no_question);
}

#[test]
fn an_encrypted_key_asks_for_its_passphrase() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    let path = home.key_file("id", &encrypted);
    let mut hop = hop(server.address);
    hop.identity_files = vec![path.clone()];
    let mut answers = [secret("wrong"), secret("phrase")].into_iter();
    let mut client = home.open(vec![hop]);
    client.expect("welcome", |_| answers.next().unwrap());
    assert_eq!(
        client.questions,
        [false, true].map(|retry| Question::Passphrase {
            key: path.clone(),
            retry,
            vault: None,
        })
    );
}

#[test]
fn a_skipped_passphrase_leaves_the_next_method() {
    let key = new_key();
    let server = Server::start(Rules {
        password: Some("open".to_owned()),
        ..Rules::public_key(&key)
    });
    let home = Home::new();
    home.trust(&server);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    let mut hop = hop(server.address);
    hop.identity_files = vec![home.key_file("id", &encrypted)];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", |question| match question {
        Question::Passphrase { .. } => Answer::Skip,
        _ => secret("open"),
    });
    assert!(!server.log().contains(&"publickey alice".to_owned()));
}

#[test]
fn a_server_may_require_a_key_then_a_password() {
    let key = new_key();
    let server = Server::start(Rules {
        password: Some("open".to_owned()),
        key_then_password: true,
        ..Rules::public_key(&key)
    });
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    hop.identity_files = vec![home.key_file("id", &key)];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
}

#[test]
fn only_the_methods_asked_for_are_tried() {
    let key = new_key();
    let server = Server::start(Rules {
        password: Some("open".to_owned()),
        ..Rules::public_key(&key)
    });
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    hop.identity_files = vec![home.key_file("id", &key)];
    hop.methods = vec![Method::Password];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    assert!(!server.log().contains(&"publickey alice".to_owned()));
}

#[test]
fn the_order_a_folder_gives_is_the_order_tried() {
    use sgkterm_core::{
        inventory::{
            Catalog, FolderId, Inventory, MethodGroup, NewServer, Organisation, ServerSettings,
        },
        ssh::{Defaults, Delegation, route},
    };

    for (order, first) in [
        ([MethodGroup::Password, MethodGroup::Keys], "password alice"),
        (
            [MethodGroup::Keys, MethodGroup::Password],
            "publickey alice",
        ),
    ] {
        let key = new_key();
        let server = Server::start(Rules {
            password: Some("open".to_owned()),
            ..Rules::public_key(&key)
        });
        let home = Home::new();
        home.trust(&server);
        fs::create_dir(home.folder.path().join(".ssh")).unwrap();
        home.key_file(".ssh/id_ed25519", &key);
        let mut organisation = Organisation::default();
        let folder = organisation.add_folder(FolderId::ROOT, "f").unwrap();
        let settings = ServerSettings {
            user: Some("alice".to_owned()),
            port: Some(server.address.port()),
            methods: Some(order.to_vec()),
            ..ServerSettings::default()
        };
        organisation.set_folder_settings(folder, settings).unwrap();
        organisation
            .add_server(NewServer {
                name: "memory".to_owned(),
                address: "127.0.0.1".to_owned(),
                folder,
                ..NewServer::default()
            })
            .unwrap();
        let defaults = Defaults {
            user: "nobody".to_owned(),
            home: home.folder.path().to_path_buf(),
            agent: None,
            config: Default::default(),
            delegation: Delegation::Never,
            directory: Default::default(),
            directory_user: None,
            catalog: Catalog::new(&Inventory::default(), &organisation),
        };
        let mut client = home.open(route("memory", "", "", &defaults).unwrap());
        client.expect("welcome", with_password("open"));
        assert_eq!(
            server
                .log()
                .first()
                .map(String::as_str)
                .map(|line| { line.starts_with(first) }),
            Some(true),
            "{:?}",
            server.log()
        );
    }
}

/// An agent holding `key`, listening in the folder of the test.
fn agent(home: &Home, key: &PrivateKey) -> (tokio::runtime::Runtime, PathBuf) {
    agent_holding(home, std::slice::from_ref(key))
}

fn agent_holding(home: &Home, keys: &[PrivateKey]) -> (tokio::runtime::Runtime, PathBuf) {
    use russh::keys::agent::{client::AgentClient, server};
    use tokio_stream::wrappers::UnixListenerStream;

    let socket = home.folder.path().join("agent");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(server::serve(UnixListenerStream::new(listener), ()));
        let mut client = AgentClient::connect_uds(&socket).await.unwrap();
        for key in keys {
            client.add_identity(key, &[]).await.unwrap();
        }
    });
    (runtime, socket)
}

#[test]
fn the_agent_signs_for_the_session() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let (_agent, socket) = agent(&home, &key);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    let mut client = home.open(vec![hop]);
    client.expect("welcome", no_question);
}

/// A server, and a hop to it with an agent holding the key it accepts.
fn with_an_agent() -> (Server, Home, tokio::runtime::Runtime, Hop) {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let (agent, socket) = agent(&home, &key);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    (server, home, agent, hop)
}

#[test]
fn a_server_lent_the_agent_uses_it() {
    let (server, home, _agent, mut hop) = with_an_agent();
    hop.forward_agent = true;
    let lent = Progress::AgentLent {
        server: server.address.to_string(),
    };
    let mut client = home.open(vec![hop]);
    client.expect("agent holds 1", no_question);
    assert!(client.events.contains(&SessionEvent::Progress(lent)));
}

#[test]
fn an_agent_not_lent_stays_out_of_reach() {
    let (server, home, _agent, hop) = with_an_agent();
    assert!(!hop.forward_agent);
    let mut client = home.open(vec![hop]);
    client.expect("welcome", no_question);
    // The server tries all the same.
    client.type_line("intrude");
    client.expect("intrusion over", no_question);
    assert!(
        client.text().contains("\nagent refused"),
        "{}",
        client.text()
    );
    assert!(!server.log().contains(&"agent asked".to_owned()));
}

#[test]
fn a_lent_agent_opens_no_other_channel() {
    let (_server, home, _agent, mut hop) = with_an_agent();
    hop.forward_agent = true;
    let mut client = home.open(vec![hop]);
    client.expect("agent holds 1", no_question);
    client.type_line("intrude");
    client.expect("intrusion over", no_question);
    let text = client.text();
    assert!(text.contains("\nagent accepted"), "{text}");
    for kind in ["session", "direct-tcpip", "forwarded-tcpip", "x11"] {
        assert!(
            text.contains(&format!("\n{kind} refused")),
            "{kind}: {text}"
        );
    }
}

#[test]
fn a_server_crossed_is_never_lent_the_agent() {
    let (crossed, home, _agent, mut jump) = with_an_agent();
    let target = Server::start(Rules::password("open"));
    home.trust(&target);
    // Even when its hop asks: only the destination runs a shell.
    jump.forward_agent = true;
    let mut client = home.open(vec![jump, hop(target.address)]);
    client.expect("welcome", with_password("open"));
    assert!(!crossed.log().contains(&"agent asked".to_owned()));
    assert!(!target.log().contains(&"agent asked".to_owned()));
}

#[test]
fn without_an_agent_there_is_nothing_to_lend() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    hop.forward_agent = true;
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    let nothing = Progress::NoAgentToLend {
        server: server.address.to_string(),
    };
    assert!(client.events.contains(&SessionEvent::Progress(nothing)));
    assert!(!server.log().contains(&"agent asked".to_owned()));
}

#[test]
fn a_key_held_by_the_agent_needs_no_passphrase() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let (_agent, socket) = agent(&home, &key);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    let mut hop = hop(server.address);
    hop.identity_files = vec![home.key_file("id", &encrypted)];
    hop.agent = Some(socket);
    let mut client = home.open(vec![hop]);
    client.expect("welcome", no_question);
}

#[test]
fn an_absent_agent_is_not_fatal() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    hop.agent = Some(home.folder.path().join("no-agent"));
    hop.identity_files = vec![home.key_file("id", &key)];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", no_question);
}

#[test]
fn a_chosen_key_is_offered_before_a_crowded_agent() {
    let key = new_key();
    // Like OpenSSH, which hangs up after a few refused keys.
    let server = Server::start(Rules {
        attempts: 3,
        ..Rules::public_key(&key)
    });
    let home = Home::new();
    home.trust(&server);
    let others: Vec<_> = (0..8).map(|_| new_key()).collect();
    let (_agent, socket) = agent_holding(&home, &others);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    hop.chosen_key = Some(home.key_file("chosen", &key));
    home.open(vec![hop]).expect("welcome", no_question);
}

#[test]
fn a_chosen_key_held_by_the_agent_needs_no_passphrase() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let (_agent, socket) = agent(&home, &key);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    let mut hop = hop(server.address);
    hop.chosen_key = Some(home.key_file("chosen", &encrypted));
    hop.agent = Some(socket);
    home.open(vec![hop]).expect("welcome", no_question);
}

/// A server that hangs up quickly, and an agent full of keys it does not know
/// with the right one last.
fn crowded(key: &PrivateKey) -> (Server, Home, tokio::runtime::Runtime, PathBuf) {
    let server = Server::start(Rules {
        attempts: 3,
        ..Rules::public_key(key)
    });
    let home = Home::new();
    home.trust(&server);
    let mut keys: Vec<_> = (0..8).map(|_| new_key()).collect();
    keys.push(key.clone());
    let (runtime, socket) = agent_holding(&home, &keys);
    (server, home, runtime, socket)
}

#[test]
fn the_agent_offers_first_the_keys_of_the_named_files() {
    let key = new_key();
    let (server, home, _agent, socket) = crowded(&key);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    hop.identity_files = vec![home.key_file("named", &encrypted)];
    home.open(vec![hop]).expect("welcome", no_question);
}

#[test]
fn only_the_named_identities_are_offered_when_asked() {
    let named = new_key();
    let other = new_key();
    let server = Server::start(Rules {
        password: Some("open".to_owned()),
        ..Rules::public_key(&other)
    });
    let home = Home::new();
    home.trust(&server);
    // The agent holds a key the server would accept, which is not named.
    let (_agent, socket) = agent(&home, &other);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    hop.identity_files = vec![home.key_file("named", &named)];
    hop.identities_only = true;
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    let offers = server
        .log()
        .iter()
        .filter(|e| *e == "publickey alice")
        .count();
    assert_eq!(offers, 1);
}

#[test]
fn a_server_key_is_looked_up_under_its_alias() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.request(Vec::new())
        .known_hosts
        .record("shared-name", 22, server.host_key.public_key())
        .unwrap();
    let mut hop = hop(server.address);
    hop.host_key_alias = Some("shared-name".to_owned());
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    assert!(matches!(client.questions[..], [Question::Password { .. }]));
}

#[test]
fn a_hop_may_read_its_own_known_hosts_files() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let file = home.folder.path().join("elsewhere");
    let line = format!(
        "[127.0.0.1]:{} {}\n",
        server.address.port(),
        server.host_key.public_key().to_openssh().unwrap()
    );
    fs::write(&file, line).unwrap();
    let mut hop = hop(server.address);
    hop.known_hosts = Some(vec![file]);
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    assert!(matches!(client.questions[..], [Question::Password { .. }]));
}

#[test]
fn a_hop_may_have_its_own_delay() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut hop = hop(silent.local_addr().unwrap());
    hop.connect_timeout = Some(Duration::from_millis(300));
    let started = std::time::Instant::now();
    let mut client = Home::new().open(vec![hop]);
    let error = failure(client.end(no_question));
    assert!(matches!(error, SshError::TimedOut { .. }), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn ecdsa_keys_work_too() {
    let key = PrivateKey::random(
        &mut rand::rng(),
        Algorithm::Ecdsa {
            curve: russh::keys::EcdsaCurve::NistP256,
        },
    )
    .unwrap();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let mut hop = hop(server.address);
    hop.identity_files = vec![home.key_file("id", &key)];
    home.open(vec![hop]).expect("welcome", no_question);
}

#[test]
fn reaches_a_server_through_a_jump_host() {
    let jump = Server::start(Rules::password("first"));
    let target = Server::start(Rules::password("second"));
    let home = Home::new();
    let mut client = home.open(vec![hop(jump.address), hop(target.address)]);
    client.expect("welcome", |question| match question {
        Question::HostKey { .. } => Answer::Accept,
        Question::Password { account, .. } if account.ends_with(&jump.address.to_string()) => {
            secret("first")
        }
        _ => secret("second"),
    });
    // Each server is checked, in the order of the route.
    let checked: Vec<_> = client
        .questions
        .iter()
        .filter_map(|q| match q {
            Question::HostKey { server, .. } => Some(server.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        checked,
        [jump.address.to_string(), target.address.to_string()]
    );
    // The jump host forwards, and never sees the password of the target.
    let forward = format!("forward {}", target.address);
    assert!(jump.log().contains(&forward), "{:?}", jump.log());
    assert!(jump.log().iter().all(|entry| !entry.contains("second")));
    client.type_line("far");
    client.expect("got: far", no_question);
}

#[test]
fn crosses_several_jump_hosts() {
    let key = new_key();
    let servers: Vec<_> = (0..3)
        .map(|_| Server::start(Rules::public_key(&key)))
        .collect();
    let home = Home::new();
    let file = home.key_file("id", &key);
    let route = servers
        .iter()
        .map(|server| {
            home.trust(server);
            let mut hop = hop(server.address);
            hop.identity_files = vec![file.clone()];
            hop
        })
        .collect();
    home.open(route).expect("welcome", no_question);
}

/// An address where nothing listens.
fn closed_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

#[test]
fn an_unreachable_server_is_named() {
    let address = closed_port();
    let mut client = Home::new().open(vec![hop(address)]);
    let error = failure(client.end(no_question));
    assert!(
        matches!(&error, SshError::Unreachable { server, .. } if *server == address.to_string()),
        "{error:?}"
    );
}

#[test]
fn a_jump_host_that_cannot_reach_names_the_target() {
    let jump = Server::start(Rules::password("first"));
    let home = Home::new();
    home.trust(&jump);
    let address = closed_port();
    let mut client = home.open(vec![hop(jump.address), hop(address)]);
    let error = failure(client.end(with_password("first")));
    assert!(
        matches!(&error, SshError::Unreachable { server, .. } if *server == address.to_string()),
        "{error:?}"
    );
}

#[test]
fn a_silent_server_times_out() {
    // Accepts the connection and says nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let home = Home::new();
    let mut request = home.request(vec![hop(address)]);
    request.connect_timeout = Duration::from_millis(300);
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    assert_eq!(
        failure(client.end(no_question)),
        SshError::TimedOut {
            server: address.to_string()
        }
    );
}

#[test]
fn an_empty_route_is_refused() {
    let mut client = Home::new().open(Vec::new());
    assert_eq!(failure(client.end(no_question)), SshError::NoServer);
}

#[test]
fn the_server_follows_the_size_of_the_terminal() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    // A size known before the connection is the one of the first request.
    client.session.resize(TerminalSize::new(90, 20));
    client.expect("welcome", with_password("open"));
    client.session.resize(TerminalSize::new(100, 30));
    client.expect("size 100x30", no_question);
    assert!(
        server
            .log()
            .contains(&"pty xterm-256color 90x20".to_owned())
    );
}

#[test]
fn what_is_typed_early_reaches_the_shell() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.type_line("early");
    client.expect("got: early", with_password("open"));
}

#[test]
fn a_large_output_arrives_whole_to_a_slow_reader() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));
    client.type_line("flood 8000000");
    std::thread::sleep(Duration::from_millis(300));
    client.expect("flooded", no_question);
    assert!(client.output.len() >= 8_000_000);
}

#[test]
fn a_lost_connection_is_not_an_exit() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));
    client.type_line("drop");
    let error = failure(client.end(no_question));
    assert!(
        matches!(error, SshError::ConnectionLost { .. }),
        "{error:?}"
    );
}

#[test]
fn cancelling_a_secret_cancels_the_connection() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    assert_eq!(failure(client.end(|_| Answer::Cancel)), SshError::Cancelled);
}

#[test]
fn closing_ends_a_session_that_waits_for_an_answer() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let client = home.open(vec![hop(server.address)]);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut closed = false;
    while !closed {
        assert!(std::time::Instant::now() < deadline);
        match client.session.events().try_recv() {
            Ok(SessionEvent::Question { .. }) => client.session.close(),
            Ok(SessionEvent::Closed(end)) => {
                assert_eq!(end, SessionEnd::Failed(SshError::Cancelled));
                closed = true;
            }
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

#[test]
fn a_secret_never_shows_itself() {
    let secret = Secret::from("hunter2");
    assert!(!format!("{secret:?} {:?}", Answer::Secret(secret.clone())).contains("hunter2"));
    assert_eq!(secret.expose(), "hunter2");
}

const LIGHT: Cost = Cost {
    memory_kib: 32,
    iterations: 1,
    lanes: 1,
};

/// An open vault in the folder of the test.
fn vault(home: &Home) -> SharedVault {
    let vault = SharedVault::new(Vault::new(home.folder.path().join("vault.toml")));
    vault
        .with(|vault| vault.create(&Secret::from("master password"), LIGHT))
        .unwrap();
    vault
}

fn open_with(home: &Home, hop: Hop, vault: &SharedVault) -> Client {
    let mut request = home.request(vec![hop]);
    request.vault = Some(vault.clone());
    Client::new(connect(request, TerminalSize::new(80, 24)))
}

fn account(server: &Server) -> SecretId {
    SecretId::Password(format!("alice@{}", server.address))
}

fn kept(vault: &SharedVault, id: &SecretId) -> Option<Secret> {
    vault.with(|vault| vault.secret(id))
}

fn remember(text: &str) -> Answer {
    Answer::Remember(Secret::from(text))
}

#[test]
fn a_kept_password_opens_the_session_without_a_question() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    vault
        .with(|vault| vault.remember(account(&server), &Secret::from("open")))
        .unwrap();
    open_with(&home, hop(server.address), &vault).expect("welcome", no_question);
}

/// A server asking for `password`, trusted, for which the vault keeps `kept`.
fn keeping(home: &Home, vault: &SharedVault, password: &str, kept: &str) -> Server {
    let server = Server::start(Rules::password(password));
    home.trust(&server);
    vault
        .with(|vault| vault.remember(account(&server), &Secret::from(kept)))
        .unwrap();
    server
}

/// Opens sessions sharing the turns of their kept passwords.
struct Together<'a> {
    home: &'a Home,
    vault: &'a SharedVault,
    turns: PasswordTurns,
}

impl Together<'_> {
    fn open(&self, server: &Server) -> Client {
        let mut request = self.home.request(vec![hop(server.address)]);
        request.vault = Some(self.vault.clone());
        request.kept_passwords = self.turns.clone();
        Client::new(connect(request, TerminalSize::new(80, 24)))
    }
}

fn passwords_sent(server: &Server) -> usize {
    let sent = server.log();
    sent.iter()
        .filter(|entry| entry.starts_with("password "))
        .count()
}

fn waiting() -> Progress {
    Progress::AwaitingAccount {
        account: "alice".to_owned(),
    }
}

fn held() -> Progress {
    Progress::KeptPasswordHeld {
        account: "alice".to_owned(),
    }
}

#[test]
fn a_refused_kept_password_holds_back_those_of_the_same_account() {
    let home = Home::new();
    let vault = vault(&home);
    let first = keeping(&home, &vault, "open", "outdated");
    let second = keeping(&home, &vault, "open", "outdated");
    let together = Together {
        home: &home,
        vault: &vault,
        turns: PasswordTurns::default(),
    };

    let mut one = together.open(&first);
    let (id, question) = one.question();
    assert!(matches!(question, Question::Password { retry: true, .. }));

    // The second waits for the answer, and sends nothing meanwhile.
    let mut two = together.open(&second);
    two.reaches(&waiting());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(passwords_sent(&second), 0);

    // Given up: the kept password of the second is not sent on its own.
    one.session.answer(id, Answer::Cancel);
    let (id, question) = two.question();
    assert!(matches!(question, Question::Password { retry: false, .. }));
    assert!(two.events.contains(&SessionEvent::Progress(held())));
    assert_eq!(passwords_sent(&second), 0);
    two.session.answer(id, secret("open"));
    two.expect("welcome", no_question);

    // A password that proved right lets the kept ones be tried again.
    let third = keeping(&home, &vault, "open", "open");
    together.open(&third).expect("welcome", no_question);
}

#[test]
fn kept_passwords_resume_once_the_refusal_is_answered() {
    let home = Home::new();
    let vault = vault(&home);
    let first = keeping(&home, &vault, "open", "outdated");
    let second = keeping(&home, &vault, "open", "open");
    let together = Together {
        home: &home,
        vault: &vault,
        turns: PasswordTurns::default(),
    };

    let mut one = together.open(&first);
    let (id, _) = one.question();
    let mut two = together.open(&second);
    two.reaches(&waiting());

    one.session.answer(id, secret("open"));
    one.expect("welcome", no_question);
    two.expect("welcome", no_question);
    assert_eq!(passwords_sent(&second), 1);
}

/// A vault opened for another connection is not a choice made for this one: a
/// password just refused elsewhere stays held.
#[test]
fn a_vault_opened_elsewhere_does_not_send_a_held_password() {
    let home = Home::new();
    let vault = vault(&home);
    let first = keeping(&home, &vault, "open", "outdated");
    let second = keeping(&home, &vault, "open", "open");
    let together = Together {
        home: &home,
        vault: &vault,
        turns: PasswordTurns::default(),
    };
    let mut one = together.open(&first);
    let (id, _) = one.question();
    one.session.answer(id, Answer::Cancel);
    one.end(no_question);

    let mut two = together.open(&second);
    let (id, _) = two.question();
    two.session.answer(id, Answer::VaultOpened);
    let (id, _) = two.question();
    assert_eq!(passwords_sent(&second), 0);
    two.session.answer(id, secret("open"));
    two.expect("welcome", no_question);
}

#[test]
fn a_vault_opened_elsewhere_answers_a_waiting_connection() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    vault
        .with(|vault| {
            vault.remember(account(&server), &Secret::from("open"))?;
            vault.lock();
            Ok::<_, sgkterm_core::vault::VaultError>(())
        })
        .unwrap();
    let mut client = open_with(&home, hop(server.address), &vault);
    let user = vault.clone();
    client.expect("welcome", move |_| {
        user.with(|vault| vault.unlock(&Secret::from("master password")))
            .unwrap();
        Answer::VaultOpened
    });
    assert_eq!(client.questions.len(), 1);
}

/// Asking for the vault is an answer: its password is then sent.
#[test]
fn a_held_kept_password_is_sent_when_the_user_asks_for_the_vault() {
    let home = Home::new();
    let vault = vault(&home);
    let first = keeping(&home, &vault, "open", "outdated");
    let second = keeping(&home, &vault, "open", "open");
    let together = Together {
        home: &home,
        vault: &vault,
        turns: PasswordTurns::default(),
    };
    let mut one = together.open(&first);
    let (id, _) = one.question();
    one.session.answer(id, Answer::Cancel);
    one.end(no_question);

    let mut two = together.open(&second);
    let (id, _) = two.question();
    assert_eq!(passwords_sent(&second), 0);
    two.session.answer(id, Answer::UseVault);
    two.expect("welcome", no_question);
}

#[test]
fn a_kept_password_answering_a_question_of_the_server_takes_its_turn() {
    let home = Home::new();
    let vault = vault(&home);
    let rules = || Rules {
        password_prompt: Some(("Password: ".to_owned(), "open".to_owned())),
        ..Rules::default()
    };
    let (first, second) = (Server::start(rules()), Server::start(rules()));
    for server in [&first, &second] {
        home.trust(server);
        vault
            .with(|vault| vault.remember(account(server), &Secret::from("outdated")))
            .unwrap();
    }
    let together = Together {
        home: &home,
        vault: &vault,
        turns: PasswordTurns::default(),
    };

    let mut one = together.open(&first);
    let (id, question) = one.question();
    assert!(matches!(
        question,
        Question::Interactive { retry: true, .. }
    ));
    let mut two = together.open(&second);
    two.reaches(&waiting());
    assert!(
        !second
            .log()
            .iter()
            .any(|entry| entry.starts_with("answer "))
    );

    one.session.answer(id, Answer::Cancel);
    let (_, question) = two.question();
    assert!(matches!(
        question,
        Question::Interactive { retry: false, .. }
    ));
    assert!(
        !second
            .log()
            .iter()
            .any(|entry| entry.starts_with("answer "))
    );
}

#[test]
fn a_password_is_kept_only_when_asked_and_right() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);

    // Typed without asking to keep it.
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| secret("open"));
    assert_eq!(kept(&vault, &account(&server)), None);
    assert!(matches!(
        client.questions[0],
        Question::Password {
            vault: Some(VaultState::Open),
            ..
        }
    ));
    // Refused: never kept.
    let mut client = open_with(&home, hop(server.address), &vault);
    failure(client.end(|_| remember("wrong")));
    assert_eq!(kept(&vault, &account(&server)), None);
    // Right and to be kept.
    let mut answers = [remember("wrong"), remember("open")].into_iter();
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| answers.next().unwrap());
    assert_eq!(kept(&vault, &account(&server)), Some(Secret::from("open")));
}

#[test]
fn a_kept_password_that_no_longer_works_is_asked_anew() {
    let server = Server::start(Rules::password("new"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    vault
        .with(|vault| vault.remember(account(&server), &Secret::from("old")))
        .unwrap();
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| remember("new"));
    assert!(matches!(
        client.questions[..],
        [Question::Password { retry: true, .. }]
    ));
    assert_eq!(kept(&vault, &account(&server)), Some(Secret::from("new")));
}

#[test]
fn a_locked_vault_serves_once_opened_by_the_user() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    vault
        .with(|vault| {
            vault.remember(account(&server), &Secret::from("open"))?;
            vault.lock();
            Ok::<_, sgkterm_core::vault::VaultError>(())
        })
        .unwrap();
    let mut client = open_with(&home, hop(server.address), &vault);
    let user = vault.clone();
    client.expect("welcome", move |question| {
        assert!(matches!(
            question,
            Question::Password {
                vault: Some(VaultState::Locked),
                ..
            }
        ));
        // The user opens the vault, then lets it answer.
        user.with(|vault| vault.unlock(&Secret::from("master password")))
            .unwrap();
        Answer::UseVault
    });
    assert_eq!(client.questions.len(), 1);
}

#[test]
fn a_vault_without_the_secret_leaves_the_question() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    let mut answers = [Answer::UseVault, secret("open")].into_iter();
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| answers.next().unwrap());
    assert_eq!(client.questions.len(), 2);
}

#[test]
fn the_password_asked_by_pam_is_kept_and_used() {
    let server = Server::start(Rules {
        password_prompt: Some(("Password: ".to_owned(), "open".to_owned())),
        ..Rules::default()
    });
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| remember("open"));
    assert!(matches!(
        client.questions[0],
        Question::Interactive {
            vault: Some(VaultState::Open),
            ..
        }
    ));
    assert_eq!(kept(&vault, &account(&server)), Some(Secret::from("open")));
    open_with(&home, hop(server.address), &vault).expect("welcome", no_question);
}

#[test]
fn a_kept_password_never_answers_another_prompt() {
    for prompt in [
        "One-time code: ",
        "OTP password: ",
        "New password: ",
        "Token: ",
        "Verification code: ",
    ] {
        let server = Server::start(Rules {
            password_prompt: Some((prompt.to_owned(), "123456".to_owned())),
            ..Rules::default()
        });
        let home = Home::new();
        home.trust(&server);
        let vault = vault(&home);
        vault
            .with(|vault| vault.remember(account(&server), &Secret::from("open")))
            .unwrap();
        let mut client = open_with(&home, hop(server.address), &vault);
        client.expect("welcome", |_| {
            Answer::Responses(vec![Secret::from("123456")])
        });
        assert!(
            matches!(
                client.questions[..],
                [Question::Interactive { vault: None, .. }]
            ),
            "{prompt}: {:?}",
            client.questions
        );
        assert!(server.log().iter().all(|entry| !entry.contains("open")));
    }
}

#[test]
fn a_passphrase_is_kept_and_used() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    let encrypted = key.encrypt(&mut rand::rng(), "phrase").unwrap();
    let path = home.key_file("id", &encrypted);
    let mut hop = hop(server.address);
    hop.identity_files = vec![path.clone()];

    let mut answers = [remember("wrong"), remember("phrase")].into_iter();
    open_with(&home, hop.clone(), &vault).expect("welcome", |_| answers.next().unwrap());
    let id = SecretId::Passphrase(path);
    assert_eq!(kept(&vault, &id), Some(Secret::from("phrase")));
    open_with(&home, hop, &vault).expect("welcome", no_question);
}

#[test]
fn a_secret_that_cannot_be_kept_is_reported() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let vault = vault(&home);
    // A directory takes the place of the file: it cannot be written.
    let file = home.folder.path().join("vault.toml");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let mut client = open_with(&home, hop(server.address), &vault);
    client.expect("welcome", |_| remember("open"));
    let reported = SessionEvent::Progress(Progress::SecretNotSaved);
    assert!(client.events.contains(&reported), "{:?}", client.events);
}

#[test]
fn a_question_asked_again_tells_the_new_state_of_the_vault() {
    let server = Server::start(Rules {
        password_prompt: Some(("Password: ".to_owned(), "open".to_owned())),
        ..Rules::default()
    });
    let home = Home::new();
    home.trust(&server);
    let vault = SharedVault::new(Vault::new(home.folder.path().join("vault.toml")));
    let mut client = open_with(&home, hop(server.address), &vault);
    let user = vault.clone();
    let mut asked = 0;
    client.expect("welcome", move |_| {
        asked += 1;
        if asked == 1 {
            // The user creates the vault from the question.
            user.with(|vault| vault.create(&Secret::from("master password"), LIGHT))
                .unwrap();
            Answer::UseVault
        } else {
            remember("open")
        }
    });
    let states: Vec<_> = client
        .questions
        .iter()
        .filter_map(|question| match question {
            Question::Interactive { vault, .. } => *vault,
            _ => None,
        })
        .collect();
    assert_eq!(states, [VaultState::Absent, VaultState::Open]);
    assert_eq!(kept(&vault, &account(&server)), Some(Secret::from("open")));
}

/// Whether the session said that Kerberos did not open it.
fn told_about_kerberos(events: &[SessionEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            SessionEvent::Progress(Progress::KerberosFailed { .. })
        )
    })
}

#[test]
fn without_a_ticket_the_other_methods_follow_in_silence() {
    let server = Server::start(Rules {
        kerberos: true,
        ..Rules::password("open")
    });
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));
    // Most computers hold no ticket: there is nothing to report.
    assert!(!told_about_kerberos(&client.events), "{:?}", client.events);
}

#[test]
fn a_refusal_says_that_no_ticket_was_held() {
    let server = Server::start(Rules {
        kerberos: true,
        ..Rules::default()
    });
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    assert_eq!(
        failure(client.end(no_question)),
        SshError::AuthenticationFailed {
            server: server.address.to_string(),
            tried: vec![Method::Kerberos],
            kerberos: Some(KerberosFailure::NoTicket),
        }
    );
}

/// The line a directory holds for a key.
fn published(key: &PrivateKey) -> String {
    format!("{} host@directory", key.public_key().to_openssh().unwrap())
}

#[test]
fn a_key_the_directory_holds_opens_without_a_question_and_is_not_recorded() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut hop = hop(server.address);
    hop.directory_keys = vec![published(&new_key()), published(&server.host_key)];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", |question| match question {
        Question::Password { .. } => secret("open"),
        other => panic!("unexpected question: {other:?}"),
    });
    assert!(!home.own_known_hosts().exists());
}

#[test]
fn a_key_the_directory_does_not_hold_blocks_even_when_recorded() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut request = home.request(Vec::new());
    request.known_hosts.read = vec![home.own_known_hosts()];
    let mut hop = hop(server.address);
    hop.directory_keys = vec![published(&new_key())];
    request.route = vec![hop];
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let fingerprint = server
        .host_key
        .public_key()
        .fingerprint(HashAlg::Sha256)
        .to_string();
    assert_eq!(
        failure(client.end(no_question)),
        SshError::HostKeyNotInDirectory {
            server: server.address.to_string(),
            fingerprint,
        }
    );
    assert!(server.log().is_empty(), "{:?}", server.log());
}

#[test]
fn a_revoked_key_blocks_whatever_the_directory_holds() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let revoked = home.folder.path().join("revoked");
    fs::write(
        &revoked,
        format!(
            "@revoked * {}\n",
            server.host_key.public_key().to_openssh().unwrap()
        ),
    )
    .unwrap();
    let mut hop = hop(server.address);
    hop.directory_keys = vec![published(&server.host_key)];
    let mut request = home.request(vec![hop]);
    request.known_hosts.read = vec![revoked];
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let error = failure(client.end(no_question));
    assert!(
        matches!(error, SshError::HostKeyRevoked { .. }),
        "{error:?}"
    );
}

#[test]
fn the_server_is_asked_for_the_kind_of_key_the_directory_holds() {
    let rsa = PrivateKey::random(&mut rand::rng(), Algorithm::Rsa { hash: None }).unwrap();
    let server = Server::start_with_keys(Rules::password("open"), vec![new_key(), rsa.clone()]);
    let home = Home::new();
    let mut hop = hop(server.address);
    hop.directory_keys = vec![published(&rsa)];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", |question| match question {
        Question::Password { .. } => secret("open"),
        other => panic!("unexpected question: {other:?}"),
    });
}

#[test]
fn a_directory_holding_no_usable_key_leaves_the_user_to_judge() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut hop = hop(server.address);
    hop.directory_keys = vec!["not a key".to_owned()];
    let mut client = home.open(vec![hop]);
    client.expect("welcome", with_password("open"));
    assert!(matches!(client.questions[0], Question::HostKey { .. }));
}

/// Diagnoses a route, answering with `answer`, and gives the steps and the end.
fn diagnosed(
    request: SshRequest,
    mut answer: impl FnMut(&Question) -> Answer,
) -> (Vec<Step>, SessionEnd, Vec<Question>) {
    let mut client = Client::new(diagnose(request));
    let end = client.end(&mut answer);
    let steps = client
        .events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Progress(Progress::Step(step)) => Some(step.clone()),
            _ => None,
        })
        .collect();
    (steps, end, client.questions)
}

#[test]
fn a_diagnosis_tells_each_step_and_opens_no_shell() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let address = server.address.to_string();
    let (steps, end, _) = diagnosed(
        home.request(vec![hop(server.address)]),
        with_password("open"),
    );
    assert_eq!(end, SessionEnd::Exited(Some(0)));
    let names: Vec<&str> = steps.iter().map(Step::name).collect();
    assert_eq!(
        names,
        [
            "target", "resolved", "reached", "host-key", "offered", "trying", "opened",
        ],
        "{steps:?}"
    );
    assert!(steps.contains(&Step::Target {
        server: address.clone(),
        user: "alice".to_owned(),
        methods: Method::USUAL.to_vec(),
    }));
    assert!(matches!(
        &steps[3],
        Step::HostKey {
            source: KeySource::Recorded,
            ..
        }
    ));
    assert!(steps.contains(&Step::Offered {
        methods: vec!["password".to_owned()]
    }));
    assert!(
        server.log().iter().all(|line| !line.starts_with("pty")),
        "{:?}",
        server.log()
    );
}

#[test]
fn a_diagnosis_never_sends_a_kept_password() {
    let home = Home::new();
    let vault = vault(&home);
    let server = keeping(&home, &vault, "open", "open");
    let mut request = home.request(vec![hop(server.address)]);
    request.vault = Some(vault);
    // It asks, as a connection without a vault would.
    let (_, end, questions) = diagnosed(request, with_password("open"));
    assert_eq!(end, SessionEnd::Exited(Some(0)));
    assert!(
        matches!(questions[..], [Question::Password { .. }]),
        "{questions:?}"
    );
}

#[test]
fn a_diagnosis_shows_where_a_connection_stops() {
    let home = Home::new();
    // A name no computer answers to.
    let unknown = Hop::new("alice", "nowhere.invalid:22".parse().unwrap());
    let (steps, end, _) = diagnosed(home.request(vec![unknown]), no_question);
    assert!(matches!(
        failure(end),
        SshError::Unreachable { .. } | SshError::TimedOut { .. }
    ));
    assert_eq!(steps.last().map(Step::name), Some("target"));

    // A port nothing listens on.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (steps, end, _) = diagnosed(home.request(vec![hop(closed)]), no_question);
    assert!(matches!(failure(end), SshError::Unreachable { .. }));
    assert_eq!(steps.last().map(Step::name), Some("resolved"));

    // A password refused.
    let server = Server::start(Rules {
        one_password_only: true,
        ..Rules::password("open")
    });
    home.trust(&server);
    let (steps, end, _) =
        diagnosed(
            home.request(vec![hop(server.address)]),
            |question| match question {
                Question::Password { retry: false, .. } => secret("wrong"),
                _ => Answer::Skip,
            },
        );
    assert!(matches!(
        failure(end),
        SshError::AuthenticationFailed { .. }
    ));
    assert!(
        steps.contains(&Step::Refused {
            method: Method::Password
        }),
        "{steps:?}"
    );
}

#[test]
fn a_diagnosis_stops_at_a_changed_key_and_at_a_cut_jump() {
    // A key other than the one recorded: nothing is asked, nothing is offered.
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.request(Vec::new())
        .known_hosts
        .record("127.0.0.1", server.address.port(), new_key().public_key())
        .unwrap();
    let (steps, end, _) = diagnosed(home.request(vec![hop(server.address)]), no_question);
    assert!(matches!(failure(end), SshError::HostKeyChanged { .. }));
    assert_eq!(steps.last().map(Step::name), Some("reached"));

    // A jump host that opens, and cannot reach what follows it.
    let jump = Server::start(Rules::password("first"));
    home.trust(&jump);
    let route = vec![hop(jump.address), hop(closed_port())];
    let (steps, end, _) = diagnosed(home.request(route), with_password("first"));
    assert!(matches!(failure(end), SshError::Unreachable { .. }));
    let names: Vec<&str> = steps.iter().map(Step::name).collect();
    assert!(names.ends_with(&["opened", "target"]), "{names:?}");
}

#[test]
fn a_diagnosis_asks_about_an_unknown_host_key_as_a_session_does() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let (steps, end, questions) = diagnosed(
        home.request(vec![hop(server.address)]),
        with_password("open"),
    );
    assert_eq!(end, SessionEnd::Exited(Some(0)));
    assert!(matches!(questions[0], Question::HostKey { .. }));
    assert!(steps.iter().any(|step| matches!(
        step,
        Step::HostKey {
            source: KeySource::Accepted,
            ..
        }
    )));
}

#[test]
fn a_diagnosis_names_each_key_it_offers() {
    let key = new_key();
    let server = Server::start(Rules::public_key(&key));
    let home = Home::new();
    home.trust(&server);
    // The agent holds a key the server refuses; a file holds the right one.
    let (_agent, socket) = agent(&home, &new_key());
    let file = home.key_file("id", &key);
    let mut hop = hop(server.address);
    hop.agent = Some(socket);
    hop.identity_files = vec![file.clone()];
    let (steps, end, _) = diagnosed(home.request(vec![hop]), no_question);
    assert_eq!(end, SessionEnd::Exited(Some(0)));
    let offered: Vec<&KeyPlace> = steps
        .iter()
        .filter_map(|step| match step {
            Step::Key {
                fingerprint, place, ..
            } => {
                assert!(fingerprint.starts_with("SHA256:"), "{fingerprint}");
                Some(place)
            }
            _ => None,
        })
        .collect();
    assert_eq!(offered, [&KeyPlace::Agent, &KeyPlace::File(file)]);
}

#[test]
fn a_session_tells_no_steps() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let mut client = home.open(vec![hop(server.address)]);
    client.expect("welcome", with_password("open"));
    assert!(
        !client
            .events
            .iter()
            .any(|event| matches!(event, SessionEvent::Progress(Progress::Step(_))))
    );
}

const SUMMARY: &[u8] = b"sgkterm-summary=1\nkernel=Linux 6.1.0\ncpus=2\n";

fn answering(answer: &[u8]) -> Rules {
    Rules {
        answers_commands: Some(answer.to_vec()),
        ..Rules::password("open")
    }
}

/// A session on a server whose key is known, once its shell answers; with the
/// summary read on connecting or not.
fn connected(home: &Home, server: &Server, summary: bool, delay: Duration) -> Client {
    home.trust(server);
    let mut request = home.request(vec![hop(server.address)]);
    request.summary = summary;
    request.connect_timeout = delay;
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    client.expect("welcome", with_password("open"));
    client
}

/// What was run apart from the shell.
fn commands(server: &Server) -> Vec<String> {
    let log = server.log();
    log.into_iter()
        .filter_map(|line| line.strip_prefix("exec ").map(str::to_owned))
        .collect()
}

/// The shell still takes what is typed.
fn shell_answers(client: &mut Client) {
    client.type_line("flood 3");
    client.expect("...flooded", no_question);
}

#[test]
fn the_summary_is_read_on_connecting_when_asked_to() {
    let server = Server::start(answering(SUMMARY));
    let home = Home::new();
    let mut client = connected(&home, &server, true, Duration::from_secs(5));
    let (found, asked) = client.summary();
    let found = found.expect("a Linux machine");
    assert_eq!(
        (found.system.as_str(), found.cpus),
        ("Linux 6.1.0", Some(2))
    );
    assert!(!asked);
    // By the command, apart from the shell, once.
    assert_eq!(commands(&server), [sgkterm_core::summary::COMMAND]);
    assert!(
        !client.text().contains("sgkterm-summary"),
        "{:?}",
        client.text()
    );
    shell_answers(&mut client);
}

#[test]
fn nothing_is_run_unless_the_summary_is_asked_for() {
    let server = Server::start(answering(SUMMARY));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    shell_answers(&mut client);
    assert!(commands(&server).is_empty());
    // Asked for, it is read then, and again each time.
    for time in 1..=2 {
        client.session.summarize();
        let (found, asked) = client.summary();
        assert!(found.is_some() && asked);
        assert_eq!(commands(&server).len(), time);
    }
}

#[test]
fn a_server_refusing_the_command_leaves_the_session_as_it_was() {
    for rules in [
        Rules::password("open"),
        Rules {
            one_channel: true,
            ..answering(SUMMARY)
        },
        answering(b"This account only makes backups.\n"),
    ] {
        let server = Server::start(rules);
        let home = Home::new();
        let mut client = connected(&home, &server, true, Duration::from_secs(5));
        assert_eq!(client.summary(), (None, false));
        shell_answers(&mut client);
    }
}

#[test]
fn an_answer_without_end_is_cut_in_size_and_in_time() {
    let mut flood = SUMMARY.to_vec();
    flood.resize(200_000, b'x');
    let server = Server::start(answering(&flood));
    let home = Home::new();
    let mut client = connected(&home, &server, true, Duration::from_secs(5));
    let (found, _) = client.summary();
    assert_eq!(found.expect("what came first is read").cpus, Some(2));
    shell_answers(&mut client);

    // An answer that never ends is given up after the time allowed, and what
    // came whole by then is read.
    let server = Server::start(Rules {
        command_never_ends: true,
        ..answering(SUMMARY)
    });
    let home = Home::new();
    let mut client = connected(&home, &server, true, Duration::from_secs(2));
    let (found, _) = client.summary();
    assert_eq!(found.expect("a Linux machine").cpus, Some(2));
    shell_answers(&mut client);
}

#[test]
fn a_local_terminal_has_no_summary_to_give() {
    let session = sgkterm_core::session::spawn_local(
        &sgkterm_core::session::LocalShell::command("/bin/sh", ["-c", "sleep 1"]),
        TerminalSize::new(80, 24),
    )
    .unwrap();
    session.summarize();
    let mut client = Client::new(session);
    assert!(matches!(client.end(no_question), SessionEnd::Exited(_)));
    assert!(
        !client
            .events
            .iter()
            .any(|event| matches!(event, SessionEvent::Summary { .. }))
    );
}

fn serving(files: FileService) -> Rules {
    Rules {
        files: Some(files),
        ..Rules::password("open")
    }
}

/// How many times the file subsystem was asked for.
fn file_channels(server: &Server) -> usize {
    let log = server.log();
    log.iter().filter(|line| *line == "subsystem sftp").count()
}

/// Waits until the server was told `times` that a file channel is closed.
fn file_channels_closed(server: &Server, times: usize) {
    let closed = || {
        let log = server.log();
        log.iter()
            .filter(|line| *line == "file channel closed")
            .count()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while closed() < times {
        assert!(Instant::now() < deadline, "{:?}", server.log());
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(closed(), times);
}

fn listed(client: &mut Client, folder: &str) -> Result<Vec<(String, Kind)>, FilesError> {
    client.session.list_folder(folder.into());
    let (told, found) = client.folder();
    assert_eq!(told, folder.as_bytes());
    let listing = found?;
    Ok(listing
        .entries
        .iter()
        .map(|entry| (entry.shown(), entry.kind))
        .collect())
}

fn usual_folder() -> Vec<(String, Kind)> {
    vec![
        ("etc".to_owned(), Kind::Folder),
        ("notes".to_owned(), Kind::File),
    ]
}

#[test]
fn a_session_lists_the_folders_of_its_server_on_one_channel_of_their_own() {
    let server = Server::start(serving(FileService::Lists));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    shell_answers(&mut client);
    // Nothing is asked of the server before a folder is.
    assert_eq!(file_channels(&server), 0);

    client.session.list_folder(b".".to_vec());
    let (_, found) = client.folder();
    assert_eq!(found.unwrap().folder, b"/home/alice");
    assert_eq!(listed(&mut client, "/srv"), Ok(usual_folder()));
    assert_eq!(file_channels(&server), 1);
    shell_answers(&mut client);
}

#[test]
fn a_folder_that_may_not_be_read_leaves_the_files_open() {
    let server = Server::start(serving(FileService::Lists));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    assert_eq!(listed(&mut client, "/secret"), Err(FilesError::Denied));
    assert_eq!(listed(&mut client, "."), Ok(usual_folder()));
    assert_eq!(file_channels(&server), 1);
}

#[test]
fn a_server_offering_no_files_leaves_the_session_as_it_was() {
    for rules in [
        // No such subsystem.
        Rules::password("open"),
        // No second channel.
        Rules {
            one_channel: true,
            ..serving(FileService::Lists)
        },
    ] {
        let server = Server::start(rules);
        let home = Home::new();
        let mut client = connected(&home, &server, false, Duration::from_secs(5));
        assert_eq!(listed(&mut client, "."), Err(FilesError::Unavailable));
        shell_answers(&mut client);
    }
}

#[test]
fn a_file_channel_answering_badly_is_closed_then_opened_anew() {
    let server = Server::start(serving(FileService::Lists));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    let hollow = listed(&mut client, "/hollow");
    assert!(
        matches!(hollow, Err(FilesError::Unreadable(_))),
        "{hollow:?}"
    );
    file_channels_closed(&server, 1);
    assert_eq!(listed(&mut client, "."), Ok(usual_folder()));
    assert_eq!(file_channels(&server), 2);
    shell_answers(&mut client);
}

#[test]
fn a_listing_cut_short_closes_its_file_channel() {
    let server = Server::start(serving(FileService::Lists));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    client.session.list_folder(b"/endless".to_vec());
    let (_, found) = client.folder();
    let listing = found.unwrap();
    assert!(listing.cut);
    assert_eq!(listing.entries.len(), Bounds::default().entries);
    file_channels_closed(&server, 1);
    assert_eq!(listed(&mut client, "."), Ok(usual_folder()));
    assert_eq!(file_channels(&server), 2);
    shell_answers(&mut client);
}

#[test]
fn something_else_than_files_ends_the_file_channel_only() {
    let server = Server::start(serving(FileService::Garbage));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    let found = listed(&mut client, ".");
    assert!(
        matches!(found, Err(FilesError::Lost | FilesError::Unreadable(_))),
        "{found:?}"
    );
    file_channels_closed(&server, 1);
    shell_answers(&mut client);
}

#[test]
fn a_silent_file_subsystem_is_given_up_while_the_shell_goes_on() {
    for service in [FileService::Silent, FileService::Unanswered] {
        let server = Server::start(serving(service));
        let home = Home::new();
        let mut client = connected(&home, &server, false, Duration::from_secs(2));

        client.session.list_folder(b".".to_vec());
        shell_answers(&mut client);
        let (_, found) = client.folder();
        assert_eq!(found, Err(FilesError::Lost), "{service:?}");
        file_channels_closed(&server, 1);
        shell_answers(&mut client);
    }
}

#[test]
fn a_local_terminal_has_no_files_to_list() {
    let session = sgkterm_core::session::spawn_local(
        &sgkterm_core::session::LocalShell::command("/bin/sh", ["-c", "sleep 1"]),
        TerminalSize::new(80, 24),
    )
    .unwrap();
    session.list_folder(b".".to_vec());
    let mut client = Client::new(session);
    assert!(matches!(client.end(no_question), SessionEnd::Exited(_)));
    assert!(
        !client
            .events
            .iter()
            .any(|event| matches!(event, SessionEvent::Folder { .. }))
    );
}

fn mark() -> Marker {
    Arc::new(|_: &std::fs::File| Ok(()))
}

fn fetching(from: &str, home: &Home) -> Job {
    let name = from.rsplit('/').next().unwrap();
    Job::Fetch {
        from: from.into(),
        folder: home.folder.path().to_owned(),
        name: name.into(),
        replace: false,
        restart: false,
        resume: false,
    }
}

fn ask(client: &Client, id: u64, job: Job) {
    client.session.transfer(Order { id, job }, mark());
}

fn holding(files: &[(&str, usize)]) -> Rules {
    let rules = serving(FileService::Holds);
    for &(path, size) in files {
        let bytes = (0..size).map(|n| (n % 251) as u8).collect();
        rules.held.lock().unwrap().insert(path.into(), bytes);
    }
    rules
}

#[test]
fn a_session_fetches_and_sends_files_on_a_channel_of_their_own() {
    let rules = holding(&[("/box/hello", 100_000)]);
    let held = Arc::clone(&rules.held);
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    shell_answers(&mut client);
    assert_eq!(file_channels(&server), 0);

    ask(&client, 1, fetching("/box/hello", &home));
    assert_eq!(
        client.transfer(1),
        Ok(Arrived {
            changed: false,
            modified: Some(1_790_000_000)
        })
    );
    let fetched = std::fs::read(home.folder.path().join("hello")).unwrap();
    assert_eq!(fetched, held.lock().unwrap()[&b"/box/hello"[..]]);

    // A name borne already leaves the channel as it was.
    ask(&client, 2, fetching("/box/hello", &home));
    assert_eq!(
        client.transfer(2),
        Err(TransferError::Fetch(FetchError::Taken))
    );

    let send = Job::Send {
        from: home.folder.path().join("hello"),
        folder: b"/box".to_vec(),
        name: b"back".to_vec(),
        way: Way::New,
        restart: false,
        resume: false,
        expect: None,
    };
    ask(&client, 3, send);
    assert_eq!(
        client.transfer(3),
        Ok(Arrived {
            changed: false,
            modified: Some(1_790_000_000)
        })
    );
    assert_eq!(held.lock().unwrap()[&b"/box/back"[..]], fetched);
    assert_eq!(held.lock().unwrap().len(), 2, "no part is left");
    assert_eq!(file_channels(&server), 1);
    shell_answers(&mut client);
}

#[test]
fn a_session_tells_how_far_a_transfer_is_and_lists_meanwhile() {
    let rules = holding(&[("/box/gated", 10)]);
    let gate = rules.gate.clone();
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    ask(&client, 7, fetching("/box/gated", &home));
    client.session.list_folder(b"/box".to_vec());
    let (_, listed) = client.folder();
    assert!(listed.is_ok(), "{listed:?}");
    let ended = |event: &SessionEvent| {
        matches!(
            event,
            SessionEvent::Transfer {
                news: News::Ended(_),
                ..
            }
        )
    };
    assert!(
        !client.events.iter().any(ended),
        "listed after the transfer"
    );

    // Held, the transfer lasts long enough to say where it stands.
    let advanced = SessionEvent::Transfer {
        id: 7,
        news: News::Advanced { done: 0, total: 10 },
    };
    while !client.events.contains(&advanced) {
        client.next();
    }
    gate.open();
    assert!(client.transfer(7).is_ok());
}

#[test]
fn a_session_stops_the_transfer_asked_and_carries_the_next() {
    let server = Server::start(holding(&[("/box/slow", 10), ("/box/hello", 10)]));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    ask(&client, 1, fetching("/box/slow", &home));
    ask(&client, 2, fetching("/box/hello", &home));
    client.session.stop_transfer(1);
    assert_eq!(
        client.transfer(1),
        Err(TransferError::Fetch(FetchError::Stopped))
    );
    assert!(client.transfer(2).is_ok());
    assert!(!home.folder.path().join("slow").exists());
}

#[test]
fn a_server_offering_no_files_takes_and_gives_none() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let unavailable = FilesError::Unavailable;

    ask(&client, 1, fetching("/box/hello", &home));
    assert_eq!(
        client.transfer(1),
        Err(TransferError::Fetch(FetchError::Server(
            unavailable.clone()
        )))
    );
    let send = Job::Send {
        from: home.folder.path().join("nothing"),
        folder: b"/box".to_vec(),
        name: b"nothing".to_vec(),
        way: Way::New,
        restart: false,
        resume: false,
        expect: None,
    };
    ask(&client, 2, send);
    assert_eq!(
        client.transfer(2),
        Err(TransferError::Send(UploadError::Server(unavailable)))
    );
    shell_answers(&mut client);
}

#[test]
fn a_session_writes_over_a_file_of_its_server_once_chosen() {
    let rules = holding(&[("/box/long", 70_000)]);
    let held = Arc::clone(&rules.held);
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let local = home.folder.path().join("short");
    std::fs::write(&local, "mine").unwrap();
    let send = |way| Job::Send {
        from: local.clone(),
        folder: b"/box".to_vec(),
        name: b"long".to_vec(),
        way,
        restart: false,
        resume: false,
        expect: None,
    };

    ask(&client, 1, send(Way::New));
    let refused = client.transfer(1);
    assert!(
        matches!(
            refused,
            Err(TransferError::Send(UploadError::Taken(there))) if there.in_place
        ),
        "{refused:?}"
    );
    assert_eq!(held.lock().unwrap()[&b"/box/long"[..]].len(), 70_000);

    ask(&client, 2, send(Way::InPlace));
    assert_eq!(
        client.transfer(2),
        Ok(Arrived {
            changed: false,
            modified: Some(1_790_000_000)
        })
    );
    assert_eq!(held.lock().unwrap()[&b"/box/long"[..]], b"mine");
}

#[test]
fn a_transfer_stopped_may_be_asked_again_under_its_number() {
    let server = Server::start(holding(&[("/box/slow", 10)]));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    ask(&client, 1, fetching("/box/slow", &home));
    client.session.stop_transfer(1);
    assert_eq!(
        client.transfer(1),
        Err(TransferError::Fetch(FetchError::Stopped))
    );
    client.events.clear();
    ask(&client, 1, fetching("/box/slow", &home));
    assert_eq!(
        client.transfer(1),
        Ok(Arrived {
            changed: false,
            modified: Some(1_790_000_000)
        })
    );
}

/// Carries everything a queue asks, answering each question with `choose`.
fn drive(client: &mut Client, transfers: &mut Transfers) {
    loop {
        if let Some(order) = transfers.start() {
            client.session.transfer(order, mark());
        } else if transfers.asking() {
            panic!("a question nobody answers");
        } else if !transfers.busy() {
            return;
        }
        // The news of what runs, until it ends or the queue has more to ask.
        if let SessionEvent::Transfer { id, news } = client.next() {
            transfers.told(id, news);
        }
    }
}

/// What a transfer says once it is counted or over: how far it is may be told
/// any number of times before, as the machine allows.
fn settled(client: &mut Client) -> (u64, News) {
    loop {
        match client.next() {
            SessionEvent::Transfer {
                news: News::Advanced { .. },
                ..
            } => {}
            SessionEvent::Transfer { id, news } => return (id, news),
            _ => panic!("not a transfer"),
        }
    }
}

fn row_said(transfers: &Transfers) -> String {
    transfers
        .row(0, sgkterm_core::i18n::Language::English)
        .unwrap()
        .said
}

#[test]
fn a_session_walks_a_folder_of_its_server_and_makes_folders() {
    let server = Server::start(holding(&[
        ("/box/docs/a.txt", 10),
        ("/box/docs/sub/b.txt", 20),
        ("/box/docs/sub/c.txt", 30),
    ]));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));

    ask(
        &client,
        1,
        Job::CountRemote {
            from: b"/box/docs".to_vec(),
        },
    );
    let tree = client.counted(1).unwrap();
    assert_eq!(tree.folders, [b"sub".to_vec()]);
    assert_eq!((tree.files.len(), tree.bytes), (3, 60));

    let make = |parent: &str, name: &str| Job::MakeRemote {
        parent: parent.into(),
        name: name.into(),
    };
    ask(&client, 2, make("/box", "new"));
    assert_eq!(
        client.transfer(2),
        Ok(Arrived {
            changed: false,
            modified: None
        })
    );
    ask(&client, 3, make("/box", "new"));
    assert_eq!(
        client.transfer(3),
        Ok(Arrived {
            changed: false,
            modified: None
        })
    );
    ask(&client, 4, make("/box/docs", "a.txt"));
    assert_eq!(
        client.transfer(4),
        Err(TransferError::Folder(
            sgkterm_core::sftp::FolderError::NotAFolder
        ))
    );

    // This disk is walked and made to, without a channel of the server.
    let local = home.folder.path().join("tree");
    fs::create_dir_all(local.join("d")).unwrap();
    fs::write(local.join("d/x.txt"), "xyz").unwrap();
    ask(&client, 5, Job::CountDisk { from: local });
    let tree = client.counted(5).unwrap();
    assert_eq!((tree.folders.len(), tree.bytes), (1, 3));
    let job = Job::MakeDisk {
        parent: home.folder.path().to_owned(),
        name: "made".into(),
    };
    ask(&client, 6, job);
    assert_eq!(
        client.transfer(6),
        Ok(Arrived {
            changed: false,
            modified: None
        })
    );
    assert!(home.folder.path().join("made").is_dir());
    assert_eq!(file_channels(&server), 1);
}

#[test]
fn a_session_fetches_a_whole_folder_through_the_queue() {
    let server = Server::start(holding(&[
        ("/box/docs/a.txt", 10),
        ("/box/docs/sub/b.txt", 20),
        ("/box/docs/sub/c.txt", 300_000),
    ]));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/box/docs".to_vec(), home.folder.path().to_owned());
    // Counted first; nothing is copied until it is said.
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    assert!(transfers.asking());
    assert!(!home.folder.path().join("docs").exists());
    assert!(
        row_said(&transfers).contains("3 files"),
        "{}",
        row_said(&transfers)
    );

    transfers.answer(id, Choice::Start, false);
    drive(&mut client, &mut transfers);
    assert_eq!(row_said(&transfers), "Done: 3 files, 293 KB");
    let docs = home.folder.path().join("docs");
    assert_eq!(fs::read(docs.join("a.txt")).unwrap().len(), 10);
    assert_eq!(fs::read(docs.join("sub/b.txt")).unwrap().len(), 20);
    assert_eq!(fs::read(docs.join("sub/c.txt")).unwrap().len(), 300_000);
    // Fetched again, every file is in the way: each is asked about.
    transfers.clear();
    transfers.fetch_folder(b"/box/docs".to_vec(), home.folder.path().to_owned());
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    transfers.answer(id, Choice::Start, false);
    let order = transfers.start().unwrap();
    assert!(matches!(order.job, Job::MakeDisk { .. }));
}

#[test]
fn a_session_sends_a_whole_folder_through_the_queue() {
    let rules = holding(&[]);
    let held = Arc::clone(&rules.held);
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let local = home.folder.path().join("photos");
    fs::create_dir_all(local.join("d")).unwrap();
    fs::write(local.join("x.txt"), "xxx").unwrap();
    fs::write(local.join("d/y.txt"), "yy").unwrap();

    let mut transfers = Transfers::default();
    transfers.send_folder(local, b"/box");
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    transfers.answer(id, Choice::Start, false);
    drive(&mut client, &mut transfers);

    assert_eq!(row_said(&transfers), "Done: 2 files, 5 B");
    let held = held.lock().unwrap();
    assert_eq!(held[&b"/box/photos/x.txt"[..]], b"xxx");
    assert_eq!(held[&b"/box/photos/d/y.txt"[..]], b"yy");
    assert!(held.contains_key(&b"/box/photos/"[..]));
    assert!(held.contains_key(&b"/box/photos/d/"[..]));
}

#[test]
fn a_session_goes_on_with_a_part_a_fetching_left_once_chosen() {
    let server = Server::start(holding(&[("/box/big.bin", 200_000)]));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let whole: Vec<u8> = (0..200_000usize).map(|n| (n % 251) as u8).collect();
    // What an earlier fetching of this very file left: its start.
    let part = home
        .folder
        .path()
        .join("big.bin.200000-1790000000.sgkterm-part");
    fs::write(&part, &whole[..100_000]).unwrap();

    let mut transfers = Transfers::default();
    transfers.fetch(&[b"/box/big.bin".to_vec()], home.folder.path().to_owned());
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    // Asked, not gone on with unasked.
    assert!(transfers.asking());
    assert_eq!(fs::metadata(&part).unwrap().len(), 100_000);

    transfers.answer(id, Choice::Resume, false);
    drive(&mut client, &mut transfers);
    assert_eq!(row_said(&transfers), "Done");
    assert_eq!(fs::read(home.folder.path().join("big.bin")).unwrap(), whole);
    assert!(!part.exists());
}

#[test]
fn a_session_removes_a_file_and_a_whole_folder_once_asked() {
    let rules = holding(&[
        ("/box/keep.txt", 5),
        ("/box/docs/a.txt", 10),
        ("/box/docs/sub/b.txt", 20),
        ("/box/docs/sub/c.txt", 30),
    ]);
    let held = Arc::clone(&rules.held);
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let mut transfers = Transfers::default();

    // Nothing is removed until it is said.
    transfers.remove(b"/box/keep.txt".to_vec(), false);
    assert!(transfers.start().is_none());
    assert!(held.lock().unwrap().contains_key(&b"/box/keep.txt"[..]));
    transfers.answer(1, Choice::Delete, false);
    drive(&mut client, &mut transfers);
    assert_eq!(row_said(&transfers), "Deleted: 1 file");
    assert!(!held.lock().unwrap().contains_key(&b"/box/keep.txt"[..]));

    transfers.clear();
    transfers.remove(b"/box/docs".to_vec(), true);
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    assert!(transfers.asking());
    assert_eq!(held.lock().unwrap().len(), 3, "the folder is still whole");
    transfers.answer(id, Choice::Delete, false);
    drive(&mut client, &mut transfers);

    assert_eq!(row_said(&transfers), "Deleted: 3 files, 2 folders");
    let left: Vec<_> = held.lock().unwrap().keys().cloned().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_session_copies_a_file_and_a_folder_inside_its_server() {
    let rules = holding(&[
        ("/box/a.bin", 100_000),
        ("/box/dir/x.txt", 10),
        ("/box/dir/sub/y.txt", 20),
        ("/box/dest/keep.txt", 1),
    ]);
    let held = Arc::clone(&rules.held);
    let server = Server::start(rules);
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    let mut transfers = Transfers::default();

    transfers.copy_on_server(b"/box/a.bin".to_vec(), b"/box/dest", false);
    drive(&mut client, &mut transfers);
    assert_eq!(row_said(&transfers), "Done");
    {
        let held = held.lock().unwrap();
        assert_eq!(held[&b"/box/dest/a.bin"[..]], held[&b"/box/a.bin"[..]]);
        assert_eq!(held[&b"/box/dest/a.bin"[..]].len(), 100_000);
        // Nothing is left under a part name.
        assert!(held.keys().all(|key| !key.ends_with(b".sgkterm-part")));
    }

    // Copied again: the name is borne, and nothing is written over.
    transfers.clear();
    transfers.copy_on_server(b"/box/a.bin".to_vec(), b"/box/dest", false);
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    assert!(transfers.asking());
    transfers.answer(id, Choice::KeepBoth, false);
    drive(&mut client, &mut transfers);
    assert!(
        held.lock()
            .unwrap()
            .contains_key(&b"/box/dest/a (2).bin"[..])
    );

    transfers.clear();
    transfers.copy_on_server(b"/box/dir".to_vec(), b"/box/dest", true);
    let order = transfers.start().unwrap();
    client.session.transfer(order, mark());
    let (id, news) = settled(&mut client);
    transfers.told(id, news);
    transfers.answer(id, Choice::Start, false);
    drive(&mut client, &mut transfers);

    assert_eq!(row_said(&transfers), "Done: 2 files, 30 B");
    let held = held.lock().unwrap();
    assert_eq!(held[&b"/box/dest/dir/x.txt"[..]].len(), 10);
    assert_eq!(held[&b"/box/dest/dir/sub/y.txt"[..]].len(), 20);
    // The original is where it was.
    assert!(held.contains_key(&b"/box/dir/x.txt"[..]));
}

#[test]
fn the_opening_script_is_typed_in_order_once_the_shell_is_open() {
    let server = Server::start(answering(SUMMARY));
    let home = Home::new();
    home.trust(&server);
    let mut request = home.request(vec![hop(server.address)]);
    request.script = vec!["first".to_owned(), "second".to_owned()];
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    client.expect("welcome", with_password("open"));
    client.expect("got: second", no_question);
    let text = client.text();
    let first = text.find("got: first").expect("the first line");
    assert!(first < text.find("got: second").unwrap(), "{text:?}");
    // What the user types follows, and the shell is the user's.
    shell_answers(&mut client);
}

#[test]
fn without_a_script_nothing_is_typed() {
    let server = Server::start(answering(SUMMARY));
    let home = Home::new();
    let mut client = connected(&home, &server, false, Duration::from_secs(5));
    shell_answers(&mut client);
    assert!(!client.text().contains("got: "), "{:?}", client.text());
}

#[test]
fn a_command_is_run_apart_from_any_shell_and_its_output_comes_back() {
    let server = Server::start(answering(b"up 3 days\n"));
    let home = Home::new();
    home.trust(&server);
    let request = home.request(vec![hop(server.address)]);
    let mut client = Client::new(sgkterm_core::ssh::execute(request, "uptime".to_owned()));
    let end = client.end(with_password("open"));
    assert!(matches!(end, SessionEnd::Exited(_)), "{end:?}");
    assert!(client.text().contains("up 3 days"), "{:?}", client.text());
    assert_eq!(commands(&server), ["uptime"]);
}

#[test]
fn a_server_that_refuses_to_run_it_is_said_so() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let request = home.request(vec![hop(server.address)]);
    let mut client = Client::new(sgkterm_core::ssh::execute(request, "uptime".to_owned()));
    let end = client.end(with_password("open"));
    assert!(matches!(end, SessionEnd::Failed(_)), "{end:?}");
}

/// A SOCKS 5 proxy in memory, which forwards every connection to `to`
/// whatever name it is asked for, and notes the names it was asked for.
struct Proxy {
    address: SocketAddr,
    asked: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Proxy {
    /// `account` is the account and password it asks for, if it asks.
    fn start(to: SocketAddr, account: Option<(&'static str, &'static str)>) -> Self {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(mut client) = client else { return };
                let seen = seen.clone();
                thread::spawn(move || {
                    let mut greeting = [0; 2];
                    client.read_exact(&mut greeting).unwrap();
                    let mut methods = vec![0; usize::from(greeting[1])];
                    client.read_exact(&mut methods).unwrap();
                    match account {
                        None => client.write_all(&[5, 0]).unwrap(),
                        Some((user, password)) => {
                            assert!(methods.contains(&2));
                            client.write_all(&[5, 2]).unwrap();
                            let mut length = [0; 2];
                            client.read_exact(&mut length).unwrap();
                            let mut given = vec![0; usize::from(length[1])];
                            client.read_exact(&mut given).unwrap();
                            let mut plen = [0; 1];
                            client.read_exact(&mut plen).unwrap();
                            let mut word = vec![0; usize::from(plen[0])];
                            client.read_exact(&mut word).unwrap();
                            if given != user.as_bytes() || word != password.as_bytes() {
                                client.write_all(&[1, 1]).unwrap();
                                return;
                            }
                            client.write_all(&[1, 0]).unwrap();
                        }
                    }
                    let mut head = [0; 4];
                    client.read_exact(&mut head).unwrap();
                    let name = match head[3] {
                        1 => {
                            let mut ip = [0; 4];
                            client.read_exact(&mut ip).unwrap();
                            std::net::Ipv4Addr::from(ip).to_string()
                        }
                        3 => {
                            let mut length = [0; 1];
                            client.read_exact(&mut length).unwrap();
                            let mut name = vec![0; usize::from(length[0])];
                            client.read_exact(&mut name).unwrap();
                            String::from_utf8(name).unwrap()
                        }
                        other => panic!("address type {other}"),
                    };
                    let mut port = [0; 2];
                    client.read_exact(&mut port).unwrap();
                    seen.lock()
                        .unwrap()
                        .push(format!("{name}:{}", u16::from_be_bytes(port)));
                    let Ok(mut upstream) = std::net::TcpStream::connect(to) else {
                        client.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                        return;
                    };
                    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                    let (mut client_in, mut upstream_in) =
                        (client.try_clone().unwrap(), upstream.try_clone().unwrap());
                    thread::spawn(move || {
                        let _ = std::io::copy(&mut client_in, &mut upstream_in);
                    });
                    let _ = std::io::copy(&mut upstream, &mut client);
                });
            }
        });
        Self { address, asked }
    }
}

#[test]
fn a_session_goes_through_a_proxy_which_is_given_the_name_of_the_server() {
    let server = Server::start(Rules::password("open"));
    let proxy = Proxy::start(server.address, None);
    let home = Home::new();
    let mut hop = Hop::new(
        "alice",
        format!("localhost:{}", server.address.port())
            .parse()
            .unwrap(),
    );
    hop.host_key_alias = Some("test-server".to_owned());
    let mut request = home.request(vec![hop]);
    request.proxy = Some(format!("socks5://{}", proxy.address).parse().unwrap());
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    client.expect("welcome", with_password("open"));
    // The proxy was asked for the name, which was not resolved here.
    assert_eq!(
        *proxy.asked.lock().unwrap(),
        [format!("localhost:{}", server.address.port())]
    );
}

#[test]
fn the_password_of_a_proxy_is_asked_again_when_refused() {
    let server = Server::start(Rules::password("open"));
    let proxy = Proxy::start(server.address, Some(("bob", "right")));
    let home = Home::new();
    let mut hop = hop(server.address);
    hop.host_key_alias = Some("test-server".to_owned());
    let mut request = home.request(vec![hop]);
    request.proxy = Some(format!("socks5://bob@{}", proxy.address).parse().unwrap());
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let account = format!("bob@{} (proxy)", proxy.address);
    let mut tried = 0;
    client.expect("welcome", |question| match question {
        Question::HostKey { .. } => Answer::Accept,
        Question::Password {
            account: asked,
            retry,
            ..
        } if *asked == account => {
            tried += 1;
            assert_eq!(*retry, tried > 1);
            secret(if tried == 1 { "wrong" } else { "right" })
        }
        Question::Password { .. } => secret("open"),
        other => panic!("unexpected question: {other:?}"),
    });
    assert_eq!(tried, 2);
}

#[test]
fn a_proxy_that_refuses_the_server_ends_the_session_with_its_reason() {
    // Nothing listens where the proxy would forward.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let proxy = Proxy::start(closed, None);
    let home = Home::new();
    let mut request = home.request(vec![hop(closed)]);
    request.proxy = Some(format!("socks5://{}", proxy.address).parse().unwrap());
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let error = failure(client.end(no_question));
    assert!(
        matches!(&error, SshError::Unreachable { reason, .. } if reason.contains("refused")),
        "{error:?}"
    );
}

#[test]
fn the_variables_of_a_session_are_asked_of_the_server() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    let mut request = home.request(vec![hop(server.address)]);
    request.env = vec![("EDITOR".to_owned(), "vim -n".to_owned())];
    let mut client = Client::new(sgkterm_core::ssh::connect(
        request,
        TerminalSize::new(80, 24),
    ));
    client.expect("welcome", with_password("open"));
    assert!(
        server.log().contains(&"env EDITOR=vim -n".to_owned()),
        "{:?}",
        server.log()
    );
}

#[test]
fn the_password_of_a_folder_is_sent_when_the_server_has_none() {
    let server = Server::start(Rules::password("open"));
    let home = Home::new();
    home.trust(&server);
    let shared = SecretId::Inventory {
        place: "folder:3".to_owned(),
        account: "alice".to_owned(),
    };
    let mut vault = Vault::new(home.own_known_hosts().with_file_name("vault.toml"));
    let cost = Cost {
        memory_kib: 8,
        iterations: 1,
        lanes: 1,
    };
    vault
        .create(&Secret::from("master password"), cost)
        .unwrap();
    vault
        .remember(shared.clone(), &Secret::from("open"))
        .unwrap();
    let mut destination = hop(server.address);
    destination.shared = vec![shared];
    let mut request = home.request(vec![destination]);
    request.vault = Some(SharedVault::new(vault));
    let mut client = Client::new(sgkterm_core::ssh::connect(
        request,
        TerminalSize::new(80, 24),
    ));
    client.expect("welcome", no_question);
}
