// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tunnels against a server in memory: connections without a shell, forwarding
//! local ports, ports of the server and a SOCKS proxy.

#![cfg(unix)]

mod support;

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sgkterm_core::{
    ServerAddress,
    session::{Progress, SessionEnd, SessionEvent},
    ssh::{
        Answer, Delegation, Forward, Hop, KnownHosts, PasswordTurns, Question, Secret, SshError,
        SshRequest, TunnelRequest, tunnel,
    },
};
use support::{Client, Rules, Server, no_question};

const PATIENCE: Duration = Duration::from_secs(10);

/// A port of this computer answering every connection with what it receives.
fn echo_at(address: &str) -> SocketAddr {
    let listener = TcpListener::bind(address).unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut reading = stream.try_clone().unwrap();
                let mut writing = stream;
                let _ = std::io::copy(&mut reading, &mut writing);
            });
        }
    });
    address
}

fn echo() -> SocketAddr {
    echo_at("127.0.0.1:0")
}

/// A port writing without end to whoever connects.
fn flood() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let block = vec![b'x'; 64 * 1024];
                while stream.write_all(&block).is_ok() {}
            });
        }
    });
    address
}

/// A port that refuses connections at once, on every system. One merely bound
/// is not refused everywhere: on macOS the connection hangs until a timeout,
/// which the tests then raced; one only let go may be handed to a test running
/// beside this one. The first port, which no program of a user listens on, is
/// refused the same way.
fn closed() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 1).into()
}

fn connected(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
}

/// Sends a line and reads it back.
fn echoed(stream: &mut TcpStream, line: &str) {
    stream.write_all(line.as_bytes()).unwrap();
    let mut back = vec![0; line.len()];
    stream.read_exact(&mut back).unwrap();
    assert_eq!(back, line.as_bytes());
}

/// Whether the other side closed, once what it sent is read.
fn ends(stream: &mut TcpStream) -> bool {
    let mut buffer = [0; 64 * 1024];
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        match stream.read(&mut buffer) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(error) => {
                use std::io::ErrorKind;
                return matches!(
                    error.kind(),
                    ErrorKind::ConnectionReset | ErrorKind::BrokenPipe
                );
            }
        }
    }
    false
}

struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn request(&self, server: &Server) -> SshRequest {
        let address: ServerAddress = server.address.to_string().parse().unwrap();
        let known_hosts = KnownHosts {
            read: Vec::new(),
            write: self.folder.path().join("known_hosts"),
        };
        known_hosts
            .record(
                "127.0.0.1",
                server.address.port(),
                server.host_key.public_key(),
            )
            .unwrap();
        SshRequest {
            env: Vec::new(),
            signal_commands: false,
            route: vec![Hop::new("alice", address)],
            known_hosts,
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

    fn open(&self, server: &Server, forward: Forward) -> Client {
        Client::new(tunnel(TunnelRequest::new(self.request(server), forward)))
    }

    /// Opens a tunnel, gives the password, and gives the port listening.
    fn listening(&self, server: &Server, forward: Forward) -> (Client, u16) {
        let mut client = self.open(server, forward);
        let port = listening(&mut client);
        (client, port)
    }
}

fn password(question: &Question) -> Answer {
    match question {
        Question::Password { .. } => Answer::Secret(Secret::from("open")),
        other => panic!("unexpected question: {other:?}"),
    }
}

/// Answers until the tunnel listens, and gives its port.
fn listening(client: &mut Client) -> u16 {
    client.until(password, |progress| match progress {
        Progress::Listening { port } => Some(*port),
        _ => None,
    })
}

fn server() -> Server {
    Server::start(Rules::password("open"))
}

fn to(destination: SocketAddr) -> Forward {
    Forward::Local {
        bind: None,
        port: 0,
        host: destination.ip().to_string(),
        host_port: destination.port(),
    }
}

fn failed(end: SessionEnd) -> SshError {
    match end {
        SessionEnd::Failed(error) => error,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn a_local_port_leads_to_a_destination_seen_from_the_server() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let (_client, port) = home.listening(&server, to(echo));
    let mut first = connected(port);
    let mut second = connected(port);
    echoed(&mut first, "one");
    echoed(&mut second, "two");
    echoed(&mut first, "three");
    let forwarded = format!("forward {echo}");
    assert!(server.log().contains(&forwarded), "{:?}", server.log());
    // The loopback of the other family answers too.
    let mut other = TcpStream::connect((Ipv6Addr::LOCALHOST, port)).unwrap();
    other.set_read_timeout(Some(PATIENCE)).unwrap();
    echoed(&mut other, "six");
}

#[test]
fn a_tunnel_opens_no_shell() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let (client, port) = home.listening(&server, to(echo));
    echoed(&mut connected(port), "x");
    assert!(client.output.is_empty());
    assert!(!server.log().iter().any(|entry| entry.starts_with("pty ")));
}

#[test]
fn a_destination_that_cannot_be_reached_is_said_and_the_tunnel_stays() {
    let (server, home) = (server(), Home::new());
    let gone = closed();
    let (mut client, port) = home.listening(&server, to(gone));
    assert!(ends(&mut connected(port)));
    let said = client.until(no_question, |progress| match progress {
        Progress::ForwardFailed { destination } => Some(destination.clone()),
        _ => None,
    });
    assert_eq!(said, gone.to_string());
    assert!(ends(&mut connected(port)));
}

#[test]
fn a_port_already_taken_is_said() {
    let (server, home) = (server(), Home::new());
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let forward = Forward::Local {
        bind: None,
        port,
        host: "localhost".to_owned(),
        host_port: 1,
    };
    let error = failed(home.open(&server, forward).end(password));
    assert!(
        matches!(&error, SshError::CannotListen { address, .. } if address.ends_with(&port.to_string())),
        "{error:?}"
    );
}

#[test]
fn stopping_a_tunnel_frees_its_port_and_cuts_its_connections() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let (client, port) = home.listening(&server, to(echo));
    let mut open = connected(port);
    echoed(&mut open, "before");
    client.session.close();
    assert!(ends(&mut open));
    let deadline = Instant::now() + PATIENCE;
    while TcpListener::bind(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the port stays taken");
        thread::sleep(Duration::from_millis(20));
    }
    // Nothing answers there any more.
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
}

#[test]
fn a_tunnel_ends_when_its_connection_is_lost() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let (mut client, port) = home.listening(&server, to(echo));
    echoed(&mut connected(port), "x");
    drop(server);
    assert!(matches!(
        failed(client.end(no_question)),
        SshError::ConnectionLost { .. }
    ));
}

/// The greeting of a SOCKS5 client offering these methods.
fn greet(port: u16, methods: &[u8]) -> (TcpStream, [u8; 2]) {
    let mut stream = connected(port);
    let mut greeting = vec![5, methods.len() as u8];
    greeting.extend(methods);
    stream.write_all(&greeting).unwrap();
    let mut answer = [0; 2];
    stream.read_exact(&mut answer).unwrap();
    (stream, answer)
}

/// Asks a proxy for a destination, and gives what it answers.
fn ask(port: u16, command: u8, kind: u8, address: &[u8], to: u16) -> (TcpStream, u8) {
    let (mut stream, answer) = greet(port, &[0]);
    assert_eq!(answer, [5, 0]);
    let mut request = vec![5, command, 0, kind];
    request.extend(address);
    request.extend(to.to_be_bytes());
    stream.write_all(&request).unwrap();
    let mut reply = [0; 10];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(reply[0], 5);
    (stream, reply[1])
}

fn named(name: &str) -> Vec<u8> {
    let mut address = vec![name.len() as u8];
    address.extend(name.as_bytes());
    address
}

#[test]
fn a_proxy_leads_to_names_and_addresses_resolved_by_the_server() {
    let (server, home) = (server(), Home::new());
    let (_client, port) = home.listening(&server, Forward::Dynamic { port: 0 });
    let v4 = echo();

    let (mut by_name, status) = ask(port, 1, 3, &named("localhost"), v4.port());
    assert_eq!(status, 0);
    echoed(&mut by_name, "name");
    let (mut by_address, status) = ask(port, 1, 1, &Ipv4Addr::LOCALHOST.octets(), v4.port());
    assert_eq!(status, 0);
    echoed(&mut by_address, "four");
    let v6 = echo_at("[::1]:0");
    let (mut sixth, status) = ask(port, 1, 4, &Ipv6Addr::LOCALHOST.octets(), v6.port());
    assert_eq!(status, 0);
    echoed(&mut sixth, "six");

    let log = server.log();
    // The name went to the server as it was.
    assert!(
        log.contains(&format!("forward localhost:{}", v4.port())),
        "{log:?}"
    );
    assert!(
        log.contains(&format!("forward ::1:{}", v6.port())),
        "{log:?}"
    );
}

