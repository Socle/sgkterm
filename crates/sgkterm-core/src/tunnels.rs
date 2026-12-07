// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Saved tunnels: what each forwards and through which server, and how a running
//! one is doing. A tunnel is only opened when asked.

use std::{
    fs,
    io::{self, Read},
    net::IpAddr,
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    files,
    inventory::{LoadError, ServerId},
    origin::Origin,
    recent::Destination,
    session::{Progress, SessionEnd, SessionEvent},
    ssh::{Forward, SshError, printable},
};

/// The version of the file.
const VERSION: u32 = 1;
/// A larger file is something else.
const LARGEST: u64 = 1024 * 1024;

/// A saved tunnel, or one written in the SSH configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    /// What designates a saved one, whatever its name; zero for the others.
    pub id: u64,
    /// Its name, unique among the saved ones whatever its case.
    pub name: String,
    /// The server it goes through.
    pub origin: Origin,
    /// What it forwards.
    pub forward: Forward,
}

/// A tunnel to be added or saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTunnel {
    /// Its name.
    pub name: String,
    /// The server it goes through.
    pub origin: Origin,
    /// What it forwards.
    pub forward: Forward,
}

/// Why a tunnel was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelError {
    /// This name cannot be used.
    BadName,
    /// Another tunnel bears it.
    NameTaken,
    /// A tunnel goes through a server.
    BadServer,
    /// The destination is not `host:port`.
    BadDestination,
    /// The address to listen on is none, or a proxy would listen beyond this
    /// computer.
    BadAddress,
    /// A port is between 0 and 65535.
    BadPort,
    /// The tunnel is gone.
    Gone,
}

/// What designates a tunnel of the screen.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TunnelKey {
    /// A saved one.
    Saved(u64),
    /// One of the SSH configuration: a host name and a rank among its
    /// forwardings.
    Configured(String, usize),
}

/// The address a tunnel asks to listen on beyond the computer it listens on,
/// which is confirmed before it opens.
pub fn exposed_address(forward: &Forward) -> Option<&str> {
    let bind = match forward {
        Forward::Local { bind, .. } | Forward::Remote { bind, .. } => bind.as_deref()?,
        Forward::Dynamic { .. } => return None,
    };
    let loopback = bind.eq_ignore_ascii_case("localhost")
        || bind
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    (!loopback).then_some(bind)
}

/// The tunnels saved, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnels {
    next_id: u64,
    list: Vec<Tunnel>,
}

