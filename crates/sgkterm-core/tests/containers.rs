// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SSH sessions against the real OpenSSH servers of `tests/containers`.
//!
//! They need those servers: `tests/containers/test.sh` starts them and runs
//! these tests, ignored otherwise.

#![cfg(unix)]

mod support;

use std::{
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime},
};

use sgkterm_core::{
    ServerAddress,
    discovery::{self, Access, Directory, DirectoryError, DiscoveryRequest, Gap, Part},
    kerberos::{self, LoginError, TicketRequest},
    kerberos_config::{Configuration, Role, Store},
    password_prompt::{Asker, recognise},
    session::{Progress, SessionEnd, SessionEvent},
    sftp::{FilesError, Kind, Listing},
    ssh::{
        Answer, Delegation, Forward, Hop, KerberosFailure, KnownHosts, Method, Question, Secret,
        SshError, SshRequest, TunnelRequest, connect, tunnel,
    },
    terminal::{Terminal, TerminalSize},
    theme::Theme,
};
use support::{Client, no_question};

/// What `up.sh` wrote for clients of this machine.
struct Realm {
    state: PathBuf,
    scratch: tempfile::TempDir,
}

impl Realm {
    fn new() -> Self {
        let state = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/containers/.state");
        assert!(
            state.join("env").is_file(),
            "start the servers with tests/containers/up.sh"
        );
        Self {
            state,
            scratch: tempfile::tempdir().unwrap(),
        }
    }

    fn value(&self, name: &str) -> String {
        let environment = fs::read_to_string(self.state.join("env")).unwrap();
        environment
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("no {name} in the environment of the servers"))
            .to_owned()
    }

    fn key(&self, name: &str) -> PathBuf {
        self.state.join(name)
    }

    /// A published server, trusting only the keys `up.sh` collected.
    fn request(&self, route: Vec<Hop>) -> SshRequest {
        SshRequest {
            env: Vec::new(),
            route,
            known_hosts: KnownHosts {
                read: vec![self.state.join("known_hosts")],
                write: self.scratch.path().join("known_hosts"),
            },
            connect_timeout: Duration::from_secs(20),
            keepalive: Some(Duration::from_secs(30)),
            vault: None,
            ticket_cache: Some(self.cache("no-tickets")),
            kept_passwords: Default::default(),
            summary: false,
            script: Vec::new(),
            tmux_session: None,
            signal_commands: false,
            proxy: None,
        }
    }

    /// One of the ticket caches `up.sh` filled, or none for another name.
    fn cache(&self, name: &str) -> String {
        format!("FILE:{}", self.state.join(name).display())
    }

    /// A session opened with the tickets of a cache.
    fn open_holding(&self, cache: &str, route: Vec<Hop>) -> Client {
        let mut request = self.request(route);
        request.ticket_cache = Some(self.cache(cache));
        Client::new(connect(request, TerminalSize::new(80, 24)))
    }

    fn open(&self, route: Vec<Hop>) -> Client {
        Client::new(connect(self.request(route), TerminalSize::new(80, 24)))
    }
}

fn port(variable: &str, default: u16) -> u16 {
    env::var(variable).map_or(default, |port| port.parse().unwrap())
}

fn local(port: u16) -> Hop {
    let address: ServerAddress = format!("127.0.0.1:{port}").parse().unwrap();
    Hop::new("alice", address)
}

fn bastion() -> Hop {
    local(port("BASTION_PORT", 18022))
}

/// Runs a command in the shell, then leaves it. The marker is computed by the
/// server, so that the echo of the typed line does not satisfy it.
fn run(mut client: Client, command: &str, answer: impl FnMut(&Question) -> Answer) -> String {
    client.type_line(&format!("{command}; echo end-$((6 * 7)); exit 3"));
    client.expect("end-42", answer);
    assert_eq!(client.end(no_question), SessionEnd::Exited(Some(3)));
    client.text()
}

#[test]
#[ignore = "needs the test servers"]
fn opens_with_a_key_file() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_ed25519")];
    let output = run(
        realm.open(vec![hop]),
        "echo \"on $(uname -n)\"",
        no_question,
    );
    assert!(output.contains("on bastion.sgkterm.test"), "{output}");
}

#[test]
#[ignore = "needs the test servers"]
fn opens_with_an_encrypted_rsa_key() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_rsa")];
    let passphrase = realm.value("KEY_PASSPHRASE");
    run(realm.open(vec![hop]), "true", |question| {
        assert!(matches!(
            question,
            Question::Passphrase { retry: false, .. }
        ));
        Answer::Secret(Secret::from(passphrase.as_str()))
    });
}

/// An `ssh-agent` of this machine, stopped on drop.
struct Agent {
    process: Child,
    socket: PathBuf,
}

