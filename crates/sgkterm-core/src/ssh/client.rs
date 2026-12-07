// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening a route of servers, then a shell on the last one.

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Instant as StdInstant,
    time::{Duration, Instant},
};

use russh::{
    Channel, ChannelMsg, ChannelOpenFailure, Preferred,
    client::{self, ChannelOpenHandle, Handle},
    keys::{Algorithm, HashAlg, PublicKey, PublicKeyOrCertificate},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpStream, UnixStream},
    runtime::Runtime,
    sync::{mpsc, watch},
    time::timeout,
};

use super::{
    Answer, Hop, HostKeyVerdict, KeySource, KnownHosts, ProxyError, ProxySpec, Question, Secret,
    SshError, SshRequest, Step, auth, proxy_tunnel, transfer,
};
use crate::{
    session::{Control, Progress, QUEUE, Session, SessionEnd, SessionEvent},
    sftp::{Bounds, Files, FilesError, Listing},
    shell_marks::{self, Due, Opening},
    summary::{self, Summary},
    terminal::TerminalSize,
    tmux,
    transfers::{Marker, Order},
    vault::SecretId,
};

/// The threads carrying every SSH connection.
fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ssh")
            .enable_all()
            .build()
            .expect("cannot start the SSH threads")
    })
}

struct Remote {
    input: mpsc::UnboundedSender<Vec<u8>>,
    /// Each asks for the summary of the machine.
    summaries: mpsc::UnboundedSender<()>,
    /// The folders to list.
    folders: mpsc::UnboundedSender<Vec<u8>>,
    /// The transfers to carry.
    orders: mpsc::UnboundedSender<(Order, Marker)>,
    /// The one to stop.
    stopped: watch::Sender<u64>,
    size: watch::Sender<TerminalSize>,
    answers: mpsc::UnboundedSender<(u64, Answer)>,
    closing: watch::Sender<bool>,
    /// Whether the `tmux` session is to be ended on closing.
    farewell: watch::Sender<bool>,
}

impl Control for Remote {
    fn write(&self, bytes: Vec<u8>) {
        // Nobody listens once the session is over.
        let _ = self.input.send(bytes);
    }

    fn resize(&self, size: TerminalSize) {
        self.size.send_replace(size);
    }

    fn summarize(&self) {
        // Heard by a shell only, once it runs.
        let _ = self.summaries.send(());
    }

    fn list_folder(&self, folder: Vec<u8>) {
        // Heard by a shell only, once it runs.
        let _ = self.folders.send(folder);
    }

    fn transfer(&self, order: Order, mark: Marker) {
        // What was asked to stop under its number before is another asking.
        self.stopped.send_if_modified(|stopped| {
            let former = *stopped == order.id;
            if former {
                *stopped = 0;
            }
            former
        });
        // Heard by a shell only, once it runs.
        let _ = self.orders.send((order, mark));
    }

    fn stop_transfer(&self, id: u64) {
        self.stopped.send_replace(id);
    }

    fn answer(&self, id: u64, answer: Answer) {
        let _ = self.answers.send((id, answer));
    }

    fn end_tmux_on_close(&self) {
        self.farewell.send_replace(true);
    }

    fn close(&self) {
        self.closing.send_replace(true);
    }
}

/// What a connection asks of the user.
pub(super) struct Asker {
    events: async_channel::Sender<SessionEvent>,
    answers: mpsc::UnboundedReceiver<(u64, Answer)>,
    asked: u64,
    /// Whether each step of the connection is told.
    traced: bool,
}

impl Asker {
    pub(super) async fn tell(&self, event: SessionEvent) -> Result<(), SshError> {
        self.events
            .send(event)
            .await
            .map_err(|_| SshError::Cancelled)
    }

    /// Whether a diagnosis follows the connection.
    pub(super) fn traced(&self) -> bool {
        self.traced
    }

    /// Tells a step to the diagnosis following the connection, if one does.
    pub(super) async fn trace(&self, step: Step) -> Result<(), SshError> {
        if !self.traced {
            return Ok(());
        }
        self.tell(SessionEvent::Progress(Progress::Step(step)))
            .await
    }

    /// Waits for the answer to a question. Giving up is an error.
    pub(super) async fn ask(&mut self, question: Question) -> Result<Answer, SshError> {
        self.asked += 1;
        let id = self.asked;
        self.tell(SessionEvent::Question { id, question }).await?;
        while let Some((answered, answer)) = self.answers.recv().await {
            if answered == id {
                return match answer {
                    Answer::Cancel => Err(SshError::Cancelled),
                    answer => Ok(answer),
                };
            }
        }
        Err(SshError::Cancelled)
    }
}

/// Opens a session along a route. The connection proceeds in the background and
/// reports through the events of the session.
pub fn connect(request: SshRequest, size: TerminalSize) -> Session {
    session(size, |asker, driven| run(request, asker, driven))
}

