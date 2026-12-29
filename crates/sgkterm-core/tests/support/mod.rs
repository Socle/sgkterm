// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An SSH server in memory, for the tests of the client.

// Each test file uses its part of this module.
#![allow(dead_code)]

use std::{
    borrow::Cow,
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use russh::keys::agent::client::AgentClient;
use russh::{
    Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet, Pty,
    keys::{Algorithm, PrivateKey, PublicKey},
    server::{
        Auth, ChannelOpenHandle, Config, Handler, Msg, Response, Session as ServerSession,
        VerifiedPublicKey,
    },
};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle as FileHandle, Name, OpenFlags, SftpHandle,
    SftpString, Status, StatusCode,
};
use sgkterm_core::{
    session::{Progress, Session, SessionEnd, SessionEvent},
    sftp::{FilesError, Listing, Tree},
    ssh::{Answer, Question},
    summary::Summary,
    transfers::{Arrived, News, TransferError},
};
use tokio::{net::TcpListener, runtime::Runtime, sync::Semaphore};

/// What the server asks of its clients.
#[derive(Clone, Default)]
pub struct Rules {
    pub public_keys: Vec<PublicKey>,
    pub password: Option<String>,
    /// Keyboard-interactive: the answers expected to a name and a code.
    pub interactive: Option<(String, String)>,
    /// A key first, then the password.
    pub key_then_password: bool,
    /// Stop offering the password once one is refused, and hang up.
    pub one_password_only: bool,
    /// Refusals allowed before hanging up; 20 when zero.
    pub attempts: usize,
    /// Keyboard-interactive with one hidden prompt, and its answer.
    pub password_prompt: Option<(String, String)>,
    /// Offer `gssapi-with-mic`, which no client of these tests can complete.
    pub kerberos: bool,
    /// Refuse to listen for the client.
    pub no_forwarding: bool,
    /// Open channels of every kind once asked to listen.
    pub intrude_once_listening: bool,
    /// Open channels of every kind once asked for a connection.
    pub intrude_on_forward: bool,
    /// What a command run apart from the shell answers; refused when absent.
    pub answers_commands: Option<Vec<u8>>,
    /// Never end that answer.
    pub command_never_ends: bool,
    /// Refuse a second channel of a session, as `MaxSessions 1` does.
    pub one_channel: bool,
    /// What asking for the file subsystem gives; refused when absent.
    pub files: Option<FileService>,
    /// The files [`FileService::Holds`] gives and takes.
    pub held: HeldFiles,
    /// Reading `/box/gated` waits until this is closed.
    pub gate: Gate,
}

/// Holds a transfer for as long as a test needs, instead of a guessed delay.
#[derive(Clone)]
pub struct Gate(Arc<Semaphore>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(0)))
    }
}

impl Gate {
    pub fn open(&self) {
        self.0.close();
    }
}

/// The files of a server in memory, by path. Their folder is `/box`.
pub type HeldFiles = Arc<Mutex<HashMap<Vec<u8>, Vec<u8>>>>;

/// How the file subsystem of the server behaves.
#[derive(Clone, Copy, Debug)]
pub enum FileService {
    /// It lists folders.
    Lists,
    /// It gives and takes the files of [`Rules::held`]. Reading `/box/slow`
    /// takes a while.
    Holds,
    /// It starts, then speaks something else.
    Garbage,
    /// It starts, then says nothing.
    Silent,
    /// The request for it gets no reply.
    Unanswered,
}

impl Rules {
    pub fn password(password: &str) -> Self {
        Self {
            password: Some(password.to_owned()),
            ..Self::default()
        }
    }

    pub fn public_key(key: &PrivateKey) -> Self {
        Self {
            public_keys: vec![key.public_key().clone()],
            ..Self::default()
        }
    }

    fn methods(&self) -> MethodSet {
        let mut methods = Vec::new();
        if self.kerberos {
            methods.push(MethodKind::GssapiWithMic);
        }
        if !self.public_keys.is_empty() {
            methods.push(MethodKind::PublicKey);
        }
        if self.password.is_some() && !self.key_then_password {
            methods.push(MethodKind::Password);
        }
        if self.interactive.is_some() || self.password_prompt.is_some() {
            methods.push(MethodKind::KeyboardInteractive);
        }
        MethodSet::from(methods.as_slice())
    }
}