impl Agent {
    fn holding(folder: &Path, key: &Path) -> Self {
        let socket = folder.join("agent");
        let process = Command::new("ssh-agent")
            .arg("-D")
            .arg("-a")
            .arg(&socket)
            .stdout(Stdio::null())
            .spawn()
            .expect("cannot start ssh-agent");
        let agent = Self { process, socket };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !agent.socket.exists() {
            assert!(Instant::now() < deadline, "the agent did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let added = Command::new("ssh-add")
            .arg("-q")
            .arg(key)
            .env("SSH_AUTH_SOCK", &agent.socket)
            .status()
            .expect("cannot run ssh-add");
        assert!(added.success());
        agent
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
#[ignore = "needs the test servers"]
fn opens_with_the_openssh_agent_on_enterprise_linux_8_and_9() {
    let realm = Realm::new();
    let agent = Agent::holding(realm.scratch.path(), &realm.key("id_ed25519"));
    for (server, series) in [
        (port("EL8_PORT", 18025), "OpenSSH_8"),
        (port("EL9_PORT", 18023), "OpenSSH_9"),
    ] {
        let mut hop = local(server);
        hop.agent = Some(agent.socket.clone());
        let output = run(realm.open(vec![hop]), "ssh -V", no_question);
        assert!(output.contains(series), "{output}");
    }
}

#[test]
#[ignore = "needs the test servers"]
fn lends_the_agent_to_a_destination_that_asks_for_it_only() {
    let realm = Realm::new();
    let agent = Agent::holding(realm.scratch.path(), &realm.key("id_ed25519"));
    for server in [port("EL8_PORT", 18025), port("EL9_PORT", 18023)] {
        let listed = |lent: bool| {
            let mut hop = local(server);
            hop.agent = Some(agent.socket.clone());
            hop.forward_agent = lent;
            // The status tells apart no agent (2) from one holding keys (0).
            run(
                realm.open(vec![hop]),
                "ssh-add -l >/dev/null 2>&1; echo \"agent $?\"",
                no_question,
            )
        };
        let output = listed(true);
        assert!(output.contains("agent 0"), "{output}");
        let output = listed(false);
        assert!(output.contains("agent 2"), "{output}");
    }
}

#[test]
#[ignore = "needs the test servers"]
fn opens_with_a_password() {
    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    for method in [Method::Password, Method::KeyboardInteractive] {
        let mut hop = local(port("PASSWORD_PORT", 18024));
        hop.methods = vec![method];
        run(realm.open(vec![hop]), "true", |question| match question {
            Question::Password { .. } => Answer::Secret(Secret::from(password.as_str())),
            // PAM asks for the password as a question of its own.
            Question::Interactive { prompts, .. } => {
                assert_eq!((prompts.len(), prompts[0].echo), (1, false));
                Answer::Responses(vec![Secret::from(password.as_str())])
            }
            other => panic!("unexpected question: {other:?}"),
        });
    }
}

#[test]
#[ignore = "needs the test servers"]
fn opens_the_same_server_under_the_identity_chosen() {
    use sgkterm_core::inventory::{
        Catalog, Identity, Inventory, MethodGroup, NewServer, Organisation, ServerSettings,
    };
    use sgkterm_core::ssh::{Defaults, SshConfig, destination_as};

    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    let mut organisation = Organisation::default();
    for (name, user) in [("alice", "alice"), ("stranger", "mallory")] {
        organisation
            .add_identity(Identity {
                name: name.to_owned(),
                user: Some(user.to_owned()),
                methods: Some(vec![MethodGroup::Password]),
                ..Identity::default()
            })
            .unwrap();
    }
    organisation
        .add_server(NewServer {
            name: "pw".to_owned(),
            address: "127.0.0.1".to_owned(),
            settings: ServerSettings {
                port: Some(port("PASSWORD_PORT", 18024)),
                identity: Some("alice".to_owned()),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let home = realm.scratch.path().to_path_buf();
    let defaults = Defaults {
        user: "local".to_owned(),
        home: home.clone(),
        agent: None,
        config: SshConfig::load(&home.join(".ssh/config"), &home).unwrap(),
        delegation: Delegation::Never,
        directory: Inventory::default().keys(),
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), &organisation),
    };
    let answers = |question: &Question| match question {
        Question::Password { .. } => Answer::Secret(Secret::from(password.as_str())),
        // PAM asks for the password as a question of its own.
        Question::Interactive { .. } => Answer::Responses(vec![Secret::from(password.as_str())]),
        other => panic!("unexpected question: {other:?}"),
    };
    // The default identity opens it.
    let opening = destination_as("pw", "", "", None, &defaults).unwrap();
    assert_eq!(opening.route.last().unwrap().user, "alice");
    run(realm.open(opening.route), "true", answers);
    // Another account, chosen by hand, does not: it is the one sent.
    let opening = destination_as("pw", "", "", Some("stranger"), &defaults).unwrap();
    assert_eq!(opening.route.last().unwrap().user, "mallory");
    let mut client = realm.open(opening.route);
    let end = client.end(answers);
    assert!(
        matches!(
            end,
            SessionEnd::Failed(SshError::AuthenticationFailed { .. })
        ),
        "{end:?}"
    );
}

#[test]
#[ignore = "needs the test servers"]
fn refuses_a_wrong_password() {
    let realm = Realm::new();
    let mut hop = local(port("PASSWORD_PORT", 18024));
    hop.methods = vec![Method::Password];
    let mut client = realm.open(vec![hop]);
    let end = client.end(|_| Answer::Secret(Secret::from("wrong")));
    assert!(
        matches!(
            end,
            SessionEnd::Failed(SshError::AuthenticationFailed { .. })
        ),
        "{end:?}"
    );
}

/// What the shell of a server prepares before its files are read: a folder, a
/// file, a link, a name that is not UTF-8, and more names than one reply holds.
const PREPARE_FILES: &str = "rm -rf listed && mkdir -p listed/folder listed/many \
    && printf 'twelve bytes' >listed/notes && chmod 640 listed/notes \
    && ln -s notes listed/link && : >\"listed/$(printf 'caf\\351')\" \
    && (cd listed/many && seq 1 250 | xargs touch)";

fn list(client: &mut Client, folder: &str) -> Result<Listing, FilesError> {
    client.session.list_folder(folder.into());
    client.folder().1
}

#[test]
#[ignore = "needs the test servers"]
fn lists_the_folders_of_a_server_over_sftp() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_ed25519")];
    let mut client = realm.open(vec![hop]);
    client.type_line(&format!("{PREPARE_FILES}; echo made-$((6 * 7))"));
    client.expect("made-42", no_question);

    // A relative path starts from the folder of the account.
    let listing = list(&mut client, "listed").unwrap();
    assert_eq!(listing.folder, b"/home/alice/listed");
    let entries: Vec<_> = listing
        .entries
        .iter()
        .map(|entry| (entry.name.as_slice(), entry.kind))
        .collect();
    assert_eq!(
        entries,
        [
            (&b"folder"[..], Kind::Folder),
            (b"many", Kind::Folder),
            (b"caf\xe9", Kind::File),
            (b"link", Kind::Link),
            (b"notes", Kind::File),
        ]
    );
    let notes = &listing.entries[4];
    assert_eq!((notes.size, notes.permissions), (Some(12), Some(0o640)));
    assert!(notes.modified.is_some());
    assert!(!listing.cut);
    assert_eq!(listing.refused, 0);

    let many = list(&mut client, "listed/many").unwrap();
    assert_eq!((many.entries.len(), many.cut), (250, false));
    assert_eq!(list(&mut client, "/root"), Err(FilesError::Denied));
    assert_eq!(
        list(&mut client, "listed/nothing"),
        Err(FilesError::Missing)
    );
    // The same files, after those refusals, and the same shell.
    assert_eq!(list(&mut client, "listed"), Ok(listing));
    run(client, "true", no_question);
}

#[test]
#[ignore = "needs the test servers"]
fn a_server_allowing_one_channel_gives_no_files() {
    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    let answer = move |question: &Question| match question {
        Question::Password { .. } => Answer::Secret(Secret::from(password.as_str())),
        other => panic!("unexpected question: {other:?}"),
    };
    let mut hop = local(port("PASSWORD_PORT", 18024));
    hop.methods = vec![Method::Password];
    let mut client = realm.open(vec![hop]);
    client.type_line("echo ready-$((6 * 7))");
    client.expect("ready-42", answer);

    assert_eq!(list(&mut client, "."), Err(FilesError::Unavailable));
    run(client, "true", no_question);
}

#[test]
#[ignore = "needs the test servers"]
fn reaches_the_inner_server_through_the_bastion() {
    let realm = Realm::new();
    let mut jump = bastion();
    jump.identity_files = vec![realm.key("id_ed25519")];
    let mut inner = Hop::new("alice", "inner.sgkterm.test:2222".parse().unwrap());
    inner.identity_files = jump.identity_files.clone();
    let output = run(
        realm.open(vec![jump, inner]),
        "echo \"on $(uname -n)\"",
        no_question,
    );
    assert!(output.contains("on inner.sgkterm.test"), "{output}");
}

/// The inner server, behind the bastion, both opened with the same key.
fn through_the_bastion(realm: &Realm) -> Vec<Hop> {
    let mut jump = bastion();
    jump.identity_files = vec![realm.key("id_ed25519")];
    let mut inner = Hop::new("alice", "inner.sgkterm.test:2222".parse().unwrap());
    inner.identity_files = jump.identity_files.clone();
    vec![jump, inner]
}

/// Opens a tunnel and gives the port it listens on.
fn forwarding(realm: &Realm, route: Vec<Hop>, forward: Forward) -> (Client, u16) {
    let request = TunnelRequest::new(realm.request(route), forward);
    let mut client = Client::new(tunnel(request));
    let port = client.until(no_question, |step| match step {
        Progress::Listening { port } => Some(*port),
        _ => None,
    });
    (client, port)
}

/// A connection to a port of this computer.
fn connected(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    stream
}

/// The first bytes an SSH server writes.
fn greeting(stream: &mut TcpStream) -> String {
    let mut greeting = [0; 8];
    stream.read_exact(&mut greeting).unwrap();
    String::from_utf8_lossy(&greeting).into_owned()
}

fn local_to(host: &str, host_port: u16) -> Forward {
    Forward::Local {
        bind: None,
        port: 0,
        host: host.to_owned(),
        host_port,
    }
}

#[test]
#[ignore = "needs the test servers"]
fn a_local_tunnel_reaches_a_port_of_the_server_through_the_bastion() {
    let realm = Realm::new();
    let route = through_the_bastion(&realm);
    // Not by its loopback, which the checks of its health make `sshd` shun.
    let (_tunnel, port) = forwarding(&realm, route, local_to("inner.sgkterm.test", 2222));
    assert_eq!(greeting(&mut connected(port)), "SSH-2.0-");
}

#[test]
#[ignore = "needs the test servers"]
fn a_proxy_reaches_what_only_the_server_can() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_ed25519")];
    let (_tunnel, port) = forwarding(&realm, vec![hop], Forward::Dynamic { port: 0 });
    let mut stream = connected(port);
    stream.write_all(&[5, 1, 0]).unwrap();
    let mut answer = [0; 2];
    stream.read_exact(&mut answer).unwrap();
    // The name of the inner server only means something to the bastion.
    let name = b"inner.sgkterm.test";
    let mut request = vec![5, 1, 0, 3, name.len() as u8];
    request.extend(name);
    request.extend(2222u16.to_be_bytes());
    stream.write_all(&request).unwrap();
    let mut reply = [0; 10];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(reply[1], 0);
    assert_eq!(greeting(&mut stream), "SSH-2.0-");
}

#[test]
#[ignore = "needs the test servers"]
fn a_remote_tunnel_leads_the_server_back_here() {
    let realm = Realm::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let here = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = [0; 5];
        stream.read_exact(&mut line).unwrap();
        stream.write_all(&line).unwrap();
    });
    let back = Forward::Remote {
        bind: None,
        port: 0,
        host: "127.0.0.1".to_owned(),
        host_port: here,
    };
    let (_remote, listening) = forwarding(&realm, through_the_bastion(&realm), back);
    // The port the server listens on is reached by a second tunnel to it.
    let to_it = local_to("localhost", listening);
    let (_local, port) = forwarding(&realm, through_the_bastion(&realm), to_it);
    let mut stream = connected(port);
    stream.write_all(b"there").unwrap();
    let mut line = [0; 5];
    stream.read_exact(&mut line).unwrap();
    assert_eq!(&line, b"there");
}

#[test]
#[ignore = "needs the test servers"]
fn the_server_sees_the_size_of_the_terminal() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_ed25519")];
    let mut client = realm.open(vec![hop]);
    client.type_line("echo \"size $(stty size)\"");
    client.expect("size 24 80", no_question);
    client.session.resize(TerminalSize::new(101, 31));
    client.type_line("sleep 1; echo \"size $(stty size)\"");
    client.expect("size 31 101", no_question);
}