#[test]
fn a_proxy_refuses_what_it_does_not_do() {
    let (server, home) = (server(), Home::new());
    let (_client, port) = home.listening(&server, Forward::Dynamic { port: 0 });
    // Authentication is not offered.
    let (mut refused, answer) = greet(port, &[2]);
    assert_eq!(answer, [5, 255]);
    assert!(ends(&mut refused));
    // Binding and UDP.
    for command in [2, 3] {
        let (mut stream, status) = ask(port, command, 1, &[127, 0, 0, 1], 22);
        assert_eq!(status, 7);
        assert!(ends(&mut stream));
    }
    // An unknown kind of address.
    let (mut stream, status) = ask(port, 1, 9, &[], 22);
    assert_eq!(status, 8);
    assert!(ends(&mut stream));
    // Names that are none.
    for name in ["", "a b", "x\u{1b}", "a\0b"] {
        let (mut stream, status) = ask(port, 1, 3, &named(name), 22);
        assert_eq!(status, 1, "{name:?}");
        assert!(ends(&mut stream));
    }
    let (mut stream, status) = ask(port, 1, 3, &[2, 0xff, 0xfe], 22);
    assert_eq!(status, 1);
    assert!(ends(&mut stream));
    // A destination the server cannot reach.
    let gone = closed();
    let (mut stream, status) = ask(port, 1, 1, &[127, 0, 0, 1], gone.port());
    assert_eq!(status, 5);
    assert!(ends(&mut stream));
    assert!(!server.log().iter().any(|entry| entry.contains("a b")));
}

#[test]
fn a_proxy_drops_other_protocols_and_requests_cut_short() {
    let (server, home) = (server(), Home::new());
    let (_client, port) = home.listening(&server, Forward::Dynamic { port: 0 });
    for sent in [
        b"GET / HTTP/1.1\r\n\r\n".to_vec(),
        vec![4, 1, 0, 22, 127, 0, 0, 1, 0],
        vec![5, 1, 0, 5, 9, 0, 1],
    ] {
        let mut stream = connected(port);
        stream.write_all(&sent).unwrap();
        assert!(ends(&mut stream), "{sent:?}");
    }
    for sent in [vec![5], vec![5, 3, 0], vec![5, 1, 0, 5, 1, 0, 3, 40]] {
        let mut stream = connected(port);
        stream.write_all(&sent).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(ends(&mut stream), "{sent:?}");
    }
    // The proxy still serves.
    let (mut stream, status) = ask(port, 1, 1, &[127, 0, 0, 1], echo().port());
    assert_eq!(status, 0);
    echoed(&mut stream, "still");
}

fn back_to(destination: SocketAddr) -> Forward {
    Forward::Remote {
        bind: None,
        port: 0,
        host: destination.ip().to_string(),
        host_port: destination.port(),
    }
}

#[test]
fn a_port_of_the_server_leads_back_to_a_destination_seen_from_here() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let (_client, port) = home.listening(&server, back_to(echo));
    // The server in memory listens on this computer, as asked.
    assert!(
        server.log().contains(&"listen localhost:0".to_owned()),
        "{:?}",
        server.log()
    );
    echoed(&mut connected(port), "back");
    echoed(&mut connected(port), "again");
}

#[test]
fn a_server_refusing_to_listen_is_said() {
    let server = Server::start(Rules {
        no_forwarding: true,
        ..Rules::password("open")
    });
    let (home, echo) = (Home::new(), echo());
    let error = failed(home.open(&server, back_to(echo)).end(password));
    assert!(
        matches!(error, SshError::ForwardRefused { .. }),
        "{error:?}"
    );
}