pub fn new_key() -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
}

type Log = Arc<Mutex<Vec<String>>>;

pub struct Server {
    pub address: SocketAddr,
    pub host_key: PrivateKey,
    log: Log,
    _runtime: Runtime,
}

impl Server {
    pub fn start(rules: Rules) -> Self {
        Self::start_with_keys(rules, vec![new_key()])
    }

    /// A server holding several host keys; `host_key` is the first one.
    pub fn start_with_keys(rules: Rules, host_keys: Vec<PrivateKey>) -> Self {
        let host_key = host_keys[0].clone();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let address = listener.local_addr().unwrap();
        let mut config = Config::default();
        config.keys = host_keys;
        config.methods = rules.methods();
        config.auth_rejection_time = Duration::from_millis(1);
        config.auth_rejection_time_initial = Some(Duration::ZERO);
        config.max_auth_attempts = match rules.attempts {
            0 => 20,
            attempts => attempts,
        };
        let config = Arc::new(config);
        let log = Log::default();
        runtime.spawn({
            let log = Arc::clone(&log);
            async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let handler = Connection {
                        rules: rules.clone(),
                        log: Arc::clone(&log),
                        line: Vec::new(),
                        key_accepted: false,
                        shells: Vec::new(),
                        unused: HashMap::new(),
                        file_channels: Vec::new(),
                    };
                    let config = Arc::clone(&config);
                    tokio::spawn(async move {
                        let running = russh::server::run_stream(config, stream, handler).await;
                        if let Ok(session) = running {
                            let _ = session.await;
                        }
                    });
                }
            }
        });
        Self {
            address,
            host_key,
            log,
            _runtime: runtime,
        }
    }

    /// What clients did, in order.
    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

struct Connection {
    rules: Rules,
    log: Log,
    line: Vec<u8>,
    key_accepted: bool,
    /// Channels running the shell, the others forwarding connections.
    shells: Vec<ChannelId>,
    /// The session channels nothing runs on yet, kept for the file subsystem.
    unused: HashMap<ChannelId, Channel<Msg>>,
    /// The channels the file subsystem runs on.
    file_channels: Vec<ChannelId>,
}

impl Connection {
    fn note(&self, entry: impl Into<String>) {
        self.log.lock().unwrap().push(entry.into());
    }

    /// Notes, once, that the client is done with a file channel.
    fn file_channel_left(&mut self, channel: ChannelId) {
        if let Some(index) = self.file_channels.iter().position(|&open| open == channel) {
            self.file_channels.swap_remove(index);
            self.note("file channel closed");
        }
    }
}

fn verdict(accepted: bool) -> Auth {
    if accepted {
        Auth::Accept
    } else {
        Auth::reject()
    }
}