/// Follows the opening of a route step by step, and stops once the account of
/// the destination is open: no shell is started, nothing is forwarded. Questions
/// are asked as for a session, except that no password the vault keeps is sent
/// without being typed or chosen. Ends with the status 0 when all went well.
pub fn diagnose(mut request: SshRequest) -> Session {
    request.vault = None;
    session(TerminalSize::new(80, 24), |mut asker, _| async move {
        asker.traced = true;
        let request = Arc::new(request);
        if request.route.is_empty() {
            return Err(SshError::NoServer);
        }
        open_route(&request, &mut asker, Last::default()).await?;
        Ok(Some(0))
    })
}

/// Runs a command on the destination, on a channel without a terminal, and ends
/// with its exit status. What it writes comes as output events. Questions are
/// asked as for a session; the vault's kept passwords are tried, none is typed.
pub fn execute(request: SshRequest, command: String) -> Session {
    session(TerminalSize::new(80, 24), |mut asker, _| async move {
        let request = Arc::new(request);
        let Some(hop) = request.route.last() else {
            return Err(SshError::NoServer);
        };
        let server = hop.address.to_string();
        let lost = |_| SshError::ConnectionLost {
            server: server.clone(),
        };
        let handles = open_route(&request, &mut asker, Last::default()).await?;
        let Some(handle) = handles.last() else {
            return Err(SshError::NoServer);
        };
        let mut channel = handle.channel_open_session().await.map_err(lost)?;
        channel.exec(true, command).await.map_err(lost)?;
        let mut status = None;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    asker.tell(SessionEvent::Output(data.to_vec())).await?;
                }
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::Failure => {
                    return Err(SshError::Protocol {
                        server: server.clone(),
                        reason: "the server refused to run the command".to_owned(),
                    });
                }
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        Ok(status)
    })
}

/// What the one using a session sends it.
pub(super) struct Driven {
    /// The bytes typed.
    input: mpsc::UnboundedReceiver<Vec<u8>>,
    /// The sizes of the terminal.
    sizes: watch::Receiver<TerminalSize>,
    /// The requests for the summary of the machine.
    summaries: mpsc::UnboundedReceiver<()>,
    /// The folders to list.
    folders: mpsc::UnboundedReceiver<Vec<u8>>,
    /// The transfers to carry.
    transfers: transfer::Asked,
    /// Told when the `tmux` session is to be ended on closing.
    farewell: watch::Receiver<bool>,
    /// Told once that is done, or given up.
    said: watch::Sender<bool>,
}

/// A session carried by what `run` makes of the questions to ask and of what it
/// is sent. Closing it stops that work.
pub(super) fn session<F>(size: TerminalSize, run: impl FnOnce(Asker, Driven) -> F) -> Session
where
    F: Future<Output = Result<Option<u32>, SshError>> + Send + 'static,
{
    let (events, received) = async_channel::bounded(QUEUE);
    let (input, typed) = mpsc::unbounded_channel();
    let (summaries, wanted) = mpsc::unbounded_channel();
    let (folders, listed) = mpsc::unbounded_channel();
    let (orders, ordered) = mpsc::unbounded_channel();
    // No transfer bears the number 0.
    let (stopped, stops) = watch::channel(0);
    let (size, sizes) = watch::channel(size);
    let (answers, answered) = mpsc::unbounded_channel();
    let (closing, mut closed) = watch::channel(false);
    let (farewell, farewell_asked) = watch::channel(false);
    let (said, goodbye) = watch::channel(false);

    let asker = Asker {
        events: events.clone(),
        answers: answered,
        asked: 0,
        traced: false,
    };
    let driven = Driven {
        input: typed,
        sizes,
        summaries: wanted,
        folders: listed,
        transfers: transfer::Asked {
            orders: ordered,
            stopped: stops,
        },
        farewell: farewell_asked.clone(),
        said,
    };
    let work = run(asker, driven);
    runtime().spawn(async move {
        tokio::pin!(work);
        let mut goodbye = goodbye;
        let end = tokio::select! {
            // Fails only if the session is gone, which closes it as well.
            () = async { let _ = closed.wait_for(|closing| *closing).await; } => {
                // The connection stays a moment when the `tmux` session of the
                // server is to be ended: that is done on it.
                let asked = { *farewell_asked.borrow() };
                if asked {
                    let _ = timeout(FAREWELL, async {
                        tokio::select! {
                            _ = &mut work => {}
                            _ = goodbye.wait_for(|said| *said) => {}
                        }
                    })
                    .await;
                }
                Err(SshError::Cancelled)
            }
            end = &mut work => end,
        };
        let end = end.map_or_else(SessionEnd::Failed, SessionEnd::Exited);
        let _ = events.send(SessionEvent::Closed(end)).await;
    });

    Session::new(
        received,
        Box::new(Remote {
            input,
            summaries,
            folders,
            orders,
            stopped,
            size,
            answers,
            closing,
            farewell,
        }),
    )
}

/// What the check of a server key found.
#[derive(Default)]
struct Found {
    /// The key accepted for this connection, which rekeying must keep.
    key: Option<PublicKey>,
    unknown: bool,
    /// Another key than those recorded: what is asked about it, and the error
    /// if they are kept.
    changed: Option<(Question, SshError)>,
    refusal: Option<SshError>,
}

