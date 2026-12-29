// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SSH sessions, with `russh`.
//!
//! A session asks its questions, about a server key or a secret, as events; the
//! interface answers them through [`Session::answer`](crate::session::Session::answer).

use crate::vault::SecretId;
use std::{
    fmt,
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    time::Duration,
};

use zeroize::Zeroizing;

use crate::{
    ServerAddress,
    vault::{SharedVault, VaultState},
};

mod auth;
mod client;
mod config;
mod forward;
mod kerberos;
mod known_hosts;
mod proxy;
mod route;
mod socks;
mod transfer;
mod turns;

pub use client::{connect, diagnose, execute};
pub(crate) use config::HostRefusal;
pub use config::{ConfigError, SshConfig};
pub use forward::{Forward, TunnelRequest, tunnel};
pub use kerberos::{Delegation, KerberosFailure};
pub(crate) use known_hosts::matches_pattern;
pub use known_hosts::{HostKeyVerdict, KnownHosts, KnownHostsError};
pub use proxy::{BadProxy, ProxyError, ProxyKind, ProxySpec, proxy_tunnel};
pub use route::{
    Applied, Defaults, Opening, RouteError, Setting, SettingOrigin, agent_socket, applied,
    destination, destination_as, needs_ticket, route,
};
pub(crate) use route::{ordered_groups, split_port};
pub use turns::PasswordTurns;

/// Longest text from outside shown to the user.
const LONGEST: usize = 500;

/// Whether a character is no reversal of the reading order, which would make
/// a text read other than it is written.
pub fn reads_as_text(c: char) -> bool {
    !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A text coming from a server, made safe to show: without control characters,
/// which a terminal would obey, nor characters reversing the reading order, and
/// of a bounded length.
pub fn printable(text: &str) -> String {
    text.chars()
        .filter(|&c| !c.is_control() && reads_as_text(c))
        .take(LONGEST)
        .collect()
}

/// A way of proving who the user is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// A Kerberos ticket.
    Kerberos,
    /// A key, held by an agent or read from a file.
    PublicKey,
    /// Questions asked by the server.
    KeyboardInteractive,
    /// A password.
    Password,
}

impl Method {
    /// Every method, in the order they are tried unless something says
    /// otherwise.
    pub const USUAL: [Self; 4] = [
        Self::Kerberos,
        Self::PublicKey,
        Self::KeyboardInteractive,
        Self::Password,
    ];
}

/// One server of a route, and how to open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// Account on the server.
    pub user: String,
    /// Where the server is.
    pub address: ServerAddress,
    /// A private key file named by the user, offered before any other key.
    pub chosen_key: Option<PathBuf>,
    /// Private key files to try after those of the agent, in order; absent ones
    /// are skipped.
    pub identity_files: Vec<PathBuf>,
    /// Socket of an SSH agent.
    pub agent: Option<PathBuf>,
    /// Methods to try, in order.
    pub methods: Vec<Method>,
    /// Whether the server receives the Kerberos ticket.
    pub delegation: Delegation,
    /// Whether the server may use the keys of `agent` while the session lasts.
    /// Only the destination of a session is ever lent it.
    pub forward_agent: bool,
    /// Offer only the keys of `identity_files`, even if the agent holds others.
    pub identities_only: bool,
    /// The keys the directory records for this server, as it writes them. When
    /// one can be read, only those are trusted.
    pub directory_keys: Vec<String>,
    /// Name of the server in the known hosts files, instead of its address.
    pub host_key_alias: Option<String>,
    /// Known hosts files read for this server, instead of those of the request.
    pub known_hosts: Option<Vec<PathBuf>>,
    /// Time allowed to reach this server, instead of that of the request.
    pub connect_timeout: Option<Duration>,
    /// Interval of the keepalive messages, instead of that of the request; zero
    /// sends none.
    pub keepalive: Option<Duration>,
    /// Unanswered keepalive messages after which the connection is lost.
    pub keepalive_max: Option<usize>,
    /// The name of the configuration file this server was chosen by.
    pub alias: Option<String>,
    /// Options of the configuration file that apply but are not honoured.
    pub ignored: Vec<String>,
    /// Passwords of the inventory to look for in the vault when the account on
    /// this server has none of its own, the nearest first.
    pub shared: Vec<SecretId>,
    /// The password of `sudo` of the account on any server, when its scope
    /// reaches this one. Never offered to log in.
    pub sudo: Option<SecretId>,
}