impl Handler for Connection {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        self.note(format!("publickey {user}"));
        let known = self
            .rules
            .public_keys
            .iter()
            .any(|accepted| accepted.key_data() == key.public_key.key_data());
        if known && self.rules.key_then_password {
            self.key_accepted = true;
            return Ok(Auth::Reject {
                proceed_with_methods: Some(MethodSet::from([MethodKind::Password].as_slice())),
                partial_success: true,
            });
        }
        Ok(verdict(known))
    }

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.note(format!("password {user} {password}"));
        let right = self.rules.password.as_deref() == Some(password)
            && (!self.rules.key_then_password || self.key_accepted);
        if right || self.rules.one_password_only {
            return Ok(verdict(right));
        }
        // Like OpenSSH, offer the same methods again.
        let methods = if self.key_accepted {
            MethodSet::from([MethodKind::Password].as_slice())
        } else {
            self.rules.methods()
        };
        Ok(Auth::Reject {
            proceed_with_methods: Some(methods),
            partial_success: false,
        })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        self.note(format!("interactive {user}"));
        if let Some((prompt, expected)) = self.rules.password_prompt.clone() {
            return Ok(match response {
                None => Auth::Partial {
                    name: Cow::Borrowed(""),
                    instructions: Cow::Borrowed(""),
                    prompts: Cow::Owned(vec![(Cow::Owned(prompt), false)]),
                },
                Some(answers) => {
                    let answers: Vec<_> = answers.collect();
                    for answer in &answers {
                        self.note(format!("answer {}", String::from_utf8_lossy(answer)));
                    }
                    verdict(answers.len() == 1 && answers[0] == expected)
                }
            });
        }
        let Some((name, code)) = self.rules.interactive.clone() else {
            return Ok(Auth::reject());
        };
        Ok(match response {
            None => Auth::Partial {
                name: Cow::Borrowed("Check"),
                instructions: Cow::Borrowed("Answer both"),
                prompts: Cow::Owned(vec![
                    (Cow::Borrowed("Name: "), true),
                    (Cow::Borrowed("Code: "), false),
                ]),
            },
            Some(answers) => {
                let answers: Vec<_> = answers.collect();
                verdict(answers.len() == 2 && answers[0] == name && answers[1] == code)
            }
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        if self.rules.one_channel && !self.shells.is_empty() {
            self.note("second channel refused".to_owned());
            reply
                .reject(ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        }
        self.shells.push(channel.id());
        // Only kept where it may serve files: nobody reads it before that.
        if self.rules.files.is_some() {
            self.unused.insert(channel.id(), channel);
        }
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.shells.retain(|&shell| shell != channel);
        self.note(format!("subsystem {name}"));
        let (Some(service), Some(stream)) = (self.rules.files, self.unused.remove(&channel)) else {
            session.channel_failure(channel)?;
            return Ok(());
        };
        self.file_channels.push(channel);
        if matches!(service, FileService::Unanswered) {
            return Ok(());
        }
        session.channel_success(channel)?;
        match service {
            FileService::Lists => {
                let folders = Folders::default();
                russh_sftp::server::run(stream.into_stream(), folders).await;
            }
            FileService::Holds => {
                let held = Holding {
                    files: Arc::clone(&self.rules.held),
                    listed: false,
                    gate: self.rules.gate.clone(),
                };
                russh_sftp::server::run(stream.into_stream(), held).await;
            }
            FileService::Garbage => {
                session.data(channel, b"this is no file protocol\r\n".to_vec())?;
            }
            FileService::Silent | FileService::Unanswered => {}
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.file_channel_left(channel);
        Ok(())
    }

    // Not told for a channel the server closed first, as the file subsystem does
    // once the client has said it sends nothing more.
    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.file_channel_left(channel);
        Ok(())
    }

    /// A command run apart answers what the rules say. Its channel is no shell.
    async fn exec_request(
        &mut self,
        channel: ChannelId,
        command: &[u8],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.shells.retain(|&shell| shell != channel);
        self.unused.remove(&channel);
        self.note(format!("exec {}", String::from_utf8_lossy(command)));
        let Some(answer) = self.rules.answers_commands.clone() else {
            session.channel_failure(channel)?;
            return Ok(());
        };
        session.channel_success(channel)?;
        session.data(channel, answer)?;
        if !self.rules.command_never_ends {
            session.eof(channel)?;
            session.close(channel)?;
        }
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.note(format!("forward {host}:{port}"));
        if std::mem::take(&mut self.rules.intrude_on_forward) {
            tokio::spawn(report_intrusion(
                _session.handle(),
                Arc::clone(&self.log),
                1,
            ));
        }
        let port = u16::try_from(port).unwrap_or(0);
        match tokio::net::TcpStream::connect((host, port)).await {
            Ok(mut socket) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut socket).await;
                });
            }
            Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut ServerSession,
    ) -> Result<bool, Self::Error> {
        self.note(format!("listen {address}:{port}"));
        if self.rules.no_forwarding {
            return Ok(false);
        }
        // Whatever is asked, only this computer is listened on in tests.
        let asked = u16::try_from(*port).unwrap_or(0);
        let Ok(listener) = TcpListener::bind(("127.0.0.1", asked)).await else {
            return Ok(false);
        };
        let listening = u32::from(listener.local_addr()?.port());
        *port = listening;
        let client = session.handle();
        let address = address.to_owned();
        if self.rules.intrude_once_listening {
            tokio::spawn(report_intrusion(
                client.clone(),
                Arc::clone(&self.log),
                listening + 1,
            ));
        }
        tokio::spawn(async move {
            while let Ok((mut socket, peer)) = listener.accept().await {
                let opened = client
                    .channel_open_forwarded_tcpip(
                        address.clone(),
                        listening,
                        peer.ip().to_string(),
                        u32::from(peer.port()),
                    )
                    .await;
                let Ok(channel) = opened else {
                    continue;
                };
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut socket).await;
                });
            }
        });
        Ok(true)
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        columns: u32,
        rows: u32,
        _pixel_width: u32,
        _pixel_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.unused.remove(&channel);
        self.note(format!("pty {term} {columns}x{rows}"));
        session.channel_success(channel)?;
        Ok(())
    }

    async fn env_request(
        &mut self,
        _channel: ChannelId,
        name: &str,
        value: &str,
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.note(format!("env {name}={value}"));
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        session.data(channel, b"welcome\r\n".to_vec())?;
        Ok(())
    }

    /// A server lent the agent counts the keys it holds, as a program run there
    /// would.
    async fn agent_request(
        &mut self,
        channel: ChannelId,
        session: &mut ServerSession,
    ) -> Result<bool, Self::Error> {
        self.note("agent asked".to_owned());
        tokio::spawn(use_agent(session.handle(), channel, Arc::clone(&self.log)));
        Ok(true)
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        columns: u32,
        rows: u32,
        _pixel_width: u32,
        _pixel_height: u32,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.data(channel, format!("size {columns}x{rows}\r\n").into_bytes())?;
        Ok(())
    }

    /// A shell that echoes each line, and obeys `exit`, `flood`, `drop` and
    /// `intrude`.
    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        if !self.shells.contains(&channel) {
            return Ok(());
        }
        for byte in data {
            if *byte != b'\r' {
                self.line.push(*byte);
                continue;
            }
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
            if let Some(status) = line.strip_prefix("exit ") {
                session.exit_status_request(channel, status.parse().unwrap())?;
                session.eof(channel)?;
                session.close(channel)?;
            } else if let Some(length) = line.strip_prefix("flood ") {
                let mut flood = vec![b'.'; length.parse().unwrap()];
                flood.extend(b"flooded");
                session.data(channel, flood)?;
            } else if line == "drop" {
                return Err(russh::Error::Disconnect);
            } else if line == "intrude" {
                // Apart: the answers arrive while this handler is free.
                tokio::spawn(intrude(session.handle(), channel));
            } else {
                session.data(channel, format!("got: {line}\r\n").into_bytes())?;
            }
        }
        Ok(())
    }
}