/// A connection the server received for a tunnel, waiting to be taken or
/// turned down.
pub(super) struct Incoming {
    pub channel: Channel<client::Msg>,
    /// The port of the server it came through.
    pub port: u32,
    pub reply: ChannelOpenHandle,
}

pub(super) struct Verifier {
    request: Arc<SshRequest>,
    index: usize,
    found: Arc<Mutex<Found>>,
    /// Where the forwarded connections go, for the connection of a tunnel that
    /// asks the server to listen.
    forwarded: Option<mpsc::UnboundedSender<Incoming>>,
    /// The agent lent to the server, once it was asked of a session.
    lent: Lent,
}

impl client::Handler for Verifier {
    type Error = russh::Error;

    /// Lets the key exchange go on for a trusted or unknown key: the user is
    /// asked about an unknown one before anything else is sent.
    async fn check_server_key(
        &mut self,
        presented: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = presented else {
            return Ok(false);
        };
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(accepted) = &found.key {
            return Ok(accepted.key_data() == key.key_data());
        }
        let hop = &self.request.route[self.index];
        let server = hop.address.to_string();
        let (known_hosts, host, port) = known(&self.request, hop);
        let verdict = known_hosts.check(host, port, key);
        let published = directory_keys(hop);
        // A revocation holds whatever the directory says.
        if !published.is_empty() && !matches!(verdict, Ok(HostKeyVerdict::Revoked { .. })) {
            let listed = published
                .iter()
                .any(|published| published.key_data() == key.key_data());
            found.refusal = (!listed).then(|| SshError::HostKeyNotInDirectory {
                server,
                fingerprint: fingerprint(key),
            });
            if listed {
                found.key = Some(key.clone());
            }
            return Ok(listed);
        }
        found.refusal = match verdict {
            Ok(HostKeyVerdict::Trusted) => None,
            Ok(HostKeyVerdict::Unknown) => {
                found.unknown = true;
                None
            }
            Ok(HostKeyVerdict::Changed { file, line }) => {
                let previous = known_hosts.recorded(host, port).unwrap_or_default();
                let question = Question::HostKeyChanged {
                    server: server.clone(),
                    algorithm: key.algorithm().to_string(),
                    fingerprint: fingerprint(key),
                    previous: previous.iter().map(fingerprint).collect(),
                    file: file.clone(),
                    line,
                };
                let error = SshError::HostKeyChanged {
                    server,
                    file,
                    line,
                    fingerprint: fingerprint(key),
                };
                found.changed = Some((question, error));
                None
            }
            Ok(HostKeyVerdict::Revoked { file, line }) => {
                Some(SshError::HostKeyRevoked { server, file, line })
            }
            Err(error) => Some(SshError::KnownHosts {
                reason: error.to_string(),
            }),
        };
        let trusted = found.refusal.is_none();
        if trusted {
            found.key = Some(key.clone());
        }
        Ok(trusted)
    }

    // A server may ask to open channels of its own: for a forwarded agent, a
    // display or a connection to this computer. `russh` accepts them unless
    // told otherwise; none was asked for here.

    async fn server_channel_open_session(
        &mut self,
        _channel: Channel<client::Msg>,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await
    }

    async fn server_channel_open_direct_tcpip(
        &mut self,
        _channel: Channel<client::Msg>,
        _host_to_connect: &str,
        _port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await
    }

    async fn server_channel_open_direct_streamlocal(
        &mut self,
        _channel: Channel<client::Msg>,
        _socket_path: &str,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<client::Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let Some(forwarded) = &self.forwarded else {
            return refuse(reply).await;
        };
        // The tunnel decides, once it knows which port it was given. A reply
        // dropped with a tunnel that ended turns the channel down.
        let _ = forwarded.send(Incoming {
            channel,
            port: connected_port,
            reply,
        });
        Ok(())
    }

    async fn server_channel_open_forwarded_streamlocal(
        &mut self,
        _channel: Channel<client::Msg>,
        _socket_path: &str,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: Channel<client::Msg>,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let Some(socket) = self.lent.get() else {
            return refuse(reply).await;
        };
        // Each channel is one conversation with the agent of this computer.
        let Ok(mut agent) = UnixStream::connect(socket).await else {
            return refuse(reply).await;
        };
        reply.accept().await;
        tokio::spawn(async move {
            let mut stream = channel.into_stream();
            // Ends with either side; the program on the server is told then.
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut agent).await;
        });
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        _channel: Channel<client::Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await
    }
}

/// The socket of the agent, when something answers there.
async fn answering(agent: Option<&Path>) -> Option<PathBuf> {
    let socket = agent?;
    UnixStream::connect(socket).await.ok()?;
    Some(socket.to_path_buf())
}

/// Turns down a channel the server wants to open.
async fn refuse(reply: ChannelOpenHandle) -> Result<(), russh::Error> {
    reply
        .reject(ChannelOpenFailure::AdministrativelyProhibited)
        .await;
    Ok(())
}

pub(super) fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// The keys the directory records for a hop, those that can be read.
fn directory_keys(hop: &Hop) -> Vec<PublicKey> {
    hop.directory_keys
        .iter()
        .filter_map(|line| PublicKey::from_openssh(line.trim()).ok())
        .collect()
}