impl Default for Tunnels {
    fn default() -> Self {
        Self {
            next_id: 1,
            list: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Local,
    Remote,
    Dynamic,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredTunnel {
    id: u64,
    name: String,
    server: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    jumps: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inventory: Option<ServerId>,
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    listen: Option<String>,
    port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host: Option<String>,
    #[serde(default, rename = "host-port", skip_serializing_if = "Option::is_none")]
    host_port: Option<u16>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default)]
    next_id: u64,
    #[serde(default, rename = "tunnel")]
    tunnels: Vec<StoredTunnel>,
}

/// Whether a text is what it seems, and can stand for a host.
fn is_host(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && !text.chars().any(char::is_whitespace)
        && printable(text) == text
}

/// A tunnel as it is kept, once checked.
fn checked(new: NewTunnel, id: u64) -> Result<Tunnel, TunnelError> {
    let name = new.name.trim();
    if name.is_empty() || printable(name) != name {
        return Err(TunnelError::BadName);
    }
    let Origin::Remote { typed, .. } = &new.origin else {
        return Err(TunnelError::BadServer);
    };
    let sound = |text: &str| printable(text) == text;
    if typed.server.trim().is_empty()
        || typed.server.starts_with('-')
        || ![&typed.server, &typed.jumps, &typed.key]
            .into_iter()
            .all(|text| sound(text))
    {
        return Err(TunnelError::BadServer);
    }
    if let Forward::Local {
        bind,
        host,
        host_port,
        ..
    }
    | Forward::Remote {
        bind,
        host,
        host_port,
        ..
    } = &new.forward
    {
        if bind.as_deref().is_some_and(|bind| !is_host(bind)) {
            return Err(TunnelError::BadAddress);
        }
        if !is_host(host) || *host_port == 0 {
            return Err(TunnelError::BadDestination);
        }
    }
    Ok(Tunnel {
        id,
        name: name.to_owned(),
        origin: new.origin,
        forward: new.forward,
    })
}

/// What a tunnel read from the file forwards, when its keys agree.
fn forward(stored: &StoredTunnel) -> Option<Forward> {
    let bind = stored.listen.clone();
    let port = stored.port;
    let destination = stored.host.clone().zip(stored.host_port);
    Some(match stored.kind {
        Kind::Local => {
            let (host, host_port) = destination?;
            Forward::Local {
                bind,
                port,
                host,
                host_port,
            }
        }
        Kind::Remote => {
            let (host, host_port) = destination?;
            Forward::Remote {
                bind,
                port,
                host,
                host_port,
            }
        }
        Kind::Dynamic => {
            let alone = bind.is_none() && stored.host.is_none() && stored.host_port.is_none();
            alone.then_some(Forward::Dynamic { port })?
        }
    })
}

fn stored(tunnel: &Tunnel) -> StoredTunnel {
    let (typed, inventory) = match &tunnel.origin {
        Origin::Remote { typed, server } => (typed.clone(), server.clone()),
        // None is kept: checked when added.
        Origin::Local => (Destination::new("", "", ""), None),
    };
    let (kind, listen, port, destination) = match &tunnel.forward {
        Forward::Local {
            bind,
            port,
            host,
            host_port,
        } => (Kind::Local, bind.clone(), *port, Some((host, *host_port))),
        Forward::Remote {
            bind,
            port,
            host,
            host_port,
        } => (Kind::Remote, bind.clone(), *port, Some((host, *host_port))),
        Forward::Dynamic { port } => (Kind::Dynamic, None, *port, None),
    };
    StoredTunnel {
        id: tunnel.id,
        name: tunnel.name.clone(),
        server: typed.server,
        jumps: typed.jumps,
        key: typed.key,
        inventory,
        kind,
        listen,
        port,
        host: destination.map(|(host, _)| host.clone()),
        host_port: destination.map(|(_, port)| port),
    }
}

impl Tunnels {
    /// Reads the file; its absence gives no tunnel. A file that cannot be read,
    /// or comes from a newer version, is an error: it must not be written over.
    pub fn load(file: &Path) -> Result<Self, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let damaged = |reason: &str| LoadError::Damaged(reason.to_owned());
        let mut content = String::new();
        match fs::File::open(file) {
            Ok(opened) => {
                let length = opened
                    .take(LARGEST + 1)
                    .read_to_string(&mut content)
                    .map_err(unreadable)?;
                if length as u64 > LARGEST {
                    return Err(damaged("the file is too large"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(unreadable(error)),
        }
        let wrong = |error: toml::de::Error| LoadError::Damaged(error.message().to_owned());
        // A newer file may hold what this version cannot even read.
        let table: toml::Table = toml::from_str(&content).map_err(wrong)?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        if version.is_some_and(|version| version > i64::from(VERSION)) {
            return Err(LoadError::Newer);
        }
        let read: Stored = toml::from_str(&content).map_err(wrong)?;
        if read.version != VERSION {
            return Err(damaged("unknown version"));
        }
        let mut tunnels = Self {
            next_id: read.next_id.max(1),
            list: Vec::new(),
        };
        for one in read.tunnels {
            let usable = || damaged("a tunnel cannot be used");
            let new = NewTunnel {
                forward: forward(&one).ok_or_else(usable)?,
                name: one.name,
                origin: Origin::Remote {
                    typed: Destination::new(&one.server, &one.jumps, &one.key),
                    server: one.inventory,
                },
            };
            let tunnel = checked(new, one.id).map_err(|_| usable())?;
            if tunnels.get(tunnel.id).is_some() || tunnels.taken(&tunnel) {
                return Err(damaged("a tunnel is given twice"));
            }
            tunnels.next_id = tunnels.next_id.max(tunnel.id.saturating_add(1));
            tunnels.insert(tunnel);
        }
        Ok(tunnels)
    }

    /// Writes the file, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let written = Stored {
            version: VERSION,
            next_id: self.next_id,
            tunnels: self.list.iter().map(stored).collect(),
        };
        let text = toml::to_string(&written).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }

    /// The tunnels, by name.
    pub fn all(&self) -> &[Tunnel] {
        &self.list
    }

    /// The tunnel an identifier designates.
    pub fn get(&self, id: u64) -> Option<&Tunnel> {
        self.list.iter().find(|tunnel| tunnel.id == id)
    }

    fn taken(&self, tunnel: &Tunnel) -> bool {
        self.list.iter().any(|other| {
            other.id != tunnel.id && other.name.to_lowercase() == tunnel.name.to_lowercase()
        })
    }

    fn insert(&mut self, tunnel: Tunnel) {
        let key = tunnel.name.to_lowercase();
        let rank = self
            .list
            .partition_point(|other| other.name.to_lowercase() < key);
        self.list.insert(rank, tunnel);
    }

    /// Keeps a new tunnel, and says what designates it.
    pub fn add(&mut self, new: NewTunnel) -> Result<u64, TunnelError> {
        let id = self.next_id;
        let tunnel = checked(new, id)?;
        if self.taken(&tunnel) {
            return Err(TunnelError::NameTaken);
        }
        self.next_id = id.saturating_add(1);
        self.insert(tunnel);
        Ok(id)
    }

    /// Saves a tunnel anew.
    pub fn update(&mut self, id: u64, new: NewTunnel) -> Result<(), TunnelError> {
        let tunnel = checked(new, id)?;
        if self.get(id).is_none() {
            return Err(TunnelError::Gone);
        }
        if self.taken(&tunnel) {
            return Err(TunnelError::NameTaken);
        }
        self.remove(id);
        self.insert(tunnel);
        Ok(())
    }

    /// Removes a tunnel.
    pub fn remove(&mut self, id: u64) -> Option<Tunnel> {
        let rank = self.list.iter().position(|tunnel| tunnel.id == id)?;
        Some(self.list.remove(rank))
    }
}

/// How a tunnel is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum State {
    /// Its connection is opening.
    #[default]
    Connecting,
    /// It listens on this port.
    Listening(u16),
    /// The user stopped it.
    Stopped,
    /// It failed, or its connection was lost.
    Failed(SshError),
}

/// What is known of a tunnel started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// Where it is.
    pub state: State,
    /// The last destination it could not reach.
    pub unreachable: Option<String>,
}

