// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tunnels: a connection without a shell, forwarding ports one way or the other.
//!
//! Each tunnel has a connection of its own: closing it, or seeing it stuck,
//! touches no session and no other tunnel.

use std::{io, sync::Arc, time::Duration};

use russh::{
    Channel, ChannelMsg, ChannelOpenFailure,
    client::{self, Handle},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, tcp::OwnedWriteHalf},
    sync::mpsc,
    task::JoinSet,
    time::{interval, timeout},
};

use super::{
    Delegation, SshError, SshRequest,
    client::{Asker, Incoming, Last, Verifier, open_route, session},
    socks::{self, Status},
};
use crate::{
    session::{Progress, Session, SessionEvent},
    terminal::TerminalSize,
};

/// How long a connection may take nothing of what is sent to it, by default.
const PATIENCE: Duration = Duration::from_secs(15);
/// How long a client of the proxy may take to say where it goes.
const GREETING: Duration = Duration::from_secs(30);
/// Most connections a tunnel relays at once: each holds buffers.
const MOST: usize = 128;
/// How often the connection of a tunnel is looked at.
const LOOK: Duration = Duration::from_millis(250);
/// Most bytes read from a connection at once.
const CHUNK: usize = 32 * 1024;
/// What a server sends on a relayed connection before it is read: the usual
/// 2 MiB, not the window of a terminal or of a transfer, which `MOST`
/// connections would each be able to hold.
const WINDOW: u32 = 2 << 20;

/// What a tunnel forwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forward {
    /// A port of this computer to a destination seen from the server.
    Local {
        /// The address listened on; the loopback addresses when absent.
        bind: Option<String>,
        /// The port listened on; any free one when zero.
        port: u16,
        /// The destination.
        host: String,
        /// Its port.
        host_port: u16,
    },
    /// A port of the server to a destination seen from this computer.
    Remote {
        /// The address the server is asked to listen on; its loopback when
        /// absent.
        bind: Option<String>,
        /// The port of the server; any free one when zero.
        port: u16,
        /// The destination.
        host: String,
        /// Its port.
        host_port: u16,
    },
    /// A SOCKS proxy on this computer, whose destinations the server reaches.
    Dynamic {
        /// The port listened on, on the loopback addresses only; any free one
        /// when zero.
        port: u16,
    },
}

/// What it takes to open a tunnel.
#[derive(Debug, Clone)]
pub struct TunnelRequest {
    /// How to open the connection.
    pub ssh: SshRequest,
    /// What to forward.
    pub forward: Forward,
    /// How long a relayed connection may take nothing before it is given up, so
    /// that it does not hold back the others.
    pub patience: Duration,
}

impl TunnelRequest {
    /// A tunnel along a route. Its connection never delegates the ticket.
    pub fn new(mut ssh: SshRequest, forward: Forward) -> Self {
        for hop in &mut ssh.route {
            hop.delegation = Delegation::Never;
        }
        Self {
            ssh,
            forward,
            patience: PATIENCE,
        }
    }
}

/// `host:port`, as shown.
fn written(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// How many free ports are tried before giving up.
const FREE_PORT_TRIES: usize = 8;

/// Listens on an address of this computer, or on both loopback addresses, and
/// says the port.
async fn listen(bind: Option<&str>, port: u16) -> Result<(Vec<TcpListener>, u16), SshError> {
    listen_with(bind, port, |port| TcpListener::bind(("::1", port))).await
}

/// [`listen`], `second` opening the port of the second loopback address.
async fn listen_with<F: Future<Output = io::Result<TcpListener>>>(
    bind: Option<&str>,
    requested: u16,
    mut second: impl FnMut(u16) -> F,
) -> Result<(Vec<TcpListener>, u16), SshError> {
    let first = bind.unwrap_or("127.0.0.1");
    let refused = |address: &str, port: u16, error: io::Error| SshError::CannotListen {
        address: written(address, port),
        reason: error.to_string(),
    };
    // Held until the end, so that the system does not give a refused port again.
    let mut held = Vec::new();
    loop {
        let listener = TcpListener::bind((first, requested))
            .await
            .map_err(|error| refused(first, requested, error))?;
        let port = listener
            .local_addr()
            .map_err(|error| refused(first, requested, error))?
            .port();
        if bind.is_some() {
            return Ok((vec![listener], port));
        }
        match second(port).await {
            Ok(other) => return Ok((vec![listener, other], port)),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                // Another program there would receive what is meant for the
                // tunnel. A free port was asked for: another one will do.
                held.push(listener);
                if requested != 0 || held.len() == FREE_PORT_TRIES {
                    return Err(refused("::1", port, error));
                }
            }
            // A computer without that address listens on the first only.
            Err(_) => return Ok((vec![listener], port)),
        }
    }
}

/// What a connection relayed by a tunnel works with.
#[derive(Clone)]
struct Relay {
    /// The connections of the route, the server being the last.
    handles: Arc<Vec<Handle<Verifier>>>,
    /// Destinations that could not be reached.
    failures: mpsc::UnboundedSender<String>,
    patience: Duration,
}