/// The known hosts files of a hop, and the name it has in them.
fn known<'a>(request: &SshRequest, hop: &'a Hop) -> (KnownHosts, &'a str, u16) {
    let mut known_hosts = request.known_hosts.clone();
    if let Some(files) = &hop.known_hosts {
        known_hosts.read.clone_from(files);
    }
    match &hop.host_key_alias {
        Some(alias) => (known_hosts, alias, 22),
        None => (known_hosts, hop.address.host(), hop.address.port()),
    }
}

/// The time allowed to reach a hop.
pub(super) fn delay(request: &SshRequest, hop: &Hop) -> Duration {
    hop.connect_timeout.unwrap_or(request.connect_timeout)
}

/// The settings of one connection. The server is asked first for the kinds of
/// key already recorded for it, so that it presents one that can be compared.
/// `queued` bounds the messages kept for each channel before the connection
/// waits.
fn config(
    request: &SshRequest,
    hop: &Hop,
    queued: Option<usize>,
) -> Result<Arc<client::Config>, SshError> {
    let (known_hosts, host, port) = known(request, hop);
    let published = directory_keys(hop);
    let recorded = if published.is_empty() {
        known_hosts
            .algorithms(host, port)
            .map_err(|error| SshError::KnownHosts {
                reason: error.to_string(),
            })?
    } else {
        published.iter().map(PublicKey::algorithm).collect()
    };
    let same_kind = |a: &Algorithm, b: &Algorithm| {
        a == b || matches!((a, b), (Algorithm::Rsa { .. }, Algorithm::Rsa { .. }))
    };
    let mut preferred = Preferred::DEFAULT;
    let mut keys = preferred.key.into_owned();
    keys.sort_by_key(|offered| !recorded.iter().any(|known| same_kind(known, offered)));
    preferred.key = Cow::Owned(keys);
    let usual = client::Config::default();
    Ok(Arc::new(client::Config {
        channel_buffer_size: queued.unwrap_or(usual.channel_buffer_size),
        preferred,
        keepalive_interval: hop
            .keepalive
            .or(request.keepalive)
            .filter(|interval| !interval.is_zero()),
        keepalive_max: hop.keepalive_max.unwrap_or(3),
        nodelay: true,
        // A server stops once this much is unread: the usual 2 MiB bound a
        // link of 20 ms to 100 MiB/s, transfers included.
        window_size: 8 << 20,
        ..usual
    }))
}

/// Exchanges keys with a server over a stream, then settles whether to trust it.
async fn handshake<S>(
    request: &Arc<SshRequest>,
    index: usize,
    stream: S,
    asker: &mut Asker,
    last: Last,
) -> Result<Handle<Verifier>, SshError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let hop = &request.route[index];
    let server = hop.address.to_string();
    let found = Arc::new(Mutex::new(Found::default()));
    let verifier = Verifier {
        request: Arc::clone(request),
        index,
        found: Arc::clone(&found),
        forwarded: last.forwarded,
        lent: last.lent,
    };
    let settings = config(request, hop, last.queued)?;
    let connecting = client::connect_stream(settings, stream, verifier);
    let connected = timeout(delay(request, hop), connecting)
        .await
        .map_err(|_| SshError::TimedOut {
            server: server.clone(),
        })?;
    let (unknown, changed, trusted) = {
        let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(refusal) = found.refusal.take() {
            return Err(refusal);
        }
        (
            found.unknown.then(|| found.key.clone()).flatten(),
            found.changed.take(),
            found.key.clone(),
        )
    };
    let handle = connected.map_err(|error| SshError::Protocol {
        server: server.clone(),
        reason: error.to_string(),
    })?;
    let unknown_before = unknown.is_some();
    let changed_before = changed.is_some();
    if let Some(key) = unknown {
        let question = Question::HostKey {
            server: server.clone(),
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint(&key),
        };
        if !matches!(asker.ask(question).await, Ok(Answer::Accept)) {
            return Err(SshError::HostKeyRefused { server });
        }
        let (known_hosts, host, port) = known(request, hop);
        known_hosts
            .record(host, port, &key)
            .map_err(|error| SshError::KnownHosts {
                reason: error.to_string(),
            })?;
    }
    // Nothing was sent yet. A diagnosis only reports: it changes nothing.
    if let Some((question, kept)) = changed {
        if asker.traced() || !matches!(asker.ask(question).await, Ok(Answer::Accept)) {
            return Err(kept);
        }
        if let Some(key) = &trusted {
            let (known_hosts, host, port) = known(request, hop);
            known_hosts
                .replace(host, port, key)
                .map_err(|error| SshError::KnownHosts {
                    reason: error.to_string(),
                })?;
        }
    }
    if let Some(key) = trusted {
        let source = if unknown_before || changed_before {
            KeySource::Accepted
        } else if directory_keys(hop).is_empty() {
            KeySource::Recorded
        } else {
            KeySource::Directory
        };
        let step = Step::HostKey {
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint(&key),
            source,
        };
        asker.trace(step).await?;
    }
    Ok(handle)
}