/// What SGKterm records must be readable by OpenSSH.
#[test]
#[ignore = "needs the test servers"]
fn a_recorded_key_is_understood_by_openssh() {
    let realm = Realm::new();
    let mut hop = bastion();
    hop.identity_files = vec![realm.key("id_ed25519")];
    let mut request = realm.request(vec![hop]);
    request.known_hosts.read.clear();
    let written = request.known_hosts.write.clone();
    let client = Client::new(connect(request, TerminalSize::new(80, 24)));
    run(client, "true", |question| {
        assert!(matches!(question, Question::HostKey { .. }));
        Answer::Accept
    });
    let name = format!("[127.0.0.1]:{}", port("BASTION_PORT", 18022));
    let found = Command::new("ssh-keygen")
        .arg("-F")
        .arg(name)
        .arg("-f")
        .arg(written)
        .output()
        .unwrap();
    assert!(found.status.success(), "ssh-keygen does not find the entry");
}

/// The same file serves OpenSSH and SGKterm.
#[test]
#[ignore = "needs the test servers"]
fn a_configuration_file_leads_through_the_bastion() {
    use sgkterm_core::ssh::{Defaults, SshConfig, route};

    let realm = Realm::new();
    let file = realm.scratch.path().join("config");
    let key = realm.key("id_ed25519");
    let known = realm.state.join("known_hosts");
    fs::write(
        &file,
        format!(
            "Host gate\n  HostName 127.0.0.1\n  Port {}\n\
             Host inner\n  HostName inner.sgkterm.test\n  Port 2222\n  ProxyJump gate\n\
             Host *\n  User alice\n  IdentitiesOnly yes\n  IdentityFile \"{}\"\n\
             UserKnownHostsFile \"{}\"\n  GlobalKnownHostsFile none\n",
            port("BASTION_PORT", 18022),
            key.display(),
            known.display(),
        ),
    )
    .unwrap();
    let defaults = Defaults {
        user: "nobody".to_owned(),
        home: realm.scratch.path().to_path_buf(),
        agent: None,
        config: SshConfig::load(&file, realm.scratch.path()).unwrap(),
        delegation: Delegation::Never,
        directory: Default::default(),
        directory_user: None,
        catalog: Default::default(),
    };
    let mut request = realm.request(route("inner", "", "", &defaults).unwrap());
    // Only the files named by the configuration.
    request.known_hosts.read.clear();
    let client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let output = run(client, "echo \"on $(uname -n)\"", no_question);
    assert!(output.contains("on inner.sgkterm.test"), "{output}");
}