impl Relay {
    fn failed(&self, destination: String) {
        let _ = self.failures.send(destination);
    }

    /// A channel to a destination seen from the server.
    async fn open(
        &self,
        host: &str,
        port: u16,
        from: u16,
    ) -> Result<Channel<client::Msg>, russh::Error> {
        let Some(handle) = self.handles.last() else {
            return Err(russh::Error::Disconnect);
        };
        handle
            .channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", u32::from(from))
            .await
    }

    /// Relays a connection of this computer to a destination.
    async fn local(self, mut socket: TcpStream, host: String, port: u16) {
        let from = socket.peer_addr().map_or(0, |peer| peer.port());
        match self.open(&host, port, from).await {
            Ok(channel) => relay(channel, socket, self.patience).await,
            Err(_) => {
                self.failed(written(&host, port));
                let _ = socket.shutdown().await;
            }
        }
    }

    /// Serves a client of the proxy.
    async fn proxy(self, mut socket: TcpStream) {
        let asked = timeout(GREETING, socks::accept(&mut socket)).await;
        let Ok(Ok(Some((host, port)))) = asked else {
            return;
        };
        let from = socket.peer_addr().map_or(0, |peer| peer.port());
        match self.open(&host, port, from).await {
            Ok(channel) => {
                if socks::reply(&mut socket, Status::Done).await.is_ok() {
                    relay(channel, socket, self.patience).await;
                }
            }
            Err(error) => {
                self.failed(written(&host, port));
                let status = match error {
                    russh::Error::ChannelOpenFailure(
                        ChannelOpenFailure::AdministrativelyProhibited,
                    ) => Status::Forbidden,
                    _ => Status::Refused,
                };
                let _ = socks::reply(&mut socket, status).await;
            }
        }
    }

    /// Relays a connection the server received to a destination of this
    /// computer.
    async fn remote(self, incoming: Incoming, host: String, port: u16) {
        match TcpStream::connect((host.as_str(), port)).await {
            Ok(socket) => {
                incoming.reply.accept().await;
                relay(incoming.channel, socket, self.patience).await;
            }
            Err(_) => {
                self.failed(written(&host, port));
                incoming
                    .reply
                    .reject(ChannelOpenFailure::ConnectFailed)
                    .await;
            }
        }
    }
}

/// Writes everything to a connection, unless it takes nothing for too long.
async fn written_in_time(socket: &mut OwnedWriteHalf, mut data: &[u8], patience: Duration) -> bool {
    while !data.is_empty() {
        match timeout(patience, socket.write(data)).await {
            Ok(Ok(sent @ 1..)) => data = &data[sent..],
            _ => return false,
        }
    }
    true
}