impl Hop {
    /// A server opened with every method, without key file nor agent.
    pub fn new(user: impl Into<String>, address: ServerAddress) -> Self {
        let user = user.into();
        Self {
            sudo: Some(SecretId::Sudo(user.clone())),
            user,
            address,
            chosen_key: None,
            identity_files: Vec::new(),
            agent: None,
            methods: Method::USUAL.to_vec(),
            delegation: Delegation::Never,
            forward_agent: false,
            identities_only: false,
            directory_keys: Vec::new(),
            host_key_alias: None,
            known_hosts: None,
            connect_timeout: None,
            keepalive: None,
            keepalive_max: None,
            alias: None,
            ignored: Vec::new(),
            shared: Vec::new(),
        }
    }

    /// `account@server`.
    pub fn account(&self) -> String {
        format!("{}@{}", self.user, self.address)
    }
}

/// What it takes to open a session.
#[derive(Debug, Clone)]
pub struct SshRequest {
    /// The jump hosts in the order they are crossed, then the server.
    pub route: Vec<Hop>,
    /// Where server keys are recorded.
    pub known_hosts: KnownHosts,
    /// Time allowed to reach each server, user's answers excluded.
    pub connect_timeout: Duration,
    /// Interval of the messages keeping the connection alive.
    pub keepalive: Option<Duration>,
    /// Where secrets are looked for and kept.
    pub vault: Option<SharedVault>,
    /// Name of the Kerberos ticket cache to use, instead of the one the
    /// computer designates.
    pub ticket_cache: Option<String>,
    /// Shared between the sessions of an application, so that the kept passwords
    /// of one account name are tried one at a time.
    pub kept_passwords: PasswordTurns,
    /// Whether a session reads the summary of the machine once connected.
    pub summary: bool,
    /// Lines typed in the shell as soon as it is open, in order.
    pub script: Vec<String>,
    /// The name of the server whose `tmux` session the script resumes in: the
    /// clients attached to it are looked at before the script runs.
    pub tmux_session: Option<String>,
    /// The variables the server is asked to set for the shell. It takes those
    /// it accepts and says nothing of the others.
    pub env: Vec<(String, String)>,
    /// Whether the shell is made to signal its commands, when the account has
    /// one that can.
    pub signal_commands: bool,
    /// The proxy the first connection goes through.
    pub proxy: Option<ProxySpec>,
}

impl SshRequest {
    /// A request with the usual delays.
    pub fn new(route: Vec<Hop>, known_hosts: KnownHosts) -> Self {
        Self {
            route,
            known_hosts,
            connect_timeout: Duration::from_secs(20),
            keepalive: Some(Duration::from_secs(30)),
            vault: None,
            ticket_cache: None,
            kept_passwords: PasswordTurns::default(),
            summary: false,
            script: Vec::new(),
            tmux_session: None,
            env: Vec::new(),
            signal_commands: false,
            proxy: None,
        }
    }
}

/// Where the trust in the key of a server comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// A known hosts file records it.
    Recorded,
    /// The directory records it.
    Directory,
    /// The user accepted it just now.
    Accepted,
}

/// Where a key offered to a server comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyPlace {
    /// The SSH agent holds it.
    Agent,
    /// It is read from this file.
    File(PathBuf),
}