async fn run(
    request: SshRequest,
    mut asker: Asker,
    driven: Driven,
) -> Result<Option<u32>, SshError> {
    let request = Arc::new(request);
    let lent = Lent::default();
    let last = Last {
        lent: Arc::clone(&lent),
        ..Last::default()
    };
    let handles = open_route(&request, &mut asker, last).await?;
    let (Some(handle), Some(hop)) = (handles.last(), request.route.last()) else {
        return Err(SshError::NoServer);
    };
    let apart = Apart {
        summary: request.summary,
        script: request.script.clone(),
        tmux_session: request.tmux_session.clone(),
        env: request.env.clone(),
        signals: request.signal_commands,
        delay: delay(&request, hop).min(APART_DELAY),
    };
    shell(handle, hop, &lent, &asker, driven, apart).await
}

/// The socket of the agent a server may reach: empty until lent.
pub(super) type Lent = Arc<OnceLock<PathBuf>>;

/// What sets the connection to the destination apart from those of the jump
/// hosts, for a tunnel or a session.
#[derive(Default)]
pub(super) struct Last {
    /// Where what it forwards goes.
    pub forwarded: Option<mpsc::UnboundedSender<Incoming>>,
    /// Messages kept for each of its channels, instead of the usual number.
    pub queued: Option<usize>,
    /// The agent the session may lend it.
    pub lent: Lent,
}

/// The step telling how long reaching a server took.
fn reached(since: Instant) -> Step {
    let millis = u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
    Step::Reached { millis }
}

/// Opens the account of every server of a route, in order.
pub(super) async fn open_route(
    request: &Arc<SshRequest>,
    asker: &mut Asker,
    mut last: Last,
) -> Result<Vec<Handle<Verifier>>, SshError> {
    // Each connection travels through the previous one, which must stay open.
    let mut handles: Vec<Handle<Verifier>> = Vec::new();
    for (index, hop) in request.route.iter().enumerate() {
        let own = if index + 1 == request.route.len() {
            std::mem::take(&mut last)
        } else {
            Last::default()
        };
        let server = hop.address.to_string();
        let progress = Progress::Connecting {
            server: server.clone(),
        };
        asker.tell(SessionEvent::Progress(progress)).await?;
        let target = Step::Target {
            server: server.clone(),
            user: hop.user.clone(),
            methods: hop.methods.clone(),
        };
        asker.trace(target).await?;
        let started = Instant::now();
        let (host, port) = (hop.address.host(), hop.address.port());
        let unreachable = |reason: String| SshError::Unreachable {
            server: server.clone(),
            reason,
        };
        let late = |_| SshError::TimedOut {
            server: server.clone(),
        };
        let mut handle = match handles.last() {
            None => {
                // A diagnosis tells a name apart from a server that is silent.
                if asker.traced() {
                    let resolving = tokio::net::lookup_host((host, port));
                    let addresses = timeout(delay(request, hop), resolving)
                        .await
                        .map_err(late)?
                        .map_err(|error| unreachable(error.to_string()))?
                        .map(|address| address.ip().to_string())
                        .collect();
                    asker.trace(Step::Resolved { addresses }).await?;
                }
                let socket = match &request.proxy {
                    Some(proxy) => through_proxy(request, hop, proxy, asker, &server).await?,
                    None => {
                        let socket = timeout(delay(request, hop), TcpStream::connect((host, port)))
                            .await
                            .map_err(late)?
                            .map_err(|error| unreachable(error.to_string()))?;
                        // Keystrokes must not wait for one another.
                        let _ = socket.set_nodelay(true);
                        socket
                    }
                };
                asker.trace(reached(started)).await?;
                handshake(request, index, socket, asker, own).await?
            }
            Some(previous) => {
                let opening =
                    previous.channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0);
                let channel = timeout(delay(request, hop), opening)
                    .await
                    .map_err(late)?
                    .map_err(|error| unreachable(error.to_string()))?;
                asker.trace(reached(started)).await?;
                handshake(request, index, channel.into_stream(), asker, own).await?
            }
        };
        let progress = Progress::Authenticating {
            server: server.clone(),
        };
        asker.tell(SessionEvent::Progress(progress)).await?;
        auth::authenticate(&mut handle, request, hop, asker).await?;
        handles.push(handle);
    }
    Ok(handles)
}

/// The passwords of a proxy asked for before the connection is given up.
const PROXY_ATTEMPTS: usize = 3;