/// The folders of the file subsystem: `/secret` may not be read, `/hollow`
/// answers nothing for ever, `/endless` never stops naming files, and any other
/// holds a folder and a file.
#[derive(Default)]
struct Folders {
    /// Whether the folder just opened was read.
    read: bool,
}

impl russh_sftp::server::Handler for Folders {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, StatusCode> {
        let place = match path.as_bytes() {
            b"." => b"/home/alice".to_vec(),
            relative => [&b"/home/alice/"[..], relative].concat(),
        };
        Ok(Name {
            id,
            files: vec![File {
                filename: SftpString::from(&place),
                longname: String::new(),
                attrs: FileAttributes::empty(),
            }],
        })
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<FileHandle, StatusCode> {
        if path.as_bytes() == b"/secret" {
            return Err(StatusCode::PermissionDenied);
        }
        self.read = false;
        Ok(FileHandle {
            id,
            handle: SftpHandle::from(path.as_bytes()),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, StatusCode> {
        if handle.as_bytes() == b"/hollow" {
            return Ok(Name {
                id,
                files: Vec::new(),
            });
        }
        if handle.as_bytes() == b"/endless" {
            let file = File {
                filename: SftpString::from("again"),
                longname: String::new(),
                attrs: FileAttributes::empty(),
            };
            return Ok(Name {
                id,
                files: vec![file; 500],
            });
        }
        if std::mem::replace(&mut self.read, true) {
            return Err(StatusCode::Eof);
        }
        let files = [("notes", 0o100_644), ("etc", 0o040_755)]
            .map(|(name, mode)| File {
                filename: SftpString::from(name),
                longname: String::new(),
                attrs: FileAttributes {
                    permissions: Some(mode),
                    ..FileAttributes::empty()
                },
            })
            .into();
        Ok(Name { id, files })
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}

/// The file subsystem of [`FileService::Holds`]: a handle is the path it opened.
struct Holding {
    files: HeldFiles,
    /// Whether the folder just opened was read.
    listed: bool,
    gate: Gate,
}

/// How long one reading of `/box/slow` takes.
const SLOWNESS: Duration = Duration::from_millis(400);

fn done(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

impl Holding {
    /// Whether a folder is there: `/box`, one made, or one holding something.
    fn is_folder(files: &HashMap<Vec<u8>, Vec<u8>>, path: &[u8]) -> bool {
        let inside = [path, b"/"].concat();
        path == b"/box" || files.keys().any(|key| key.starts_with(&inside))
    }

    fn attributes(&self, path: &[u8]) -> Result<FileAttributes, StatusCode> {
        let files = self.files.lock().unwrap();
        let (mode, size) = match files.get(path) {
            Some(bytes) => (0o100_644, bytes.len() as u64),
            None if Self::is_folder(&files, path) => (0o040_755, 0),
            None => return Err(StatusCode::NoSuchFile),
        };
        Ok(FileAttributes {
            size: Some(size),
            permissions: Some(mode),
            mtime: Some(1_790_000_000),
            ..FileAttributes::empty()
        })
    }
}

impl russh_sftp::server::Handler for Holding {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let attrs = self.attributes(path.as_bytes())?;
        Ok(Attrs { id, attrs })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let attrs = self.attributes(path.as_bytes())?;
        Ok(Attrs { id, attrs })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, StatusCode> {
        let attrs = self.attributes(handle.as_bytes())?;
        Ok(Attrs { id, attrs })
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        flags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<FileHandle, StatusCode> {
        let path = filename.as_bytes();
        let mut files = self.files.lock().unwrap();
        if flags.contains(OpenFlags::CREATE) {
            if flags.contains(OpenFlags::EXCLUDE) && files.contains_key(path) {
                return Err(StatusCode::Failure);
            }
            files.entry(path.to_vec()).or_default();
        } else if !files.contains_key(path) {
            return Err(StatusCode::NoSuchFile);
        }
        if flags.contains(OpenFlags::TRUNCATE)
            && let Some(bytes) = files.get_mut(path)
        {
            bytes.clear();
        }
        Ok(FileHandle {
            id,
            handle: SftpHandle::from(path),
        })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        if handle.as_bytes() == b"/box/gated" {
            // It only ever ends by the gate being closed.
            let _ = self.gate.0.acquire().await;
        }
        if handle.as_bytes() == b"/box/slow" {
            tokio::time::sleep(SLOWNESS).await;
        }
        let files = self.files.lock().unwrap();
        let bytes = files.get(handle.as_bytes()).ok_or(StatusCode::NoSuchFile)?;
        let start = usize::try_from(offset).unwrap();
        if start >= bytes.len() {
            return Err(StatusCode::Eof);
        }
        let end = bytes.len().min(start + usize::try_from(len).unwrap());
        Ok(Data {
            id,
            data: bytes[start..end].to_vec(),
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let mut files = self.files.lock().unwrap();
        let bytes = files
            .get_mut(handle.as_bytes())
            .ok_or(StatusCode::NoSuchFile)?;
        let start = usize::try_from(offset).unwrap();
        bytes.resize(bytes.len().max(start + data.len()), 0);
        bytes[start..start + data.len()].copy_from_slice(&data);
        Ok(done(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let mut files = self.files.lock().unwrap();
        if let (Some(size), Some(bytes)) = (attrs.size, files.get_mut(handle.as_bytes())) {
            bytes.resize(usize::try_from(size).unwrap(), 0);
        }
        Ok(done(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: SftpString,
        newpath: SftpString,
    ) -> Result<Status, StatusCode> {
        let mut files = self.files.lock().unwrap();
        if files.contains_key(newpath.as_bytes()) {
            return Err(StatusCode::Failure);
        }
        let bytes = files
            .remove(oldpath.as_bytes())
            .ok_or(StatusCode::NoSuchFile)?;
        files.insert(newpath.as_bytes().to_vec(), bytes);
        Ok(done(id))
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<FileHandle, StatusCode> {
        self.listed = false;
        Ok(FileHandle {
            id,
            handle: SftpHandle::from(path.as_bytes()),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, StatusCode> {
        if std::mem::replace(&mut self.listed, true) {
            return Err(StatusCode::Eof);
        }
        let inside = [handle.as_bytes(), b"/"].concat();
        let files = self.files.lock().unwrap();
        let mut names: std::collections::BTreeMap<Vec<u8>, bool> = Default::default();
        for key in files.keys() {
            let Some(rest) = key.strip_prefix(&inside[..]) else {
                continue;
            };
            let name = rest.split(|&byte| byte == b'/').next().unwrap();
            if !name.is_empty() {
                *names.entry(name.to_vec()).or_default() |= rest.contains(&b'/');
            }
        }
        let files = names
            .into_iter()
            .map(|(name, folder)| {
                let size = files
                    .get(&[&inside[..], &name].concat())
                    .map_or(0, |bytes| bytes.len() as u64);
                File {
                    filename: SftpString::from(name),
                    longname: String::new(),
                    attrs: FileAttributes {
                        size: Some(size),
                        permissions: Some(if folder { 0o040_755 } else { 0o100_644 }),
                        mtime: Some(1_790_000_000),
                        ..FileAttributes::empty()
                    },
                }
            })
            .collect();
        Ok(Name { id, files })
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Result<Status, StatusCode> {
        let path = filename.into_bytes();
        let mut files = self.files.lock().unwrap();
        if !files.contains_key(&path) {
            return Err(if Self::is_folder(&files, &path) {
                StatusCode::Failure
            } else {
                StatusCode::NoSuchFile
            });
        }
        // The folders that held it stay, empty, as on a disk.
        let mut at = path.len();
        while let Some(slash) = path[..at].iter().rposition(|&byte| byte == b'/') {
            if slash == 0 || path[..slash] == *b"/box" {
                break;
            }
            files.entry([&path[..slash], b"/"].concat()).or_default();
            at = slash;
        }
        files.remove(&path);
        Ok(done(id))
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        let path = path.into_bytes();
        let mut files = self.files.lock().unwrap();
        let marker = [&path[..], b"/"].concat();
        if !files.contains_key(&marker) {
            return Err(if files.contains_key(&path) {
                StatusCode::Failure
            } else {
                StatusCode::NoSuchFile
            });
        }
        // Something below, other than the marker itself, keeps it.
        if files
            .keys()
            .any(|key| key.starts_with(&marker) && *key != marker)
        {
            return Err(StatusCode::Failure);
        }
        files.remove(&marker);
        Ok(done(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: SftpString,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let path = path.into_bytes();
        let mut files = self.files.lock().unwrap();
        let parent = &path[..path.iter().rposition(|&byte| byte == b'/').unwrap()];
        if !Self::is_folder(&files, parent) {
            return Err(StatusCode::NoSuchFile);
        }
        if files.contains_key(&path) || Self::is_folder(&files, &path) {
            return Err(StatusCode::Failure);
        }
        // A folder made is a key of its own, which ends with a slash.
        files.insert([&path[..], b"/"].concat(), Vec::new());
        Ok(done(id))
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        Ok(done(id))
    }
}

/// Asks the keys of the agent of the client, through a channel opened for that,
/// and says in the shell and the log how many it holds.
async fn use_agent(client: russh::server::Handle, shell: ChannelId, log: Log) {
    let said = match client.channel_open_agent().await {
        Ok(channel) => {
            let mut agent = AgentClient::connect(channel.into_stream());
            match agent.request_identities().await {
                Ok(keys) => format!("agent holds {}", keys.len()),
                Err(_) => "agent silent".to_owned(),
            }
        }
        Err(_) => "agent refused".to_owned(),
    };
    log.lock().unwrap().push(said.clone());
    let _ = client.data(shell, format!("{said}\r\n").into_bytes()).await;
}

/// Opens on the client every kind of channel a server can open, and says what
/// became of each. Forwarded connections claim to come from `port`.
async fn intrusion(client: &russh::server::Handle, port: u32) -> Vec<String> {
    let outcomes = [
        ("session", client.channel_open_session().await),
        (
            "direct-tcpip",
            client
                .channel_open_direct_tcpip("127.0.0.1", 22, "127.0.0.1", 0)
                .await,
        ),
        (
            "direct-streamlocal",
            client.channel_open_direct_streamlocal("/tmp/socket").await,
        ),
        (
            "forwarded-tcpip",
            client
                .channel_open_forwarded_tcpip("localhost", port, "127.0.0.1", 0)
                .await,
        ),
        (
            "forwarded-streamlocal",
            client
                .channel_open_forwarded_streamlocal("/tmp/socket")
                .await,
        ),
        ("agent", client.channel_open_agent().await),
        ("x11", client.channel_open_x11("127.0.0.1", 0).await),
    ];
    outcomes
        .into_iter()
        .map(|(kind, outcome)| {
            let outcome = match outcome {
                Ok(_) => "accepted",
                Err(russh::Error::ChannelOpenFailure(_)) => "refused",
                Err(_) => "lost",
            };
            format!("{kind} {outcome}")
        })
        .chain(["intrusion over".to_owned()])
        .collect()
}

/// Tells in the shell what became of an intrusion.
async fn intrude(client: russh::server::Handle, shell: ChannelId) {
    for line in intrusion(&client, 8022).await {
        let _ = client.data(shell, format!("{line}\r\n").into_bytes()).await;
    }
}

/// Notes what became of an intrusion.
async fn report_intrusion(client: russh::server::Handle, log: Log, port: u32) {
    let lines = intrusion(&client, port).await;
    log.lock().unwrap().extend(lines);
}

const PATIENCE: Duration = Duration::from_secs(30);

/// The client side of a session under test: answers questions and keeps what
/// happened.
pub struct Client {
    pub session: Session,
    pub output: Vec<u8>,
    pub questions: Vec<Question>,
    pub events: Vec<SessionEvent>,
    /// The summaries already given to a test.
    summaries: usize,
    /// The folders already given to a test.
    folders: usize,
}

impl Client {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            output: Vec::new(),
            questions: Vec::new(),
            events: Vec::new(),
            summaries: 0,
            folders: 0,
        }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.output).into_owned()
    }

    pub fn next(&mut self) -> SessionEvent {
        let deadline = Instant::now() + PATIENCE;
        loop {
            match self.session.events().try_recv() {
                Ok(event) => {
                    if let SessionEvent::Output(bytes) = &event {
                        self.output.extend(bytes);
                    } else {
                        self.events.push(event.clone());
                    }
                    return event;
                }
                Err(error) if error.is_closed() => panic!("the session ended without a word"),
                Err(_) => {}
            }
            assert!(
                Instant::now() < deadline,
                "timed out; questions {:?}, events {:?}",
                self.questions,
                self.events
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Answers questions with `answer` until a step of the connection gives
    /// what `found` looks for.
    pub fn until<T>(
        &mut self,
        mut answer: impl FnMut(&Question) -> Answer,
        mut found: impl FnMut(&Progress) -> Option<T>,
    ) -> T {
        loop {
            match self.next() {
                SessionEvent::Question { id, question } => {
                    self.questions.push(question.clone());
                    self.session.answer(id, answer(&question));
                }
                SessionEvent::Progress(step) => {
                    if let Some(found) = found(&step) {
                        return found;
                    }
                }
                SessionEvent::Closed(end) => panic!("closed while waiting: {end:?}"),
                SessionEvent::TmuxShared
                | SessionEvent::Output(_)
                | SessionEvent::Summary { .. }
                | SessionEvent::Folder { .. }
                | SessionEvent::Transfer { .. } => {}
            }
        }
    }

    /// Waits for the next question, leaving it unanswered.
    pub fn question(&mut self) -> (u64, Question) {
        loop {
            match self.next() {
                SessionEvent::Question { id, question } => {
                    self.questions.push(question.clone());
                    return (id, question);
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting a question: {end:?}"),
                _ => {}
            }
        }
    }

    /// Waits for the next summary of the machine, perhaps already received,
    /// and says whether it was asked for.
    pub fn summary(&mut self) -> (Option<Summary>, bool) {
        loop {
            let told = self.events.iter().filter_map(|event| match event {
                SessionEvent::Summary { found, asked } => Some((found.clone(), *asked)),
                _ => None,
            });
            if let Some(summary) = told.into_iter().nth(self.summaries) {
                self.summaries += 1;
                return summary;
            }
            match self.next() {
                SessionEvent::Question { question, .. } => {
                    panic!("question while awaiting the summary: {question:?}")
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting the summary: {end:?}"),
                _ => {}
            }
        }
    }

    /// Waits for the next folder listed, perhaps already received.
    pub fn folder(&mut self) -> (Vec<u8>, Result<Listing, FilesError>) {
        loop {
            let told = self.events.iter().filter_map(|event| match event {
                SessionEvent::Folder { folder, found } => Some((folder.clone(), found.clone())),
                _ => None,
            });
            if let Some(listed) = told.into_iter().nth(self.folders) {
                self.folders += 1;
                return listed;
            }
            match self.next() {
                SessionEvent::Question { question, .. } => {
                    panic!("question while awaiting a folder: {question:?}")
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting a folder: {end:?}"),
                _ => {}
            }
        }
    }

    /// Waits for a folder to be counted, perhaps already told.
    pub fn counted(&mut self, wanted: u64) -> Result<Tree, TransferError> {
        loop {
            let told = self.events.iter().find_map(|event| match event {
                SessionEvent::Transfer {
                    id,
                    news: News::Counted(tree),
                } if *id == wanted => Some(Ok(tree.clone())),
                SessionEvent::Transfer {
                    id,
                    news: News::Ended(Err(error)),
                } if *id == wanted => Some(Err(error.clone())),
                _ => None,
            });
            if let Some(told) = told {
                return told;
            }
            match self.next() {
                SessionEvent::Question { question, .. } => {
                    panic!("question while counting: {question:?}")
                }
                SessionEvent::Closed(end) => panic!("closed while counting: {end:?}"),
                _ => {}
            }
        }
    }

    /// Waits for the end of a transfer, perhaps already told.
    pub fn transfer(&mut self, wanted: u64) -> Result<Arrived, TransferError> {
        loop {
            let ended = self.events.iter().find_map(|event| match event {
                SessionEvent::Transfer {
                    id,
                    news: News::Ended(ended),
                } if *id == wanted => Some(ended.clone()),
                _ => None,
            });
            if let Some(ended) = ended {
                return ended;
            }
            match self.next() {
                SessionEvent::Question { question, .. } => {
                    panic!("question while awaiting a transfer: {question:?}")
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting a transfer: {end:?}"),
                _ => {}
            }
        }
    }

    /// Waits until the session says it advanced that far.
    pub fn reaches(&mut self, step: &Progress) {
        let wanted = SessionEvent::Progress(step.clone());
        while !self.events.contains(&wanted) {
            match self.next() {
                SessionEvent::Question { question, .. } => {
                    panic!("question while awaiting {step:?}: {question:?}")
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting {step:?}: {end:?}"),
                _ => {}
            }
        }
    }

    /// Answers questions with `answer` until the output holds `marker`.
    pub fn expect(&mut self, marker: &str, mut answer: impl FnMut(&Question) -> Answer) {
        while !self.text().contains(marker) {
            match self.next() {
                SessionEvent::Question { id, question } => {
                    self.questions.push(question.clone());
                    self.session.answer(id, answer(&question));
                }
                SessionEvent::Closed(end) => panic!("closed while awaiting {marker:?}: {end:?}"),
                _ => {}
            }
        }
    }

    /// Answers questions with `answer` until the session ends.
    pub fn end(&mut self, mut answer: impl FnMut(&Question) -> Answer) -> SessionEnd {
        loop {
            match self.next() {
                SessionEvent::Question { id, question } => {
                    self.questions.push(question.clone());
                    self.session.answer(id, answer(&question));
                }
                SessionEvent::Closed(end) => return end,
                _ => {}
            }
        }
    }

    pub fn type_line(&self, line: &str) {
        self.session.write(format!("{line}\r").into_bytes());
    }
}

/// Fails the test on any question.
pub fn no_question(question: &Question) -> Answer {
    panic!("unexpected question: {question:?}")
}