/// A step of a connection being diagnosed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A server of the route is about to be reached.
    Target {
        /// The server.
        server: String,
        /// The account.
        user: String,
        /// The methods that will be tried, in order.
        methods: Vec<Method>,
    },
    /// The name of the first server gave these addresses.
    Resolved {
        /// The addresses.
        addresses: Vec<String>,
    },
    /// The server answers.
    Reached {
        /// Time taken to reach it.
        millis: u64,
    },
    /// Its key is trusted.
    HostKey {
        /// The kind of key.
        algorithm: String,
        /// Its fingerprint.
        fingerprint: String,
        /// Why it is trusted.
        source: KeySource,
    },
    /// The methods the server offers.
    Offered {
        /// As the protocol names them.
        methods: Vec<String>,
    },
    /// A method is tried.
    Trying {
        /// The method.
        method: Method,
    },
    /// The agent that holds the keys offered: none when there is none to ask,
    /// or one that does not answer.
    Agent {
        /// Its socket; none when no agent is to be asked.
        socket: Option<PathBuf>,
        /// How many keys it holds; none when it does not answer.
        keys: Option<usize>,
    },
    /// A key is offered to the server.
    Key {
        /// The kind of key.
        algorithm: String,
        /// Its fingerprint.
        fingerprint: String,
        /// Where it comes from.
        place: KeyPlace,
    },
    /// The server did not accept it.
    Refused {
        /// The method.
        method: Method,
    },
    /// It accepted it, and asks for another one too.
    Partial {
        /// The method.
        method: Method,
    },
    /// The account is open.
    Opened {
        /// What opened it; none when the server asks nothing.
        method: Option<Method>,
    },
}

impl Step {
    /// What names this kind of step.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Target { .. } => "target",
            Self::Resolved { .. } => "resolved",
            Self::Reached { .. } => "reached",
            Self::HostKey { .. } => "host-key",
            Self::Offered { .. } => "offered",
            Self::Trying { .. } => "trying",
            Self::Agent { .. } => "agent",
            Self::Key { .. } => "key",
            Self::Refused { .. } => "refused",
            Self::Partial { .. } => "partial",
            Self::Opened { .. } => "opened",
        }
    }
}

/// A secret typed by the user, erased from memory once dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// The secret itself, to be handed to what needs it and nowhere else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(secret: String) -> Self {
        Self(Zeroizing::new(secret))
    }
}

impl From<&str> for Secret {
    fn from(secret: &str) -> Self {
        secret.to_owned().into()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(…)")
    }
}

/// A question of the server, to be shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The text of the question.
    pub text: String,
    /// Whether the answer may be shown while typed.
    pub echo: bool,
}

/// What a session needs from the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Whether to replace the keys recorded for a server by the one it now
    /// presents. Only [`Answer::Accept`] does.
    HostKeyChanged {
        /// The server.
        server: String,
        /// Algorithm of the presented key.
        algorithm: String,
        /// Its fingerprint.
        fingerprint: String,
        /// Fingerprints of the recorded keys.
        previous: Vec<String>,
        /// File holding the first of them.
        file: PathBuf,
        /// Its line.
        line: usize,
    },
    /// Whether to trust a server seen for the first time.
    HostKey {
        /// The server.
        server: String,
        /// Algorithm of its key.
        algorithm: String,
        /// SHA-256 fingerprint of its key.
        fingerprint: String,
    },
    /// The password of an account.
    Password {
        /// `account@server`.
        account: String,
        /// Whether the previous one was refused.
        retry: bool,
        /// What the vault can do about it, when there is one to speak of.
        vault: Option<VaultState>,
    },
    /// The passphrase of a private key.
    Passphrase {
        /// The file of the key.
        key: PathBuf,
        /// Whether the previous one did not open it.
        retry: bool,
        /// What the vault can do about it, when there is one to speak of.
        vault: Option<VaultState>,
    },
    /// Questions of the server. Its texts are not to be trusted.
    Interactive {
        /// `account@server`.
        account: String,
        /// Title given by the server.
        name: String,
        /// Explanation given by the server.
        instructions: String,
        /// The questions.
        prompts: Vec<Prompt>,
        /// Whether the previous answers were refused.
        retry: bool,
        /// What the vault can do, when the question asks for the password of
        /// the account.
        vault: Option<VaultState>,
    },
}