#[test]
fn only_the_channels_of_the_port_asked_for_are_accepted() {
    let server = Server::start(Rules {
        intrude_once_listening: true,
        ..Rules::password("open")
    });
    let (home, echo) = (Home::new(), echo());
    let (_client, port) = home.listening(&server, back_to(echo));
    let deadline = Instant::now() + PATIENCE;
    while !server.log().contains(&"intrusion over".to_owned()) {
        assert!(Instant::now() < deadline, "{:?}", server.log());
        thread::sleep(Duration::from_millis(20));
    }
    let log = server.log();
    for refused in ["session", "agent", "x11", "forwarded-tcpip", "direct-tcpip"] {
        assert!(
            log.contains(&format!("{refused} refused")),
            "{refused}: {log:?}"
        );
    }
    echoed(&mut connected(port), "asked");
}

#[test]
fn a_local_tunnel_accepts_no_channel_of_the_server() {
    let server = Server::start(Rules {
        intrude_on_forward: true,
        ..Rules::password("open")
    });
    let (home, echo) = (Home::new(), echo());
    let (_client, port) = home.listening(&server, to(echo));
    echoed(&mut connected(port), "x");
    let deadline = Instant::now() + PATIENCE;
    while !server.log().contains(&"intrusion over".to_owned()) {
        assert!(Instant::now() < deadline, "{:?}", server.log());
        thread::sleep(Duration::from_millis(20));
    }
    assert!(server.log().contains(&"forwarded-tcpip refused".to_owned()));
    assert!(
        !server
            .log()
            .iter()
            .any(|entry| entry.ends_with(" accepted"))
    );
}

/// A connection nobody reads must not hold back the others of its tunnel.
#[test]
fn a_connection_no_longer_read_does_not_freeze_the_others() {
    let (server, home) = (server(), Home::new());
    let (flood, echo) = (flood(), echo());
    let forward = Forward::Dynamic { port: 0 };
    let mut request = TunnelRequest::new(home.request(&server), forward);
    request.patience = Duration::from_secs(1);
    let mut client = Client::new(tunnel(request));
    let port = listening(&mut client);

    let (mut stuck, status) = ask(port, 1, 1, &[127, 0, 0, 1], flood.port());
    assert_eq!(status, 0);
    // Long enough for every buffer on the way to fill.
    thread::sleep(Duration::from_millis(500));
    let started = Instant::now();
    let (mut other, status) = ask(port, 1, 1, &[127, 0, 0, 1], echo.port());
    assert_eq!(status, 0);
    echoed(&mut other, "alive");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    // The one nobody read was given up, once it had taken nothing for longer
    // than it is waited for. Reading it sooner would set it going again.
    thread::sleep(Duration::from_secs(3));
    assert!(ends(&mut stuck));
    echoed(&mut other, "still");
}

/// A slow reader that goes on reading is left to it.
#[test]
fn a_slow_reader_is_not_given_up() {
    let (server, home) = (server(), Home::new());
    let mut request = TunnelRequest::new(home.request(&server), to(flood()));
    request.patience = Duration::from_secs(1);
    let mut client = Client::new(tunnel(request));
    let port = listening(&mut client);
    let mut slow = connected(port);
    let mut buffer = [0; 16 * 1024];
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        assert!(slow.read(&mut buffer).unwrap() > 0);
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_tunnel_never_delegates_the_ticket() {
    let server = server();
    let home = Home::new();
    let mut request = home.request(&server);
    let mut jump = request.route[0].clone();
    jump.delegation = Delegation::Always;
    request.route[0].delegation = Delegation::IfTrusted;
    request.route.insert(0, jump);
    let tunnel = TunnelRequest::new(request, Forward::Dynamic { port: 0 });
    assert!(
        tunnel
            .ssh
            .route
            .iter()
            .all(|hop| hop.delegation == Delegation::Never)
    );
}

#[test]
fn a_question_is_asked_before_a_tunnel_listens() {
    let (server, home, echo) = (server(), Home::new(), echo());
    let mut client = home.open(&server, to(echo));
    let (id, question) = client.question();
    assert!(matches!(question, Question::Password { .. }));
    assert!(
        !client
            .events
            .iter()
            .any(|event| matches!(event, SessionEvent::Progress(Progress::Listening { .. })))
    );
    client.session.answer(id, Answer::Cancel);
    assert_eq!(failed(client.end(no_question)), SshError::Cancelled);
}