/// Reaches the first server of a route through the proxy of the request. The
/// password of the proxy is that of the vault, else asked, and kept only once
/// the proxy has accepted it. The proxy resolves the name of the server.
async fn through_proxy(
    request: &SshRequest,
    hop: &Hop,
    proxy: &ProxySpec,
    asker: &mut Asker,
    server: &str,
) -> Result<TcpStream, SshError> {
    let unreachable = |reason: String| SshError::Unreachable {
        server: server.to_owned(),
        reason: format!("{proxy}: {reason}"),
    };
    let late = || SshError::TimedOut {
        server: server.to_owned(),
    };
    let id = SecretId::Password(proxy.account());
    let state = || {
        request
            .vault
            .as_ref()
            .map(|vault| vault.with(|vault| vault.state()))
    };
    let kept = || {
        request
            .vault
            .as_ref()
            .and_then(|vault| vault.with(|vault| vault.secret(&id)))
    };
    let mut known = proxy.user.as_ref().and_then(|_| kept());
    let mut retry = false;
    for _ in 0..PROXY_ATTEMPTS {
        let mut remember = None;
        let password = if proxy.user.is_none() {
            None
        } else if let Some(password) = known.take() {
            Some(password)
        } else {
            let question = Question::Password {
                account: format!("{} (proxy)", proxy.account()),
                retry,
                vault: state(),
            };
            match asker.ask(question).await? {
                Answer::Secret(password) => Some(password),
                Answer::Remember(password) => {
                    remember = Some(password.clone());
                    Some(password)
                }
                Answer::UseVault | Answer::VaultOpened => {
                    known = kept();
                    continue;
                }
                _ => return Err(unreachable("no password for the proxy".to_owned())),
            }
        };
        let mut socket = timeout(
            delay(request, hop),
            TcpStream::connect((proxy.host.as_str(), proxy.port)),
        )
        .await
        .map_err(|_| late())?
        .map_err(|error| unreachable(error.to_string()))?;
        // Keystrokes must not wait for one another.
        let _ = socket.set_nodelay(true);
        let opening = proxy_tunnel(
            &mut socket,
            proxy,
            password.as_ref().map(Secret::expose),
            hop.address.host(),
            hop.address.port(),
        );
        match timeout(delay(request, hop), opening)
            .await
            .map_err(|_| late())?
        {
            Ok(()) => {
                if let Some(password) = remember {
                    let saved = request.vault.as_ref().is_some_and(|vault| {
                        vault
                            .with(|vault| vault.remember(id.clone(), &password))
                            .is_ok()
                    });
                    if !saved {
                        asker
                            .tell(SessionEvent::Progress(Progress::SecretNotSaved))
                            .await?;
                    }
                }
                return Ok(socket);
            }
            Err(ProxyError::PasswordRefused) => retry = true,
            Err(ProxyError::NeedsAccount) => {
                return Err(unreachable(
                    "it asks for an account: add one to its address".to_owned(),
                ));
            }
            Err(error) => return Err(unreachable(error.to_string())),
        }
    }
    Err(unreachable("the password was refused".to_owned()))
}

/// The longest the summary of a machine, or the opening of its files, is waited
/// for.
const APART_DELAY: Duration = Duration::from_secs(10);
/// How long a connection stays open, once closed, to end a `tmux` session.
const FAREWELL: Duration = Duration::from_secs(5);

/// How long the closing of a channel opened apart is waited for.
const CLOSING: Duration = Duration::from_secs(1);

/// What a session does on channels apart from its shell.
struct Apart {
    /// Whether the summary of the machine is read on connecting.
    summary: bool,
    /// The lines typed in the shell once it is open.
    script: Vec<String>,
    /// The server whose `tmux` session the script resumes in.
    tmux_session: Option<String>,
    /// The variables asked of the server for the shell.
    env: Vec<(String, String)>,
    /// Whether the shell is made to signal its commands.
    signals: bool,
    delay: Duration,
}

/// Reads the summary of the machine on a channel of its own, within `delay` and
/// the size an answer may have. Nothing when the server refuses or answers
/// something else; what came whole is read even when the answer does not end.
async fn summarize(handle: &Handle<Verifier>, delay: Duration) -> Option<Summary> {
    let deadline = Instant::now() + delay;
    let left = || deadline.saturating_duration_since(Instant::now());
    let opened = timeout(left(), handle.channel_open_session()).await;
    let mut channel = opened.ok()?.ok()?;
    let mut answer = Vec::new();
    let heard = timeout(left(), async {
        channel.exec(true, summary::COMMAND).await.ok()?;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } => {
                    answer.extend_from_slice(&data);
                    if answer.len() >= summary::LARGEST {
                        break;
                    }
                }
                ChannelMsg::Failure => return None,
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
        Some(())
    })
    .await;
    // The server is not left waiting; closing is not waited for long either.
    let _ = timeout(CLOSING, channel.close()).await;
    if matches!(heard, Ok(None)) {
        return None;
    }
    summary::read(&answer)
}

/// Whether another client is attached to the `tmux` session of a server, asked
/// on a channel of its own within `delay`. Anything unexpected is a no.
async fn tmux_shared(handle: &Handle<Verifier>, server: &str, delay: Duration) -> bool {
    let mut answer = Vec::new();
    let heard = timeout(delay, async {
        let mut channel = handle.channel_open_session().await.ok()?;
        channel
            .exec(true, tmux::clients_command(server))
            .await
            .ok()?;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } if answer.len() < 4096 => {
                    answer.extend_from_slice(&data);
                }
                ChannelMsg::Failure => return None,
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
        let _ = timeout(CLOSING, channel.close()).await;
        Some(())
    })
    .await;
    matches!(heard, Ok(Some(()))) && tmux::is_attached(&String::from_utf8_lossy(&answer))
}