impl Activity {
    /// Takes account of what its session says; says whether something shown
    /// may have changed.
    pub fn follow(&mut self, event: &SessionEvent) -> bool {
        match event {
            SessionEvent::Progress(Progress::Connecting { .. }) => {
                self.state = State::Connecting;
            }
            SessionEvent::Progress(Progress::Listening { port }) => {
                self.state = State::Listening(*port);
            }
            SessionEvent::Progress(Progress::ForwardFailed { destination }) => {
                self.unreachable = Some(destination.clone());
            }
            SessionEvent::Closed(end) => {
                self.state = match end {
                    SessionEnd::Failed(SshError::Cancelled) | SessionEnd::Exited(_) => {
                        State::Stopped
                    }
                    SessionEnd::Failed(error) => State::Failed(error.clone()),
                };
            }
            SessionEvent::Progress(_)
            | SessionEvent::TmuxShared
            | SessionEvent::Output(_)
            | SessionEvent::Summary { .. }
            | SessionEvent::Folder { .. }
            | SessionEvent::Transfer { .. }
            | SessionEvent::Question { .. } => {
                return false;
            }
        }
        true
    }

    /// Whether the tunnel is open or opening.
    pub fn is_active(&self) -> bool {
        matches!(self.state, State::Connecting | State::Listening(_))
    }
}