/// The account, the key and the jump host a folder gives lead to the inner
/// server.
#[test]
#[ignore = "needs the test servers"]
fn the_settings_of_a_folder_lead_through_the_bastion() {
    use sgkterm_core::{
        inventory::{
            Catalog, FolderId, Inventory, Jump, NewServer, Organisation, ServerId, ServerSettings,
        },
        ssh::{Defaults, route},
    };

    let realm = Realm::new();
    let mut organisation = Organisation::default();
    let folder = organisation.add_folder(FolderId::ROOT, "Inside").unwrap();
    let gate = organisation
        .add_server(NewServer {
            name: "gate".to_owned(),
            address: "127.0.0.1".to_owned(),
            folder,
            settings: ServerSettings {
                port: Some(port("BASTION_PORT", 18022)),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    organisation
        .add_server(NewServer {
            name: "inner".to_owned(),
            address: "inner.sgkterm.test".to_owned(),
            folder,
            settings: ServerSettings {
                port: Some(2222),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    organisation
        .set_folder_settings(
            folder,
            ServerSettings {
                user: Some("alice".to_owned()),
                key_file: Some(realm.key("id_ed25519").display().to_string()),
                jumps: Some(vec![Jump::Server {
                    server: ServerId::Manual(gate),
                    user: None,
                    port: None,
                }]),
                ..ServerSettings::default()
            },
        )
        .unwrap();
    let defaults = Defaults {
        user: "nobody".to_owned(),
        home: realm.scratch.path().to_path_buf(),
        agent: None,
        config: Default::default(),
        delegation: Delegation::Never,
        directory: Default::default(),
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), &organisation),
    };
    let request = realm.request(route("inner", "", "", &defaults).unwrap());
    let client = Client::new(connect(request, TerminalSize::new(80, 24)));
    let output = run(client, "echo \"on $(uname -n) as $(whoami)\"", no_question);
    assert!(
        output.contains("on inner.sgkterm.test as alice"),
        "{output}"
    );
}

/// PAM asks for the password as a question of its own: the vault must serve it.
#[test]
#[ignore = "needs the test servers"]
fn a_kept_password_opens_the_password_server() {
    use sgkterm_core::vault::{Cost, SecretId, SharedVault, Vault};

    let realm = Realm::new();
    let address = port("PASSWORD_PORT", 18024);
    let vault = SharedVault::new(Vault::new(realm.scratch.path().join("vault.toml")));
    let cost = Cost {
        memory_kib: 32,
        iterations: 1,
        lanes: 1,
    };
    vault
        .with(|vault| {
            vault.create(&Secret::from("master password"), cost)?;
            let account = SecretId::Password(format!("alice@127.0.0.1:{address}"));
            vault.remember(account, &Secret::from(realm.value("SSH_PASSWORD").as_str()))
        })
        .unwrap();
    let mut request = realm.request(vec![local(address)]);
    request.vault = Some(vault);
    let client = Client::new(connect(request, TerminalSize::new(80, 24)));
    run(client, "true", no_question);
}

#[test]
#[ignore = "needs the test servers"]
fn the_summary_of_debian_and_enterprise_linux_servers_is_read_apart_from_the_shell() {
    let realm = Realm::new();
    for (address, system) in [
        (port("BASTION_PORT", 18022), "Debian"),
        (port("EL9_PORT", 18023), "AlmaLinux 9"),
        (port("EL8_PORT", 18025), "AlmaLinux 8"),
    ] {
        let mut hop = local(address);
        hop.identity_files = vec![realm.key("id_ed25519")];
        let mut request = realm.request(vec![hop]);
        request.summary = true;
        let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
        let (found, asked) = client.summary();
        let found = found.unwrap_or_else(|| panic!("no summary of {system}"));
        assert!(!asked);
        assert!(found.system.contains(system), "{found:?}");
        assert!(
            found.uptime.is_some() && found.load.is_some() && found.cpus.is_some(),
            "{found:?}"
        );
        assert!(found.memory.is_some() && found.disk.is_some(), "{found:?}");
        // Asked again, while the shell goes on.
        client.session.summarize();
        let (again, asked) = client.summary();
        assert!(asked);
        assert_eq!(again.map(|summary| summary.system), Some(found.system));
        let output = run(client, "true", no_question);
        assert!(!output.contains("sgkterm-summary"), "{output}");
    }
}

/// The password server allows one session per connection.
#[test]
#[ignore = "needs the test servers"]
fn a_server_limited_to_one_session_keeps_its_shell_without_a_summary() {
    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    let mut hop = local(port("PASSWORD_PORT", 18024));
    hop.methods = vec![Method::Password];
    let mut request = realm.request(vec![hop]);
    request.summary = true;
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    client.expect("$", |question| match question {
        Question::Password { .. } => Answer::Secret(Secret::from(password.as_str())),
        other => panic!("unexpected question: {other:?}"),
    });
    assert_eq!(client.summary(), (None, false));
    run(client, "true", no_question);
}

/// A server reached by the name the realm knows it by, opened by Kerberos only.
fn kerberos(name: &str, port: u16) -> Hop {
    let address: ServerAddress = format!("{name}:{port}").parse().unwrap();
    let mut hop = Hop::new("alice", address);
    hop.methods = vec![Method::Kerberos];
    hop
}

fn kerberos_bastion() -> Hop {
    kerberos("localhost", port("BASTION_PORT", 18022))
}

fn kerberos_el9() -> Hop {
    kerberos("localhost", port("EL9_PORT", 18023))
}

#[test]
#[ignore = "needs the test servers"]
fn a_ticket_opens_openssh_8_9_and_10_without_a_question() {
    let realm = Realm::new();
    for (hop, series) in [
        (kerberos("localhost", port("EL8_PORT", 18025)), "OpenSSH_8"),
        (kerberos_el9(), "OpenSSH_9"),
        (kerberos_bastion(), "OpenSSH_10"),
    ] {
        let client = realm.open_holding("alice.ccache", vec![hop]);
        let output = run(client, "ssh -V", no_question);
        assert!(output.contains(series), "{output}");
    }
}

#[test]
#[ignore = "needs the test servers"]
fn a_ticket_reaches_the_inner_server_through_the_bastion() {
    let realm = Realm::new();
    let route = vec![kerberos_bastion(), kerberos("inner.sgkterm.test", 2222)];
    let client = realm.open_holding("alice.ccache", route);
    let output = run(client, "echo \"on $(uname -n)\"", no_question);
    assert!(output.contains("on inner.sgkterm.test"), "{output}");
}

#[test]
#[ignore = "needs the test servers"]
fn the_ticket_is_delegated_only_where_asked() {
    let realm = Realm::new();
    // The realm marks one name as safe for delegation: that of the bastion,
    // which this computer reaches through the bastion itself.
    let named = || kerberos("bastion.sgkterm.test", 2222);
    for (before, mut hop, delegation, delegated) in [
        (Some(kerberos_bastion()), named(), Delegation::Never, false),
        (
            Some(kerberos_bastion()),
            named(),
            Delegation::IfTrusted,
            true,
        ),
        (None, kerberos_el9(), Delegation::IfTrusted, false),
        (None, kerberos_el9(), Delegation::Always, true),
    ] {
        hop.delegation = delegation;
        let place = format!("{} {delegation:?}", hop.address);
        let route = before.into_iter().chain([hop]).collect();
        let client = realm.open_holding("alice.ccache", route);
        // The answer is assembled by the server: the echo of the line differs.
        let output = run(
            client,
            "if klist -s; then echo ticket-$((1+1)); else echo none-$((1+1)); fi",
            no_question,
        );
        let expected = if delegated { "ticket-2" } else { "none-2" };
        assert!(output.contains(expected), "{place}: {output}");
    }
}

#[test]
#[ignore = "needs the test servers"]
fn a_refusal_says_why_kerberos_failed() {
    let realm = Realm::new();
    let unknown = kerberos("127.0.0.1", port("BASTION_PORT", 18022));
    for (cache, hop, expected) in [
        ("no-tickets", kerberos_bastion(), KerberosFailure::NoTicket),
        (
            "expired.ccache",
            kerberos_bastion(),
            KerberosFailure::Expired,
        ),
        // A valid ticket of someone who may not open this account.
        ("bob.ccache", kerberos_bastion(), KerberosFailure::Refused),
        (
            "alice.ccache",
            unknown,
            KerberosFailure::UnknownService {
                service: "host@127.0.0.1".to_owned(),
            },
        ),
    ] {
        let server = hop.address.to_string();
        let mut client = realm.open_holding(cache, vec![hop]);
        assert_eq!(
            client.end(no_question),
            SessionEnd::Failed(SshError::AuthenticationFailed {
                server,
                tried: vec![Method::Kerberos],
                kerberos: Some(expected),
            }),
        );
    }
}

#[test]
#[ignore = "needs the test servers"]
fn an_expired_ticket_is_reported_before_the_next_method() {
    let realm = Realm::new();
    let mut hop = kerberos_bastion();
    hop.methods = vec![Method::Kerberos, Method::PublicKey];
    hop.identity_files = vec![realm.key("id_ed25519")];
    let server = hop.address.to_string();
    let mut client = realm.open_holding("expired.ccache", vec![hop]);
    client.type_line("exit");
    assert_eq!(client.end(no_question), SessionEnd::Exited(Some(0)));
    let reported = SessionEvent::Progress(Progress::KerberosFailed {
        server,
        failure: KerberosFailure::Expired,
    });
    assert!(client.events.contains(&reported), "{:?}", client.events);
}

/// A request for the ticket of alice, kept in a scratch cache.
fn sign_in(realm: &Realm) -> TicketRequest {
    TicketRequest {
        principal: "alice@SGKTERM.TEST".to_owned(),
        password: Secret::from(realm.value("ALICE_PASSWORD").as_str()),
        code: None,
        cache: Some(format!(
            "FILE:{}",
            realm.scratch.path().join("obtained").display()
        )),
        authority: None,
    }
}

#[test]
#[ignore = "needs the test servers"]
fn a_ticket_obtained_by_sgkterm_serves_its_sessions_and_the_ssh_of_the_system() {
    let realm = Realm::new();
    let request = sign_in(&realm);
    let obtained = kerberos::obtain(&request).unwrap();
    assert_eq!(obtained.principal, "alice@SGKTERM.TEST");
    let ticket = obtained.ticket.unwrap();
    assert!(ticket.is_valid(SystemTime::now()));
    // The realm lets alice renew for seven days.
    assert!(ticket.renewable_until.unwrap() > ticket.ends);

    let mut session = realm.request(vec![kerberos_bastion()]);
    session.ticket_cache.clone_from(&request.cache);
    let client = Client::new(connect(session, TerminalSize::new(80, 24)));
    run(client, "true", no_question);

    let status = Command::new("ssh")
        .args(["-F", "/dev/null", "-o", "BatchMode=yes"])
        .args(["-o", "PreferredAuthentications=gssapi-with-mic"])
        .args(["-o", "GSSAPIAuthentication=yes"])
        .arg("-o")
        .arg(format!(
            "UserKnownHostsFile=\"{}\"",
            realm.key("known_hosts").display()
        ))
        .arg("-p")
        .arg(port("BASTION_PORT", 18022).to_string())
        .args(["alice@localhost", "true"])
        .env("KRB5CCNAME", request.cache.unwrap())
        .status()
        .expect("cannot run ssh");
    assert!(status.success(), "{status}");
}

#[test]
#[ignore = "needs the test servers"]
fn a_ticket_is_renewed_without_the_password() {
    let realm = Realm::new();
    let request = sign_in(&realm);
    let first = kerberos::obtain(&request).unwrap().ticket.unwrap();
    // Times are counted in seconds.
    std::thread::sleep(Duration::from_millis(1100));
    let renewed = kerberos::renew(request.cache.as_deref().unwrap()).unwrap();
    assert!(renewed.ticket.unwrap().ends > first.ends);
}

#[test]
#[ignore = "needs the test servers"]
fn a_refused_sign_in_says_why() {
    let realm = Realm::new();
    let wrong = TicketRequest {
        password: Secret::from("not this one"),
        ..sign_in(&realm)
    };
    assert_eq!(kerberos::obtain(&wrong), Err(LoginError::WrongPassword));
    let unknown = TicketRequest {
        principal: "nobody@SGKTERM.TEST".to_owned(),
        ..sign_in(&realm)
    };
    assert_eq!(kerberos::obtain(&unknown), Err(LoginError::UnknownAccount));
    let expired = format!("FILE:{}", realm.key("expired.ccache").display());
    assert!(kerberos::renew(&expired).is_err());
}

/// The environment of the child holding the folder of SGKterm.
const OWN: &str = "SGKTERM_TEST_FOLDER";

/// The realm asks alice for no code: only the tunnel that would protect one is
/// checked, codes being tried against FreeIPA. Kerberos is given nothing but
/// what SGKterm holds.
#[test]
#[ignore = "needs the test servers"]
fn the_configuration_of_sgkterm_alone_protects_a_code() {
    let name = "the_configuration_of_sgkterm_alone_protects_a_code";
    let realm = Realm::new();
    let Ok(folder) = std::env::var(OWN) else {
        // A child, whose environment lists that file and no other.
        let folder = realm.scratch.path();
        let produced = Store::new(folder).produced();
        // On macOS the first file says where the plugins are.
        let plugins = std::env::var("KRB5_CONFIG")
            .ok()
            .and_then(|list| list.split(':').next().map(str::to_owned))
            .filter(|file| file.ends_with("plugins.conf"));
        let list = plugins
            .map(|file| format!("{file}:{}", produced.display()))
            .unwrap_or_else(|| produced.display().to_string());
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--ignored"])
            .env(OWN, folder)
            .env("KRB5_CONFIG", list)
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        return;
    };
    let store = Store::new(Path::new(&folder));
    let armoured = TicketRequest {
        // The account alone: the realm is that of the configuration.
        principal: "alice".to_owned(),
        code: Some(Secret::from("123456")),
        ..sign_in(&realm)
    };
    let mut written = Configuration {
        text: format!(
            "[libdefaults]\n    default_realm = SGKTERM.TEST\n    dns_lookup_kdc = false\n    \
             rdns = false\n[realms]\n    SGKTERM.TEST = {{\n        kdc = 127.0.0.1:{}\n        \
             pkinit_anchors = @cert:root\n    }}\n",
            port("KDC_PORT", 18088)
        ),
        certificates: Vec::new(),
    };
    let read = |file: &str| fs::read(realm.key(file)).unwrap();
    written
        .add("root", Role::Anchor, &read("ca.pem"), "")
        .unwrap();
    store.save(&written).unwrap();
    // Read again at once, without starting anew. The KDC sends the authority
    // between, which is also given by its marker.
    written
        .add("between", Role::Intermediate, &read("intermediate.pem"), "")
        .unwrap();
    written.text = written.text.replace(
        "pkinit_anchors = @cert:root\n",
        "pkinit_anchors = @cert:root\n        pkinit_pool = @cert:between\n",
    );
    store.save(&written).unwrap();
    let obtained = kerberos::obtain(&armoured).unwrap();
    assert_eq!(obtained.principal, "alice@SGKTERM.TEST");
    // Without the authority of the realm, nothing protects the code.
    written.text = written.text.replace("pkinit_anchors", "# pkinit_anchors");
    store.save(&written).unwrap();
    let refusal = kerberos::obtain(&armoured);
    assert!(
        matches!(refusal, Err(LoginError::NoArmor(_))),
        "{refusal:?}"
    );
}

#[test]
#[ignore = "needs the test servers"]
fn the_authority_of_the_realm_is_read_in_the_directory() {
    let realm = Realm::new();
    let request = DiscoveryRequest {
        principal: "alice@SGKTERM.TEST".to_owned(),
        realm: None,
        directory: Some(format!("localhost:{}", port("LDAP_PORT", 18390))),
        cache: Some(realm.cache("alice.ccache")),
        kind: None,
        windows: false,
    };
    let found = discovery::authorities(&request).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    let mut configuration = Configuration::default();
    configuration
        .add("ipa", Role::Anchor, &found[0], "")
        .unwrap();
}

/// The test directory, reached as `localhost`, the name its ticket is for.
fn directory() -> Directory {
    Directory {
        port: port("LDAP_PORT", 18390),
        ..Directory::new("localhost")
    }
}

#[test]
#[ignore = "needs the test servers"]
fn a_discovery_finds_the_servers_the_rules_allow_with_their_keys() {
    let realm = Realm::new();
    let cache = realm.cache("alice.ccache");
    let records = discovery::read(&directory(), "alice@SGKTERM.TEST", Some(&cache)).unwrap();
    let found = discovery::evaluate(&records);
    assert!(found.is_complete(), "{:?}", found.gaps);
    let servers: Vec<_> = found.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(servers, ["inner.sgkterm.test", "localhost"]);
    for server in &found.servers {
        assert_eq!(server.access, Access::Verified);
        assert_eq!(server.groups, ["web"]);
        assert!(
            server.keys[0].starts_with("ssh-ed25519 "),
            "{:?}",
            server.keys
        );
    }
}

/// Servers of the directory are filed as they arrive, and a manual server
/// naming one of them is merged into it.
#[test]
#[ignore = "needs the test servers"]
fn the_servers_of_the_directory_are_filed_and_merged() {
    use sgkterm_core::inventory::{
        Criterion, FolderId, Inventory, NewServer, Organisation, ServerId, ServerSettings,
    };

    let realm = Realm::new();
    let cache = realm.cache("alice.ccache");
    let records = discovery::read(&directory(), "alice@SGKTERM.TEST", Some(&cache)).unwrap();
    let found = discovery::evaluate(&records);

    let mut organisation = Organisation::default();
    let web = organisation.add_folder(FolderId::ROOT, "Web").unwrap();
    let own = organisation.add_folder(FolderId::ROOT, "Own").unwrap();
    organisation
        .add_rule(Criterion::Group("web".to_owned()), web)
        .unwrap();
    let mut inventory = Inventory::default();
    let changes = inventory.apply("SGKTERM.TEST", &found, std::time::SystemTime::now());
    organisation.file_arrivals(&inventory, &changes.added);
    let inner = ServerId::Discovered("inner.sgkterm.test".to_owned());
    assert_eq!(organisation.folder_of(&inner), web);

    let manual = organisation
        .add_server(NewServer {
            name: "mine".to_owned(),
            address: "inner".to_owned(),
            folder: own,
            tags: vec!["kept".to_owned()],
            settings: ServerSettings {
                port: Some(2222),
                ..ServerSettings::default()
            },
            ..NewServer::default()
        })
        .unwrap();
    let duplicates = organisation.duplicates(&inventory, |_| None);
    assert_eq!(duplicates.len(), 1, "{duplicates:?}");
    organisation
        .merge(manual, &duplicates[0].discovered)
        .unwrap();
    let note = organisation.note("inner.sgkterm.test").unwrap();
    assert_eq!(note.folder, own);
    assert_eq!(note.tags, ["kept"]);
    assert_eq!(note.aliases, ["mine"]);
    assert_eq!(note.settings.port, Some(2222));
}

#[test]
#[ignore = "needs the test servers"]
fn a_directory_that_cuts_its_answers_short_gives_an_incomplete_discovery() {
    let realm = Realm::new();
    // The directory gives bob two entries at most.
    let cache = realm.cache("bob.ccache");
    let records = discovery::read(&directory(), "bob@SGKTERM.TEST", Some(&cache)).unwrap();
    let found = discovery::evaluate(&records);
    assert!(!found.is_complete());
    assert!(
        found.gaps.contains(&Gap::Cut(Part::Hosts)),
        "{:?}",
        found.gaps
    );
}

#[test]
#[ignore = "needs the test servers"]
fn a_directory_refuses_whoever_holds_no_ticket() {
    let realm = Realm::new();
    let cache = realm.cache("no-tickets");
    let refused = discovery::read(&directory(), "alice@SGKTERM.TEST", Some(&cache));
    assert!(
        matches!(refused, Err(DirectoryError::Refused { .. })),
        "{refused:?}"
    );
    let absent = Directory {
        port: 1,
        ..directory()
    };
    let unreachable = discovery::read(&absent, "alice@SGKTERM.TEST", Some(&cache));
    assert!(
        matches!(unreachable, Err(DirectoryError::Unreachable { .. })),
        "{unreachable:?}"
    );
}

#[test]
#[ignore = "needs the test servers"]
fn a_discovery_follows_the_realm_of_the_account_to_the_chosen_directory() {
    let realm = Realm::new();
    let request = discovery::DiscoveryRequest {
        principal: "alice@SGKTERM.TEST".to_owned(),
        realm: None,
        directory: Some(format!("localhost:{}", port("LDAP_PORT", 18390))),
        cache: Some(realm.cache("alice.ccache")),
        kind: None,
        windows: false,
    };
    let (found_realm, found) = discovery::discover(&request).unwrap();
    assert_eq!(found_realm, "SGKTERM.TEST");
    assert_eq!(found.servers.len(), 2);
}

#[test]
#[ignore = "needs the test servers"]
fn discovered_servers_open_with_the_keys_of_the_directory_alone() {
    let realm = Realm::new();
    let cache = realm.cache("alice.ccache");
    let records = discovery::read(&directory(), "alice@SGKTERM.TEST", Some(&cache)).unwrap();
    let found = discovery::evaluate(&records);
    let keys = |name: &str| {
        let server = found.servers.iter().find(|server| server.name == name);
        server.unwrap().keys.clone()
    };
    let mut bastion = kerberos_bastion();
    bastion.directory_keys = keys("localhost");
    let mut inner = kerberos("inner.sgkterm.test", 2222);
    inner.directory_keys = keys("inner.sgkterm.test");

    let open = |route: Vec<Hop>| {
        let mut request = realm.request(route);
        request.ticket_cache = Some(cache.clone());
        // No known hosts file at all: the directory is the only witness.
        request.known_hosts.read.clear();
        Client::new(connect(request, TerminalSize::new(80, 24)))
    };
    run(
        open(vec![bastion.clone(), inner.clone()]),
        "true",
        no_question,
    );

    // The key of another server of the directory will not do.
    inner.directory_keys = bastion.directory_keys.clone();
    let mut refused = open(vec![bastion, inner]);
    let end = refused.end(no_question);
    assert!(
        matches!(
            end,
            SessionEnd::Failed(SshError::HostKeyNotInDirectory { .. })
        ),
        "{end:?}"
    );
    assert!(!realm.scratch.path().join("known_hosts").exists());
}

/// The line SGKterm types to resume in `tmux`, for a server of this name.
fn tmux_line(name: &str) -> String {
    format!(
        "command -v tmux >/dev/null 2>&1 && exec tmux new-session -A -s 'sgkterm-{name}' \
         || echo 'SGKterm: tmux is not installed on this server.'"
    )
}

fn keyed(port: u16, realm: &Realm) -> Hop {
    let mut hop = local(port);
    hop.identity_files = vec![realm.key("id_ed25519")];
    hop
}

fn scripted(realm: &Realm, hop: Hop, script: Vec<String>) -> Client {
    let mut request = realm.request(vec![hop]);
    request.script = script;
    Client::new(connect(request, TerminalSize::new(80, 24)))
}

#[test]
#[ignore = "needs the test servers"]
fn the_lines_of_opening_run_in_order_in_the_shell() {
    let realm = Realm::new();
    let client = scripted(
        &realm,
        keyed(port("BASTION_PORT", 18022), &realm),
        vec!["a=$((20 + 1))".into(), "echo opened-$((a * 2))".into()],
    );
    let output = run(client, "true", no_question);
    assert!(output.contains("opened-42"), "{output}");
}

#[test]
#[ignore = "needs the test servers"]
fn a_server_without_tmux_says_so_and_keeps_its_shell() {
    let realm = Realm::new();
    let client = scripted(
        &realm,
        keyed(port("EL9_PORT", 18023), &realm),
        vec![tmux_line("el9")],
    );
    let output = run(client, "true", no_question);
    assert!(
        output.contains("SGKterm: tmux is not installed on this server.\r\n"),
        "{output}"
    );
}

#[test]
#[ignore = "needs the test servers"]
fn tmux_brings_the_session_back_after_a_cut() {
    let realm = Realm::new();
    let open = || {
        scripted(
            &realm,
            keyed(port("BASTION_PORT", 18022), &realm),
            vec![tmux_line("again")],
        )
    };
    let mut first = open();
    first.type_line("mark=$((6 * 7)); echo set-$mark");
    first.expect("set-42", no_question);
    // The connection goes away without leaving the shell.
    drop(first);
    let mut second = open();
    second.type_line("echo still-$mark");
    second.expect("still-42", no_question);
    second.type_line("tmux kill-session");
    second.end(no_question);
}

/// A session that resumes in the `tmux` session of a server of this name.
fn resuming(realm: &Realm, name: &str) -> Client {
    let mut request = realm.request(vec![keyed(port("BASTION_PORT", 18022), realm)]);
    request.script = vec![tmux_line(name)];
    request.tmux_session = Some(name.to_owned());
    Client::new(connect(request, TerminalSize::new(80, 24)))
}

#[test]
#[ignore = "needs the test servers"]
fn a_session_resuming_in_tmux_says_when_another_client_is_attached() {
    let realm = Realm::new();
    let mut first = resuming(&realm, "watched");
    first.type_line("echo first-$((20 + 1))");
    first.expect("first-21", no_question);
    let mut second = resuming(&realm, "watched");
    second.type_line("echo second-$((20 + 2))");
    second.expect("second-22", no_question);
    assert!(
        second.events.contains(&SessionEvent::TmuxShared),
        "{:?}",
        second.events
    );
    second.type_line("tmux kill-session");
    second.end(no_question);
    drop(first);
}

#[test]
#[ignore = "needs the test servers"]
fn a_session_resuming_in_tmux_alone_says_nothing() {
    let realm = Realm::new();
    let mut only = resuming(&realm, "alone");
    only.type_line("echo only-$((20 + 3))");
    only.expect("only-23", no_question);
    assert!(
        !only.events.contains(&SessionEvent::TmuxShared),
        "{:?}",
        only.events
    );
    only.type_line("tmux kill-session");
    only.end(no_question);
}

/// The names of the `tmux` sessions of the account, asked on another session.
fn tmux_sessions(realm: &Realm) -> String {
    let mut asking = scripted(realm, keyed(port("BASTION_PORT", 18022), realm), Vec::new());
    // The answer is told from the line typed by the numbers the shell computes.
    asking.type_line("echo L$((6 * 7))=$(tmux list-sessions -F '#{session_name}' 2>/dev/null | tr '\\n' ' ')=E$((6 * 8))");
    asking.expect("=E48", no_question);
    let text = asking.text();
    let (_, after) = text.split_once("L42=").expect("an answer");
    after.split_once("=E48").expect("an end").0.to_owned()
}

#[test]
#[ignore = "needs the test servers"]
fn leaving_a_session_alone_in_tmux_ends_its_session_on_the_server() {
    let realm = Realm::new();
    let mut leaving = resuming(&realm, "farewell");
    leaving.type_line("echo here-$((20 + 4))");
    leaving.expect("here-24", no_question);
    assert!(tmux_sessions(&realm).contains("sgkterm-farewell"));
    leaving.session.end_tmux_on_close();
    drop(leaving);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while tmux_sessions(&realm).contains("sgkterm-farewell") {
        assert!(
            std::time::Instant::now() < deadline,
            "the session is still there"
        );
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
#[ignore = "needs the test servers"]
fn leaving_a_session_shared_in_tmux_keeps_the_session_for_the_other_client() {
    let realm = Realm::new();
    let mut first = resuming(&realm, "kept");
    first.type_line("echo one-$((20 + 5))");
    first.expect("one-25", no_question);
    let mut second = resuming(&realm, "kept");
    second.type_line("echo two-$((20 + 6))");
    second.expect("two-26", no_question);
    second.session.end_tmux_on_close();
    drop(second);
    std::thread::sleep(Duration::from_secs(3));
    first.type_line("echo still-$((20 + 7))");
    first.expect("still-27", no_question);
    first.type_line("tmux kill-session");
    first.end(no_question);
}

/// The line the cursor is on, as a terminal draws it.
fn cursor_line(output: &[u8]) -> String {
    let mut terminal = Terminal::new(TerminalSize::new(80, 24), 100, Theme::dark());
    terminal.advance(output);
    let screen = terminal.screen();
    let row = screen.cursor.expect("a cursor").row;
    screen.rows[row].text()
}

#[test]
#[ignore = "needs the test servers"]
fn the_prompts_of_a_real_sudo_and_su_are_recognised() {
    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    let address = port("PASSWORD_PORT", 18024);
    for (command, asker) in [("sudo -k true", Asker::Sudo), ("su root", Asker::Su)] {
        let mut client = realm.open(vec![local(address)]);
        let answer = |_: &Question| Answer::Secret(Secret::from(password.as_str()));
        client.type_line("export LANG=C.UTF-8; echo ready-$((6 * 7))");
        client.expect("ready-42", answer);
        client.type_line(command);
        let deadline = Instant::now() + Duration::from_secs(20);
        while recognise(&cursor_line(&client.output)) != Some(asker) {
            assert!(
                Instant::now() < deadline,
                "{command}: {:?}",
                cursor_line(&client.output)
            );
            client.next();
        }
    }
}

/// A session reaching the bastion by the name only the proxy knows.
fn through_a_proxy(realm: &Realm, proxy: &str) -> Client {
    let address: ServerAddress = "bastion.sgkterm.test:2222".parse().unwrap();
    let mut hop = Hop::new("alice", address);
    hop.identity_files = vec![realm.key("id_ed25519")];
    let mut request = realm.request(vec![hop]);
    request.proxy = Some(proxy.parse().unwrap());
    Client::new(connect(request, TerminalSize::new(80, 24)))
}

#[test]
#[ignore = "needs the test servers"]
fn a_session_goes_through_an_http_proxy() {
    let realm = Realm::new();
    let proxy = format!("http://127.0.0.1:{}", port("HTTP_PROXY_PORT", 18128));
    let output = run(
        through_a_proxy(&realm, &proxy),
        "echo \"on $(uname -n)\"",
        no_question,
    );
    assert!(output.contains("on bastion.sgkterm.test"), "{output}");
}

#[test]
#[ignore = "needs the test servers"]
fn a_session_goes_through_a_socks_proxy_that_asks_for_a_password() {
    let realm = Realm::new();
    let password = realm.value("SSH_PASSWORD");
    let proxy = format!(
        "socks5://alice@127.0.0.1:{}",
        port("SOCKS_PROXY_PORT", 18108)
    );
    let output = run(
        through_a_proxy(&realm, &proxy),
        "echo \"on $(uname -n)\"",
        |question| {
            assert!(
                matches!(question, Question::Password { .. }),
                "{question:?}"
            );
            Answer::Secret(Secret::from(password.as_str()))
        },
    );
    assert!(output.contains("on bastion.sgkterm.test"), "{output}");
}

#[test]
#[ignore = "needs the test servers"]
fn a_tunnel_goes_through_a_proxy_too() {
    let realm = Realm::new();
    let address: ServerAddress = "bastion.sgkterm.test:2222".parse().unwrap();
    let mut hop = Hop::new("alice", address);
    hop.identity_files = vec![realm.key("id_ed25519")];
    let mut request = realm.request(vec![hop]);
    let proxy = format!("http://127.0.0.1:{}", port("HTTP_PROXY_PORT", 18128));
    request.proxy = Some(proxy.parse().unwrap());
    let request = TunnelRequest::new(request, local_to("inner.sgkterm.test", 2222));
    let mut client = Client::new(tunnel(request));
    // The name of the bastion is only known to the proxy's side of the network.
    let port = client.until(no_question, |step| match step {
        Progress::Listening { port } => Some(*port),
        _ => None,
    });
    assert_eq!(greeting(&mut connected(port)), "SSH-2.0-");
}

#[test]
#[ignore = "needs the test servers"]
fn the_shell_of_a_server_is_made_to_signal_its_commands() {
    let realm = Realm::new();
    let open = |port: u16| {
        let mut request = realm.request(vec![keyed(port, &realm)]);
        request.signal_commands = true;
        Client::new(connect(request, TerminalSize::new(80, 24)))
    };
    // The account of this server has bash.
    // The shell must outlive the command for its end to be said.
    let client = open(port("EL9_PORT", 18023));
    client.type_line("false");
    // The line typed has taken itself out of the history.
    let output = run(client, "history", no_question);
    assert!(output.contains("\x1b]133;C\x07"), "{output:?}");
    assert!(output.contains("\x1b]133;D;1\x07"), "{output:?}");
    assert!(
        !output.contains("_sgk"),
        "typing it is not shown: {output:?}"
    );
    // That of this one has sh: nothing is typed into it.
    let output = run(open(port("BASTION_PORT", 18022)), "false", no_question);
    assert!(!output.contains("_sgk"), "{output:?}");
    assert!(!output.contains("\x1b]133;"), "{output:?}");
}