/// Ends the `tmux` session of a server if no other client is attached to it, on
/// a channel of its own within `delay`. Nothing is said of how it went.
async fn tmux_end(handle: &Handle<Verifier>, server: &str, delay: Duration) {
    let _ = timeout(delay, async {
        let mut channel = handle.channel_open_session().await.ok()?;
        channel.exec(true, tmux::end_command(server)).await.ok()?;
        while let Some(message) = channel.wait().await {
            if matches!(
                message,
                ChannelMsg::Eof | ChannelMsg::Close | ChannelMsg::ExitStatus { .. }
            ) {
                break;
            }
        }
        let _ = timeout(CLOSING, channel.close()).await;
        Some(())
    })
    .await;
}

/// Whether the account of the server has a shell to type the signals into, asked
/// on a channel of its own within `delay`. Anything unexpected is a no.
async fn shell_understood(handle: &Handle<Verifier>, delay: Duration) -> bool {
    let mut answer = Vec::new();
    let heard = timeout(delay, async {
        let mut channel = handle.channel_open_session().await.ok()?;
        channel.exec(true, shell_marks::ASK).await.ok()?;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } if answer.len() < 1024 => {
                    answer.extend_from_slice(&data);
                }
                ChannelMsg::Failure => return None,
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
        let _ = timeout(CLOSING, channel.close()).await;
        Some(())
    })
    .await;
    matches!(heard, Ok(Some(()))) && shell_marks::understood(&String::from_utf8_lossy(&answer))
}

/// Asks for the subsystem serving files on a channel, and waits for the reply.
async fn ask_for_files(channel: &mut Channel<client::Msg>) -> Result<(), FilesError> {
    let lost = |_| FilesError::Lost;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(lost)?;
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Success => return Ok(()),
            ChannelMsg::Failure => return Err(FilesError::Unavailable),
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    Err(FilesError::Lost)
}

/// Opens the files of the server on a channel of their own, within `delay`.
pub(super) async fn open_files(
    handle: &Handle<Verifier>,
    delay: Duration,
) -> Result<Files, FilesError> {
    let deadline = Instant::now() + delay;
    let left = || deadline.saturating_duration_since(Instant::now());
    let mut channel = match timeout(left(), handle.channel_open_session()).await {
        Ok(Ok(channel)) => channel,
        Ok(Err(russh::Error::ChannelOpenFailure(_))) => return Err(FilesError::Unavailable),
        Ok(Err(_)) | Err(_) => return Err(FilesError::Lost),
    };
    let asked = timeout(left(), ask_for_files(&mut channel)).await;
    if let Err(error) = asked.unwrap_or(Err(FilesError::Lost)) {
        let _ = timeout(CLOSING, channel.close()).await;
        return Err(error);
    }
    // Dropped, even unfinished, the files close their channel.
    let opening = Files::open(channel.into_stream(), Bounds::default());
    timeout(left(), opening)
        .await
        .unwrap_or(Err(FilesError::Lost))
}

/// Lists a folder on the file channel kept in `kept`, opened first when there is
/// none. A channel is kept only while its server answers as expected: one that
/// went silent, spoke nonsense or never ended an answer is closed.
async fn list_folder(
    handle: &Handle<Verifier>,
    kept: &mut Option<Files>,
    folder: &[u8],
    delay: Duration,
) -> Result<Listing, FilesError> {
    let files = match kept.take() {
        Some(files) => files,
        None => open_files(handle, delay).await?,
    };
    let found = files.list(folder).await;
    let sound = match &found {
        Ok(listing) => !listing.cut,
        Err(FilesError::Missing | FilesError::Denied | FilesError::Refused(_)) => true,
        Err(FilesError::Unavailable | FilesError::Lost | FilesError::Unreadable(_)) => false,
    };
    if sound {
        *kept = Some(files);
    }
    found
}