impl Question {
    /// Whether opening the vault is to be proposed as soon as it is asked: a
    /// secret is wanted for the first time and the vault, closed, may hold it.
    pub fn proposes_vault(&self) -> bool {
        matches!(
            self,
            Self::Password {
                retry: false,
                vault: Some(VaultState::Locked),
                ..
            } | Self::Passphrase {
                retry: false,
                vault: Some(VaultState::Locked),
                ..
            } | Self::Interactive {
                retry: false,
                vault: Some(VaultState::Locked),
                ..
            }
        )
    }
}

/// The answer of the user to a [`Question`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The vault was opened since the question: what it holds answers, sent
    /// with the care any kept password is sent with.
    VaultOpened,
    /// Trust the server key.
    Accept,
    /// A password or a passphrase.
    Secret(Secret),
    /// A secret to keep in the vault once it has proved right.
    Remember(Secret),
    /// Ask the vault again: the user opened or created it.
    UseVault,
    /// One answer per prompt.
    Responses(Vec<Secret>),
    /// Do without this key or method.
    Skip,
    /// Give up the connection.
    Cancel,
}

/// How long a server is looked for before nothing is asked of the user for it.
const LOOKED_FOR: Duration = Duration::from_secs(3);

/// Whether the first server on the way takes a connection, on which nothing is
/// sent. Behind a proxy that cannot be told, and it is taken to.
pub fn answers(request: &SshRequest) -> bool {
    let Some(hop) = request.route.first() else {
        return true;
    };
    if request.proxy.is_some() {
        return true;
    }
    (hop.address.host(), hop.address.port())
        .to_socket_addrs()
        .is_ok_and(|mut found| {
            found.any(|address| TcpStream::connect_timeout(&address, LOOKED_FOR).is_ok())
        })
}

/// Why a session could not be opened, or was lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshError {
    /// The route names no server.
    NoServer,
    /// The server cannot be reached.
    Unreachable {
        /// The server.
        server: String,
        /// What the system said.
        reason: String,
    },
    /// The server did not answer in time.
    TimedOut {
        /// The server.
        server: String,
    },
    /// The user did not trust the server key.
    HostKeyRefused {
        /// The server.
        server: String,
    },
    /// The server presents another key than the one recorded for it.
    HostKeyChanged {
        /// The server.
        server: String,
        /// File holding the recorded key.
        file: PathBuf,
        /// Line of the recorded key.
        line: usize,
        /// Fingerprint of the presented key.
        fingerprint: String,
    },
    /// The server presents a key the directory does not record for it.
    HostKeyNotInDirectory {
        /// The server.
        server: String,
        /// Fingerprint of the presented key.
        fingerprint: String,
    },
    /// The key of the server was revoked.
    HostKeyRevoked {
        /// The server.
        server: String,
        /// File revoking it.
        file: PathBuf,
        /// Line of the revocation.
        line: usize,
    },
    /// The known hosts files cannot be read or written.
    KnownHosts {
        /// What went wrong.
        reason: String,
    },
    /// No method opened the account.
    AuthenticationFailed {
        /// The server.
        server: String,
        /// The methods tried.
        tried: Vec<Method>,
        /// What Kerberos lacked, when it was one of them.
        kerberos: Option<KerberosFailure>,
    },
    /// A tunnel cannot listen on this computer.
    CannotListen {
        /// The address and port.
        address: String,
        /// What the system said.
        reason: String,
    },
    /// The server refused to listen for a tunnel.
    ForwardRefused {
        /// The server.
        server: String,
    },
    /// The user gave up.
    Cancelled,
    /// The connection broke.
    ConnectionLost {
        /// The server.
        server: String,
    },
    /// The server and SGKterm could not agree.
    Protocol {
        /// The server.
        server: String,
        /// What went wrong.
        reason: String,
    },
}