/// Copies both ways until the channel closes. A connection that takes nothing of
/// what the server sends is given up: it would hold its window of memory, and one
/// of the `MOST` places, for as long as the tunnel lasts.
async fn relay(channel: Channel<client::Msg>, socket: TcpStream, patience: Duration) {
    let (mut from_server, to_server) = channel.split();
    let (mut from_socket, mut to_socket) = socket.into_split();
    {
        let upward = async {
            let mut buffer = vec![0; CHUNK];
            while let Ok(length @ 1..) = from_socket.read(&mut buffer).await {
                if to_server.data(&buffer[..length]).await.is_err() {
                    return;
                }
            }
            let _ = to_server.eof().await;
        };
        // Owns the queue of the channel: once it ends, nothing waits on it.
        let downward = async move {
            while let Some(message) = from_server.wait().await {
                match message {
                    ChannelMsg::Data { data } => {
                        if !written_in_time(&mut to_socket, &data, patience).await {
                            return;
                        }
                    }
                    ChannelMsg::Eof => {
                        let _ = to_socket.shutdown().await;
                    }
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            let _ = to_socket.shutdown().await;
        };
        tokio::pin!(upward, downward);
        let mut sent = false;
        loop {
            tokio::select! {
                () = &mut downward => break,
                () = &mut upward, if !sent => sent = true,
            }
        }
    }
    let _ = to_server.close().await;
}

/// Opens a tunnel. It reports through the events of the session: the questions
/// of its connection, the port listening, then what cannot be reached. Closing
/// the session stops it.
pub fn tunnel(request: TunnelRequest) -> Session {
    // A tunnel has no terminal.
    session(TerminalSize::new(80, 24), |asker, _| run(request, asker))
}

async fn run(request: TunnelRequest, mut asker: Asker) -> Result<Option<u32>, SshError> {
    let TunnelRequest {
        ssh,
        forward,
        patience,
    } = request;
    let ssh = Arc::new(ssh);
    // A port that cannot be listened on is said before anything is asked.
    let (listeners, mut listening) = match &forward {
        Forward::Local { bind, port, .. } => listen(bind.as_deref(), *port).await?,
        Forward::Dynamic { port } => listen(None, *port).await?,
        Forward::Remote { port, .. } => (Vec::new(), *port),
    };
    let (received, mut incoming) = mpsc::unbounded_channel();
    // Only the tunnel that asks the server to listen takes what it forwards.
    let forwarded = matches!(forward, Forward::Remote { .. }).then_some(received);
    let last = Last {
        forwarded,
        window: Some(WINDOW),
        ..Last::default()
    };
    let handles = Arc::new(open_route(&ssh, &mut asker, last).await?);
    let server = ssh
        .route
        .last()
        .map(|hop| hop.address.to_string())
        .ok_or(SshError::NoServer)?;
    let handle = handles.last().ok_or(SshError::NoServer)?;
    if let Forward::Remote { bind, port, .. } = &forward {
        let address = bind.as_deref().unwrap_or("localhost");
        let given = handle
            .tcpip_forward(address, u32::from(*port))
            .await
            .map_err(|_| SshError::ForwardRefused {
                server: server.clone(),
            })?;
        // A server only answers a port when none was named.
        if *port == 0 {
            listening = u16::try_from(given).unwrap_or(0);
        }
    }
    asker
        .tell(SessionEvent::Progress(Progress::Listening {
            port: listening,
        }))
        .await?;

    let (failures, mut failed) = mpsc::unbounded_channel();
    let relay = Relay {
        handles: Arc::clone(&handles),
        failures,
        patience,
    };
    // One task accepts for each listener, so that none waits for another.
    let (accepted, mut accepting) = mpsc::channel(1);
    let mut tasks = JoinSet::new();
    let mut accepters = JoinSet::new();
    for listener in listeners {
        let accepted = accepted.clone();
        accepters.spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((socket, _)) => {
                        if accepted.send(socket).await.is_err() {
                            break;
                        }
                    }
                    // Too many files open, for instance: it may pass.
                    Err(_) => tokio::time::sleep(LOOK).await,
                }
            }
        });
    }
    let mut look = interval(LOOK);
    loop {
        tokio::select! {
            Some(socket) = accepting.recv() => {
                if tasks.len() >= MOST {
                    continue;
                }
                match &forward {
                    Forward::Local { host, host_port, .. } => {
                        tasks.spawn(relay.clone().local(socket, host.clone(), *host_port));
                    }
                    Forward::Dynamic { .. } => {
                        tasks.spawn(relay.clone().proxy(socket));
                    }
                    Forward::Remote { .. } => {}
                }
            }
            Some(channel) = incoming.recv() => {
                match &forward {
                    // Only what comes through the port asked for.
                    Forward::Remote { host, host_port, .. }
                        if channel.port == u32::from(listening) && tasks.len() < MOST =>
                    {
                        tasks.spawn(relay.clone().remote(channel, host.clone(), *host_port));
                    }
                    _ => {
                        let prohibited = ChannelOpenFailure::AdministrativelyProhibited;
                        channel.reply.reject(prohibited).await;
                    }
                }
            }
            Some(destination) = failed.recv() => {
                let step = Progress::ForwardFailed { destination };
                asker.tell(SessionEvent::Progress(step)).await?;
            }
            Some(_) = tasks.join_next() => {}
            _ = look.tick() => {
                if handles.iter().any(Handle::is_closed) {
                    return Err(SshError::ConnectionLost { server });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use tokio::net::TcpListener;

    use super::{SshError, listen_with};

    fn taken() -> io::Error {
        io::Error::from(io::ErrorKind::AddrInUse)
    }

    /// The port the system gave on the first address may be held on the second.
    #[tokio::test]
    async fn a_free_port_is_sought_until_both_addresses_take_it() {
        let mut asked = Vec::new();
        let (listeners, port) = listen_with(None, 0, |port| {
            asked.push(port);
            let answer = if asked.len() < 3 {
                Err(taken())
            } else {
                std::net::TcpListener::bind(("127.0.0.1", 0))
            };
            async { TcpListener::from_std(answer.and_then(nonblocking)?) }
        })
        .await
        .unwrap();
        assert_eq!(asked.len(), 3);
        assert_eq!(listeners.len(), 2);
        assert_eq!(asked[2], port);
        // Refused ports stay held until one is found, so none is given twice.
        assert!(asked[0] != asked[1] && asked[1] != asked[2] && asked[0] != asked[2]);
    }

    #[tokio::test]
    async fn the_search_for_a_free_port_ends() {
        let mut asked = 0;
        let refused = listen_with(None, 0, |_| {
            asked += 1;
            async { Err(taken()) }
        })
        .await;
        assert!(matches!(refused, Err(SshError::CannotListen { .. })));
        assert_eq!(asked, 8);
    }

    /// A port written by the user is never traded for another.
    #[tokio::test]
    async fn a_chosen_port_held_on_the_second_address_is_refused_at_once() {
        let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let mut asked = 0;
        let refused = listen_with(None, port, |_| {
            asked += 1;
            async { Err(taken()) }
        })
        .await;
        assert!(matches!(refused, Err(SshError::CannotListen { .. })));
        assert_eq!(asked, 1);
    }

    fn nonblocking(listener: std::net::TcpListener) -> io::Result<std::net::TcpListener> {
        listener.set_nonblocking(true)?;
        Ok(listener)
    }
}