/// Runs the shell of the server until it ends.
async fn shell(
    handle: &Handle<Verifier>,
    hop: &Hop,
    lent: &Lent,
    asker: &Asker,
    driven: Driven,
    apart: Apart,
) -> Result<Option<u32>, SshError> {
    let Driven {
        mut input,
        mut sizes,
        mut summaries,
        mut folders,
        transfers,
        mut farewell,
        said,
    } = driven;
    let server = hop.address.to_string();
    let lost = |_| SshError::ConnectionLost {
        server: server.clone(),
    };
    let channel = handle.channel_open_session().await.map_err(lost)?;
    let size = *sizes.borrow_and_update();
    let (columns, rows) = (u32::from(size.columns), u32::from(size.rows));
    channel
        .request_pty(true, "xterm-256color", columns, rows, 0, 0, &[])
        .await
        .map_err(lost)?;
    if hop.forward_agent {
        let server = server.clone();
        let step = match answering(hop.agent.as_deref()).await {
            Some(socket) => {
                // Before the request: the server may come at once.
                let _ = lent.set(socket);
                channel.agent_forward(false).await.map_err(lost)?;
                Progress::AgentLent { server }
            }
            None => Progress::NoAgentToLend { server },
        };
        asker.tell(SessionEvent::Progress(step)).await?;
    }
    for (name, value) in &apart.env {
        let (name, value) = (name.as_str(), value.as_str());
        channel.set_env(false, name, value).await.map_err(lost)?;
    }
    channel.request_shell(true).await.map_err(lost)?;
    asker
        .tell(SessionEvent::Progress(Progress::Connected))
        .await?;

    let (mut reading, writing) = channel.split();
    // Reading and writing advance apart: a server busy writing may not read.
    // Told once the shell signals its commands, or will not: nothing else is
    // typed before.
    let (open, opened) = tokio::sync::oneshot::channel::<()>();
    let write = async {
        // Never sent to: its sender is dropped once the opening is over.
        let _ = opened.await;
        // Before the script attaches this session to that of `tmux`, so that
        // it does not count itself.
        if let Some(server) = &apart.tmux_session
            && tmux_shared(handle, server, apart.delay).await
        {
            let _ = asker.tell(SessionEvent::TmuxShared).await;
        }
        // The lines the user wrote for the opening, before anything typed. A
        // line carries no control character: the inventory refuses it.
        for line in &apart.script {
            let typed = format!("{}\r", line.replace(char::is_control, ""));
            if writing.data_bytes(typed.into_bytes()).await.is_err() {
                break;
            }
        }
        loop {
            let sent = tokio::select! {
                Some(bytes) = input.recv() => writing.data_bytes(bytes).await,
                Ok(()) = sizes.changed() => {
                    let size = *sizes.borrow_and_update();
                    let (columns, rows) = (u32::from(size.columns), u32::from(size.rows));
                    writing.window_change(columns, rows, 0, 0).await
                }
                else => break,
            };
            if sent.is_err() {
                break;
            }
        }
        // The reader tells how the session ended.
        std::future::pending::<()>().await;
    };
    let read = async {
        let mut ended = None;
        let wanted = apart.signals && shell_understood(handle, apart.delay).await;
        let mut opening = wanted.then(|| Opening::new(StdInstant::now()));
        // Dropped once the opening is over.
        let mut open = wanted.then_some(open);
        loop {
            let deadline = opening.as_ref().and_then(Opening::deadline);
            let message = match deadline {
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(StdInstant::now());
                    match timeout(left, reading.wait()).await {
                        Ok(message) => message,
                        Err(_) => {
                            let due = opening.as_mut().map(|o| o.due(StdInstant::now()));
                            match due {
                                Some(Due::Type) => {
                                    let line = format!("{}\r", shell_marks::LINE);
                                    let _ = writing.data_bytes(line.into_bytes()).await;
                                }
                                Some(Due::Show(held)) => {
                                    asker.tell(SessionEvent::Output(held)).await?;
                                    drop(open.take());
                                }
                                Some(Due::Nothing) | None => {}
                            }
                            continue;
                        }
                    }
                }
                None => reading.wait().await,
            };
            let Some(message) = message else {
                break;
            };
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    let mut data = data.to_vec();
                    if let Some(opening) = &mut opening {
                        data = opening.output(data, StdInstant::now());
                        if opening.done() {
                            drop(open.take());
                        }
                    }
                    if !data.is_empty() {
                        asker.tell(SessionEvent::Output(data)).await?;
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => ended = Some(Some(exit_status)),
                ChannelMsg::ExitSignal { .. } => ended = Some(None),
                ChannelMsg::Failure => {
                    return Err(SshError::Protocol {
                        server: server.clone(),
                        reason: "the server refused to open a shell".to_owned(),
                    });
                }
                ChannelMsg::Close => {
                    return Ok(ended.flatten());
                }
                _ => {}
            }
        }
        ended.ok_or_else(|| SshError::ConnectionLost {
            server: server.clone(),
        })
    };
    // Apart from both: the shell goes on meanwhile.
    let summaries = async {
        let tell = |asked| async move {
            let found = summarize(handle, apart.delay).await;
            // A session that is gone hears nothing.
            let _ = asker.tell(SessionEvent::Summary { found, asked }).await;
        };
        if apart.summary {
            tell(false).await;
        }
        while summaries.recv().await.is_some() {
            tell(true).await;
        }
        std::future::pending::<()>().await;
    };
    let files = async {
        let mut kept = None;
        while let Some(folder) = folders.recv().await {
            let found = list_folder(handle, &mut kept, &folder, apart.delay).await;
            let _ = asker.tell(SessionEvent::Folder { folder, found }).await;
        }
        std::future::pending::<()>().await;
    };
    let transfers = async {
        transfer::carry(handle, transfers, asker, apart.delay).await;
        std::future::pending::<()>().await;
    };
    // Asked when the session is closed on purpose, then ends the `tmux` session
    // before the connection goes.
    let goodbye = async {
        if farewell.wait_for(|asked| *asked).await.is_ok()
            && let Some(server) = &apart.tmux_session
        {
            tmux_end(handle, server, apart.delay).await;
        }
        let _ = said.send(true);
        std::future::pending::<()>().await;
    };
    tokio::select! {
        end = read => end,
        () = write => Ok(None),
        () = summaries => Ok(None),
        () = files => Ok(None),
        () = transfers => Ok(None),
        () = goodbye => Ok(None),
    }
}
