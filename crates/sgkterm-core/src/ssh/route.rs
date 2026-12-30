// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! From what the user types, and the configuration file, to the route of a
//! session.

use crate::inventory::{IdentityError, Inherited, variables};
use crate::recording::Record;
use crate::vault::SecretId;
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use super::ProxySpec;
use super::{
    Delegation, Hop, KnownHosts, Method, SshConfig,
    config::{Origin, Proxy, Raw, Settings},
};
use crate::{
    ServerAddress,
    inventory::{
        Alert, AlertColour, AlertLabel, Catalog, Effective, Entry, FolderId, Jump, MethodGroup,
        ServerId, Source, Sudo,
    },
    recording::Kind,
    settings::TicketDelegation,
};

/// Key files OpenSSH tries when none is named.
const USUAL_KEYS: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];
/// Longest chain of jump hosts a configuration may lead through.
const LONGEST: usize = 16;

/// The socket an agent setting says: none for `none`, a path under the home
/// folder for `~/`.
pub fn agent_socket(written: &str, home: &Path) -> Option<PathBuf> {
    if written == "none" {
        return None;
    }
    Some(match written.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(written),
    })
}

/// What a typed destination leaves unsaid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    /// Account of a destination without one.
    pub user: String,
    /// Home folder of the local user.
    pub home: PathBuf,
    /// Socket of the SSH agent.
    pub agent: Option<PathBuf>,
    /// The configuration file of the user.
    pub config: SshConfig,
    /// Whether a destination receives the Kerberos ticket, when the file does
    /// not say; jump hosts are only crossed, and never receive it unasked.
    pub delegation: Delegation,
    /// The SSH keys the directory records for each discovered server, by its
    /// name in lower case.
    pub directory: BTreeMap<String, Vec<String>>,
    /// Account of a discovered server when none is written: that of the realm,
    /// which is not always that of this computer.
    pub directory_user: Option<String>,
    /// The servers of the inventory, whose settings come before those of the
    /// configuration.
    pub catalog: Catalog,
}

impl Defaults {
    /// The names worth offering: those of the configuration file SGKterm can
    /// open, a server reached through a command being one it cannot, then the
    /// servers of the inventory.
    pub fn offered_names(&self) -> Vec<String> {
        let mut names = self.config.hosts();
        names.retain(|name| {
            self.catalog.named(name).is_empty() && route(name, "", "", self).is_ok()
        });
        let entries = self.catalog.entries().iter();
        names.extend(entries.map(|entry| self.catalog.designation(entry)));
        names
    }
}

/// Why a typed destination gives no route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    /// No server was typed.
    NoServer,
    /// This destination cannot be read.
    Invalid(String),
    /// The configuration reaches this server through a command, which SGKterm
    /// does not run; connecting directly would bypass the intended route.
    ProxyCommand(String),
    /// The jump hosts of this server lead back to it.
    JumpLoop(String),
    /// An option of the configuration cannot be read.
    Config {
        /// The file.
        file: PathBuf,
        /// The line.
        line: usize,
        /// The option.
        option: String,
    },
    /// The configuration cannot be read.
    Unreadable(String),
    /// Several servers of the inventory bear this name; each can be written as
    /// listed.
    Ambiguous {
        /// What was written.
        name: String,
        /// How to designate each.
        candidates: Vec<String>,
    },
    /// This server is linked to a name the configuration no longer has.
    Unlinked(String),
    /// No identity of this name is offered for the destination.
    UnknownIdentity(String),
}

impl From<Origin> for RouteError {
    fn from(origin: Origin) -> Self {
        Self::Config {
            file: origin.file,
            line: origin.line,
            option: origin.option,
        }
    }
}

/// The way to a server, and the warning to show over its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    /// The jump hosts in the order they are crossed, then the server.
    pub route: Vec<Hop>,
    /// The warning of the server, if it carries one.
    pub alert: Option<Alert>,
    /// The server of the inventory the destination names; none when it is an
    /// address, even that of one.
    pub server: Option<ServerId>,
    /// Whether the destination is a sensitive server, or may be one: an address
    /// several servers share is, when one of them is.
    pub sensitive: bool,
    /// Whether its session reads the summary of the machine once connected.
    pub summary: bool,
    /// The lines its session types once the shell is open, in order.
    pub script: Vec<String>,
    /// The name of the server whose `tmux` session its own resumes in, so that
    /// the clients already attached to it are looked at.
    pub tmux_session: Option<String>,
    /// The variables its session asks the server to set.
    pub env: Vec<(String, String)>,
    /// Whether its session offers the kept password at the prompts of `sudo`
    /// and `su`.
    pub fill_passwords: bool,
    /// What its session records of its output, in a file.
    pub record: Option<Kind>,
    /// The proxy its first connection goes through.
    pub proxy: Option<ProxySpec>,
    /// The identity it is opened with; none when the settings of the server and
    /// of its folders apply as they are.
    pub identity: Option<String>,
    /// The other identities it may be opened with, by name.
    pub offered: Vec<String>,
    /// The default identity that could not serve, because it is gone or is
    /// single use.
    pub missing_identity: Option<String>,
}

/// The route to a server written `[account@]name[:port]`, through jump hosts
/// written the same way and separated by commas, with an optional key file.
/// A name may be one of the inventory or of the configuration file; typed jump
/// hosts replace those they give.
pub fn route(
    server: &str,
    jumps: &str,
    key: &str,
    defaults: &Defaults,
) -> Result<Vec<Hop>, RouteError> {
    destination(server, jumps, key, defaults).map(|opening| opening.route)
}

/// As [`route`], with the warning of the destination.
pub fn destination(
    server: &str,
    jumps: &str,
    key: &str,
    defaults: &Defaults,
) -> Result<Opening, RouteError> {
    destination_as(server, jumps, key, None, defaults)
}

/// As [`destination`], opened with the identity of this name instead of the
/// default one. Only the destination takes it: the jump hosts keep their own.
pub fn destination_as(
    server: &str,
    jumps: &str,
    key: &str,
    identity: Option<&str>,
    defaults: &Defaults,
) -> Result<Opening, RouteError> {
    if server.trim().is_empty() {
        return Err(RouteError::NoServer);
    }
    let key = key.trim();
    let chosen_key = Some(key)
        .filter(|key| !key.is_empty())
        .map(|key| local_path(key, &defaults.home));
    let resolver = Resolver {
        defaults,
        chosen_key: chosen_key.clone(),
        identity: None,
    };
    let target = Resolver {
        defaults,
        chosen_key,
        identity,
    }
    .resolve(server.trim())?;
    let jumps = jumps.trim();
    let mut seen = vec![target.designation.clone()];
    let mut route = Vec::new();
    if jumps.is_empty() {
        route = resolver.before(&target, &mut seen)?;
    } else {
        let typed: Vec<Jump> = written(jumps);
        resolver.through(&typed, &mut seen, &mut route)?;
    }
    let mut hop = target.hop;
    // Nor is a jump host ever given a password of the inventory.
    hop.shared = target
        .places
        .into_iter()
        .map(|place| SecretId::Inventory {
            place,
            account: hop.user.clone(),
        })
        .collect();
    // The password of `sudo` of the account, where its scope reaches the server.
    let entry = target
        .server
        .as_ref()
        .and_then(|server| defaults.catalog.entry(server));
    let sudo = defaults.catalog.sudo_for(&hop.user, entry);
    hop.sudo = (sudo != Sudo::Withheld).then(|| SecretId::Sudo(hop.user.clone()));
    // Where a scope reaches the server, the prompts are filled unless a folder
    // or the server itself says no.
    let fill_passwords = target
        .fill_passwords
        .unwrap_or_else(|| defaults.catalog.fills_everywhere() || sudo == Sudo::Offered);
    // A jump host is only crossed: it is never lent the agent, whatever says so.
    hop.forward_agent = target.forward_agent;
    // What the inventory says of delegation is for the destination alone.
    match target.delegation {
        Some(delegation) => hop.delegation = delegation.into(),
        None if target.delegate.is_none() => hop.delegation = defaults.delegation,
        None => {}
    }
    // The password of the identity comes first, and only for the account it
    // names: another typed in the destination is another account.
    if let Some((place, _)) = target.identity_secret.filter(|(_, user)| *user == hop.user) {
        hop.shared.insert(
            0,
            SecretId::Inventory {
                place,
                account: String::new(),
            },
        );
    }
    route.push(hop);
    Ok(Opening {
        route,
        summary: target.summary,
        script: target.script,
        tmux_session: target.tmux_session,
        env: target.env,
        fill_passwords,
        record: target.record,
        proxy: target.proxy,
        alert: target.alert,
        server: target.server,
        sensitive: target.sensitive,
        identity: target.identity,
        offered: target.offered,
        missing_identity: target.missing_identity,
    })
}

/// The variables of lines, the later ones replacing those of the same name.
fn merged(lines: &[Inherited<String>]) -> Vec<(String, String)> {
    let mut held: Vec<(String, String)> = Vec::new();
    for line in lines {
        for (name, value) in variables(&line.value).unwrap_or_default() {
            held.retain(|(other, _)| *other != name);
            held.push((name, value));
        }
    }
    held
}

/// Jump hosts written one after the other, separated by commas.
fn written(jumps: &str) -> Vec<Jump> {
    jumps
        .split(',')
        .map(|jump| Jump::Written(jump.trim().to_owned()))
        .collect()
}

/// Where an applied setting comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingOrigin {
    /// The server itself.
    Server,
    /// A folder above it.
    Folder(FolderId),
    /// The identity the session is opened with.
    Identity,
    /// The SSH configuration.
    SshConfig,
    /// The usual value of SGKterm, or of the account of the user.
    Application,
}

impl From<Source> for SettingOrigin {
    fn from(source: Source) -> Self {
        match source {
            Source::Server => Self::Server,
            Source::Folder(folder) => Self::Folder(folder),
            Source::Identity => Self::Identity,
        }
    }
}

/// A setting as a session would apply it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting<T> {
    /// What applies.
    pub value: T,
    /// Where it comes from.
    pub origin: SettingOrigin,
}

fn from<T>(value: T, origin: SettingOrigin) -> Setting<T> {
    Setting { value, origin }
}

/// What would apply to a server of the inventory, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Its host name or IP address.
    pub host: String,
    /// The account.
    pub user: Setting<String>,
    /// The port.
    pub port: Setting<u16>,
    /// The jump hosts, as written; a command of the configuration, which is not
    /// run, is named.
    pub jumps: Setting<Vec<String>>,
    /// The key file offered first, or those of the configuration.
    pub key_file: Setting<Option<String>>,
    /// The ways of signing in, in order.
    pub methods: Setting<Vec<Method>>,
    /// The delegation of the ticket.
    pub delegation: Setting<Delegation>,
    /// The alert colour.
    pub colour: Setting<Option<AlertColour>>,
    /// Whether the server is sensitive.
    pub sensitive: Setting<bool>,
    /// Whether the server may use the keys of the SSH agent.
    pub forward_agent: Setting<bool>,
    /// The socket of the SSH agent a session uses, none when it has none.
    pub agent: Setting<Option<String>>,
    /// Whether a session reads the summary of the machine once connected.
    pub summary: Setting<bool>,
    /// Whether the kept password is offered at the prompts of `sudo` and `su`.
    pub fill_passwords: Setting<bool>,
    /// Whether a session joins a `tmux` session of the server.
    pub resume: Setting<bool>,
    /// What a session records of its output.
    pub record: Setting<Record>,
    /// The proxy a session goes through.
    pub proxy: Setting<Option<String>>,
    /// The lines typed once the shell is open, the top folder's first.
    pub script: Setting<Vec<String>>,
    /// The variables asked of the server.
    pub env: Setting<Vec<(String, String)>>,
}

/// What would apply to a server of the inventory, nothing being typed. The
/// server need not be in the inventory yet.
pub fn applied(entry: &Entry, defaults: &Defaults) -> Applied {
    let catalog = &defaults.catalog;
    let consult = entry.link.as_deref().unwrap_or(&entry.address);
    let settings = defaults.config.resolve(consult);
    let effective = catalog
        .effective_as(entry, None)
        .map_or_else(|_| catalog.effective(entry), |applied| applied.effective);
    let host = if entry.address.is_empty() {
        host_name(&settings, consult).unwrap_or_else(|_| consult.to_owned())
    } else {
        entry.address.clone()
    };
    let discovered = defaults.directory.contains_key(&in_directory(&host));
    let user = match (effective.user, &settings.user) {
        (Some(user), _) => from(user.value, user.from.into()),
        (None, Some(user)) => from(user.clone(), SettingOrigin::SshConfig),
        (None, None) => {
            let realm = defaults.directory_user.as_ref().filter(|_| discovered);
            let user = realm.unwrap_or(&defaults.user).clone();
            from(user, SettingOrigin::Application)
        }
    };
    let port = match (effective.port, settings.port) {
        (Some(port), _) => from(port.value, port.from.into()),
        (None, Some(port)) => from(port, SettingOrigin::SshConfig),
        (None, None) => from(22, SettingOrigin::Application),
    };
    let resolver = Resolver {
        defaults,
        chosen_key: None,
        identity: None,
    };
    let inherited = effective.jumps.and_then(|jumps| {
        let origin = SettingOrigin::from(jumps.from);
        resolver
            .applicable(entry, jumps.value, jumps.from)
            .map(|jumps| (jumps, origin))
    });
    let jumps = match inherited {
        Some((jumps, origin)) => from(
            jumps.iter().map(|jump| catalog.written(jump)).collect(),
            origin,
        ),
        None => match &settings.proxy {
            Some(Proxy::Jump(raw)) => from(vec![raw.text.clone()], SettingOrigin::SshConfig),
            Some(Proxy::Command) => from(vec!["ProxyCommand".to_owned()], SettingOrigin::SshConfig),
            Some(Proxy::Direct) => from(Vec::new(), SettingOrigin::SshConfig),
            None => from(Vec::new(), SettingOrigin::Application),
        },
    };
    let key_file = match (effective.key_file, &settings.identity_files) {
        (Some(file), _) => from(
            Some(file.value).filter(|file| !file.is_empty()),
            file.from.into(),
        ),
        (None, Some(files)) => {
            let files: Vec<&str> = files.iter().map(|file| file.text.as_str()).collect();
            from(
                Some(files.join(", ")).filter(|files| !files.is_empty()),
                SettingOrigin::SshConfig,
            )
        }
        (None, None) => from(None, SettingOrigin::Application),
    };
    let cut = [settings.kerberos, settings.public_key, settings.password].contains(&Some(false));
    let (mut methods, origin) = match (effective.methods, &settings.preferred) {
        (Some(groups), _) => (ordered(&groups.value), groups.from.into()),
        (None, Some(preferred)) => (preferred.clone(), SettingOrigin::SshConfig),
        (None, None) => {
            let usual = Method::USUAL.to_vec();
            let origin = if cut {
                SettingOrigin::SshConfig
            } else {
                SettingOrigin::Application
            };
            (usual, origin)
        }
    };
    allowed(&mut methods, &settings);
    let delegation = match (effective.delegation, settings.delegate) {
        (Some(delegation), _) => from(delegation.value.into(), delegation.from.into()),
        (None, Some(true)) => from(Delegation::Always, SettingOrigin::SshConfig),
        (None, Some(false)) => from(Delegation::Never, SettingOrigin::SshConfig),
        (None, None) => from(defaults.delegation, SettingOrigin::Application),
    };
    let colour = effective.colour.map_or_else(
        || from(None, SettingOrigin::Application),
        |colour| {
            let shown = Some(colour.value).filter(|colour| *colour != AlertColour::Off);
            from(shown, colour.from.into())
        },
    );
    let sensitive = effective.sensitive.map_or_else(
        || from(false, SettingOrigin::Application),
        |sensitive| from(sensitive.value, sensitive.from.into()),
    );
    let forward_agent = match (effective.forward_agent, settings.forward_agent) {
        (Some(lent), _) => from(lent.value, lent.from.into()),
        (None, Some(lent)) => from(lent, SettingOrigin::SshConfig),
        (None, None) => from(false, SettingOrigin::Application),
    };
    let home = &defaults.home;
    let shown = |socket: Option<PathBuf>| socket.map(|path| path.display().to_string());
    let agent = match (
        effective.agent.filter(|agent| !agent.value.is_empty()),
        &settings.identity_agent,
    ) {
        (Some(agent), _) => from(shown(agent_socket(&agent.value, home)), agent.from.into()),
        (None, Some(raw)) => {
            let socket = match raw.text.as_str() {
                "none" => None,
                "SSH_AUTH_SOCK" => defaults.agent.clone(),
                written => agent_socket(written, home),
            };
            from(shown(socket), SettingOrigin::SshConfig)
        }
        (None, None) => from(shown(defaults.agent.clone()), SettingOrigin::Application),
    };
    let summary = effective.summary.map_or_else(
        || from(false, SettingOrigin::Application),
        |summary| from(summary.value, summary.from.into()),
    );
    let fill_passwords = effective.fill_passwords.map_or_else(
        || from(catalog.fills_everywhere(), SettingOrigin::Application),
        |fill| from(fill.value, fill.from.into()),
    );
    let resume = effective.resume.map_or_else(
        || from(false, SettingOrigin::Application),
        |resume| from(resume.value, resume.from.into()),
    );
    let record = effective.record.map_or_else(
        || from(Record::Off, SettingOrigin::Application),
        |record| from(record.value, record.from.into()),
    );
    let proxy = effective.proxy.map_or_else(
        || from(None, SettingOrigin::Application),
        |proxy| {
            let held = Some(proxy.value).filter(|proxy| !proxy.is_empty());
            from(held, proxy.from.into())
        },
    );
    // Said to come from the nearest that adds a line.
    let nearest = effective.scripts.last().map(|line| line.from.into());
    let lines = effective.scripts.into_iter();
    let lines = lines.flat_map(|line| commands(&line.value));
    let script = from(
        lines.collect(),
        nearest.unwrap_or(SettingOrigin::Application),
    );
    let nearest = effective.env.last().map(|line| line.from.into());
    let env = from(
        merged(&effective.env),
        nearest.unwrap_or(SettingOrigin::Application),
    );
    Applied {
        env,
        fill_passwords,
        resume,
        record,
        proxy,
        script,
        summary,
        forward_agent,
        agent,
        sensitive,
        host,
        user,
        port,
        jumps,
        key_file,
        methods: from(methods, origin),
        delegation,
        colour,
    }
}

/// What distinguishes a destination from another, to notice a way leading back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Designation {
    Server(ServerId),
    Name(String),
}

/// The jump hosts a destination asks for.
enum Pending {
    Configured(Option<Proxy>),
    Inventory(Vec<Jump>),
}

/// A destination once the inventory and the configuration are applied.
struct Resolved {
    /// The name it was asked by.
    name: String,
    designation: Designation,
    hop: Hop,
    pending: Pending,
    /// What the file says of delegation.
    delegate: Option<bool>,
    /// What the inventory says of it.
    delegation: Option<TicketDelegation>,
    /// Whether the agent is lent to it, as a destination.
    forward_agent: bool,
    /// Whether the inventory asks for the summary of its machine.
    summary: bool,
    /// The lines the inventory has typed once the shell is open.
    script: Vec<String>,
    env: Vec<(String, String)>,
    /// Where passwords of the inventory are looked for.
    places: Vec<String>,
    /// The place the vault keeps the password of its identity, and the account
    /// that password is for.
    identity_secret: Option<(String, String)>,
    /// Whether the inventory says that the prompts of `sudo` and `su` are filled,
    /// or not; `None` when nothing says.
    fill_passwords: Option<bool>,
    record: Option<Kind>,
    proxy: Option<ProxySpec>,
    tmux_session: Option<String>,
    alert: Option<Alert>,
    /// The server of the inventory named.
    server: Option<ServerId>,
    sensitive: bool,
    /// The identity it is opened with.
    identity: Option<String>,
    /// The other identities it may be opened with.
    offered: Vec<String>,
    missing_identity: Option<String>,
    /// The colour its identity warns with.
    identity_colour: Option<AlertColour>,
}

/// What is typed beside the name of a server.
#[derive(Clone, Copy)]
struct Typed<'a> {
    destination: &'a str,
    user: Option<&'a str>,
    port: Option<&'a str>,
}

/// Where the options of a destination come from.
struct Found<'a> {
    /// The name the configuration is asked about.
    consult: &'a str,
    /// The host, when the configuration does not say it.
    host: Option<&'a str>,
    /// The server of the inventory designated.
    entry: Option<&'a Entry>,
}

struct Resolver<'a> {
    defaults: &'a Defaults,
    chosen_key: Option<PathBuf>,
    /// The identity the destination is opened with, instead of its default.
    identity: Option<&'a str>,
}

impl Resolver<'_> {
    /// The hops leading to a destination, as its settings say.
    fn before(&self, to: &Resolved, seen: &mut Vec<Designation>) -> Result<Vec<Hop>, RouteError> {
        let jumps = match &to.pending {
            Pending::Inventory(jumps) => jumps.clone(),
            Pending::Configured(None | Some(Proxy::Direct)) => Vec::new(),
            Pending::Configured(Some(Proxy::Command)) => {
                return Err(RouteError::ProxyCommand(to.name.clone()));
            }
            Pending::Configured(Some(Proxy::Jump(Raw { text, .. }))) => written(text),
        };
        let mut route = Vec::new();
        self.through(&jumps, seen, &mut route)?;
        Ok(route)
    }

    /// Appends the hops of a list of jump hosts. Only the first one is reached
    /// by its own configured route: the others are reached through it.
    fn through(
        &self,
        jumps: &[Jump],
        seen: &mut Vec<Designation>,
        route: &mut Vec<Hop>,
    ) -> Result<(), RouteError> {
        for (rank, jump) in jumps.iter().enumerate() {
            let resolved = self.jump(jump)?;
            if rank == 0 {
                if seen.contains(&resolved.designation) || seen.len() > LONGEST {
                    return Err(RouteError::JumpLoop(resolved.name));
                }
                seen.push(resolved.designation.clone());
                route.extend(self.before(&resolved, seen)?);
            }
            route.push(resolved.hop);
        }
        Ok(())
    }

    fn jump(&self, jump: &Jump) -> Result<Resolved, RouteError> {
        let (server, user, port) = match jump {
            Jump::Written(text) => return self.resolve(text),
            Jump::Server { server, user, port } => (server, user.as_deref(), port),
        };
        let port = port.map(|port| port.to_string());
        let port = port.as_deref();
        match (self.defaults.catalog.entry(server), server) {
            (Some(entry), _) => {
                let typed = Typed {
                    destination: &entry.name,
                    user,
                    port,
                };
                self.server(entry, typed)
            }
            // Gone from the directory, its name still says where it is.
            (None, ServerId::Discovered(name)) => {
                let mut destination = name.clone();
                if let Some(user) = user {
                    destination = format!("{user}@{destination}");
                }
                if let Some(port) = port {
                    destination = format!("{destination}:{port}");
                }
                self.resolve(&destination)
            }
            (None, ServerId::Manual(id)) => Err(RouteError::Invalid(format!("#{id}"))),
        }
    }

    /// What a text written `[account@]name[:port]` designates.
    fn resolve(&self, destination: &str) -> Result<Resolved, RouteError> {
        let invalid = || RouteError::Invalid(destination.to_owned());
        // An account may itself hold an `@`.
        let (user, address) = match destination.rsplit_once('@') {
            Some((user, address)) => (Some(user), address),
            None => (None, destination),
        };
        let (name, port) = split_port(address);
        if name.is_empty() {
            return Err(invalid());
        }
        let typed = Typed {
            destination,
            user,
            port,
        };
        let catalog = &self.defaults.catalog;
        match catalog.named(name).as_slice() {
            [] => {}
            [only] => return self.server(only, typed),
            several => {
                let mut candidates: Vec<String> = several
                    .iter()
                    .map(|entry| catalog.designation(entry))
                    .collect();
                candidates.sort();
                return Err(RouteError::Ambiguous {
                    name: name.to_owned(),
                    candidates,
                });
            }
        }
        // A path leads into the inventory only.
        if name.contains('/') {
            return Err(invalid());
        }
        let full = self.full_name(name);
        let name = full.as_deref().unwrap_or(name);
        if full.is_some()
            && let [only] = catalog.named(name).as_slice()
        {
            return self.server(only, typed);
        }
        self.address(name, typed)
    }

    /// A server of the inventory designated by its name.
    fn server(&self, entry: &Entry, typed: Typed) -> Result<Resolved, RouteError> {
        let consult = entry.link.as_deref().unwrap_or(&entry.address);
        if let Some(link) = &entry.link
            && !self.defaults.config.names(link)
        {
            return Err(RouteError::Unlinked(entry.name.clone()));
        }
        let found = Found {
            consult,
            host: Some(entry.address.as_str()).filter(|address| !address.is_empty()),
            entry: Some(entry),
        };
        let mut resolved = self.assemble(found, typed)?;
        // The colour of an identity replaces the one of the server and of its
        // folders; Off takes it away.
        resolved.alert = match (&resolved.identity, resolved.identity_colour) {
            (Some(_), Some(AlertColour::Off)) => None,
            (Some(name), Some(colour)) => Some(Alert {
                colour,
                label: AlertLabel::Identity(name.clone()),
            }),
            _ => self.defaults.catalog.alert(entry),
        };
        resolved.server = Some(entry.id.clone());
        resolved.sensitive = self.marked(entry);
        Ok(resolved)
    }

    /// A destination no name of the inventory designates: its address and port
    /// may still be those of one of its servers.
    fn address(&self, name: &str, typed: Typed) -> Result<Resolved, RouteError> {
        let settings = self.defaults.config.resolve(name);
        let host = host_name(&settings, name)?;
        let port = match typed.port {
            Some(port) => port.parse().ok(),
            None => Some(settings.port.unwrap_or(22)),
        };
        let candidates = self.listening(&host, port);
        let only = match candidates.as_slice() {
            [only] => Some(*only),
            _ => None,
        };
        let found = Found {
            consult: name,
            host: None,
            entry: only,
        };
        let mut resolved = self.assemble(found, typed)?;
        resolved.alert = self.warning(&candidates, &host);
        resolved.sensitive = candidates.iter().any(|entry| self.marked(entry));
        Ok(resolved)
    }

    /// Whether a server of the inventory is marked sensitive.
    fn marked(&self, entry: &Entry) -> bool {
        let effective = self.defaults.catalog.effective(entry);
        effective.sensitive.is_some_and(|sensitive| sensitive.value)
    }

    /// The servers of the inventory listening at a host and port.
    fn listening(&self, host: &str, port: Option<u16>) -> Vec<&Entry> {
        let catalog = &self.defaults.catalog;
        let config = &self.defaults.config;
        let placed = catalog.at_address(host).map(|entry| {
            let consult = entry.link.as_deref().unwrap_or(&entry.address);
            (entry, config.resolve(consult).port)
        });
        let unplaced = catalog.unplaced().filter_map(|entry| {
            let link = entry.link.as_deref()?;
            let settings = config.resolve(link);
            let there = host_name(&settings, link).ok()?;
            there
                .eq_ignore_ascii_case(host)
                .then_some((entry, settings.port))
        });
        placed
            .chain(unplaced)
            .filter(|(entry, configured)| {
                let set = catalog.effective(entry).port.map(|port| port.value);
                port == Some(set.or(*configured).unwrap_or(22))
            })
            .map(|(entry, _)| entry)
            .collect()
    }

    /// The warning of the servers a typed address may be: theirs when they all
    /// have the same colour.
    fn warning(&self, candidates: &[&Entry], host: &str) -> Option<Alert> {
        let catalog = &self.defaults.catalog;
        if let [only] = candidates {
            return catalog.alert(only);
        }
        let mut alerts = candidates.iter().map(|entry| catalog.alert(entry));
        let first = alerts.next()??;
        alerts
            .all(|alert| alert.is_some_and(|alert| alert.colour == first.colour))
            .then(|| Alert {
                colour: first.colour,
                label: AlertLabel::Server(host.to_owned()),
            })
    }

    /// Gives a destination what is typed, then what the inventory sets, then
    /// what the configuration says, then the usual values.
    fn assemble(&self, found: Found, typed: Typed) -> Result<Resolved, RouteError> {
        let Found {
            consult,
            host,
            entry,
        } = found;
        let invalid = || RouteError::Invalid(typed.destination.to_owned());
        let config = &self.defaults.config;
        let settings = config.resolve(consult);
        if let Some(origin) = settings.invalid.clone() {
            return Err(origin.into());
        }
        let host = match host {
            Some(host) => host.to_owned(),
            None => host_name(&settings, consult)?,
        };
        let (effective, used, missing_identity, offered, identity_colour, identity_secret) =
            match entry {
                Some(entry) => {
                    let catalog = &self.defaults.catalog;
                    let applied = catalog.effective_as(entry, self.identity).map_err(
                        |IdentityError::Unknown(name)| RouteError::UnknownIdentity(name),
                    )?;
                    let used = applied
                        .identity
                        .as_ref()
                        .map(|known| known.identity.name.clone());
                    let colour = applied
                        .identity
                        .as_ref()
                        .and_then(|known| known.identity.colour);
                    let offered = catalog
                        .identities_for(entry)
                        .into_iter()
                        .map(|known| known.identity.name)
                        .filter(|name| Some(name) != used.as_ref())
                        .collect();
                    // What the vault holds for the identity, sent only for its account.
                    let secret = applied.identity.as_ref().and_then(|known| {
                        let user = known.identity.user.clone()?;
                        Some((crate::inventory::identity_place(known.identity.id), user))
                    });
                    (
                        applied.effective,
                        used,
                        applied.missing,
                        offered,
                        colour,
                        secret,
                    )
                }
                // Only the inventory has identities.
                None => match self.identity {
                    Some(name) if !name.trim().is_empty() => {
                        return Err(RouteError::UnknownIdentity(name.to_owned()));
                    }
                    Some(_) | None => (Effective::default(), None, None, Vec::new(), None, None),
                },
            };
        let discovered = self.defaults.directory.contains_key(&in_directory(&host));
        let user = typed
            .user
            .or(effective.user.as_ref().map(|user| user.value.as_str()))
            .or(settings.user.as_deref())
            .or(self
                .defaults
                .directory_user
                .as_deref()
                .filter(|_| discovered))
            .unwrap_or(&self.defaults.user);
        if user.is_empty() || user.starts_with('-') || user.chars().any(char::is_whitespace) {
            return Err(invalid());
        }
        let port = match typed.port {
            Some(port) => port.to_owned(),
            None => effective
                .port
                .as_ref()
                .map(|port| port.value)
                .or(settings.port)
                .unwrap_or(22)
                .to_string(),
        };
        let written = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        let address: ServerAddress = written.parse().map_err(|_| invalid())?;
        let mut hop = Hop::new(user, address);
        hop.chosen_key.clone_from(&self.chosen_key);
        if hop.chosen_key.is_none() {
            hop.chosen_key = effective
                .key_file
                .as_ref()
                .filter(|file| !file.value.is_empty())
                .map(|file| local_path(&file.value, &self.defaults.home));
        }
        hop.alias = match entry {
            Some(entry) => Some(entry.name.clone()),
            None => config
                .hosts()
                .iter()
                .any(|known| known == consult)
                .then(|| consult.to_owned()),
        };
        self.apply(&mut hop, consult, &settings)?;
        // The inventory outranks the file; empty leaves it to the file.
        if let Some(agent) = effective
            .agent
            .as_ref()
            .filter(|agent| !agent.value.is_empty())
        {
            hop.agent = agent_socket(&agent.value, &self.defaults.home);
        }
        if let Some(methods) = &effective.methods {
            hop.methods = ordered(&methods.value);
            allowed(&mut hop.methods, &settings);
        }
        let mut tmux_session = None;
        let mut script: Vec<String> = effective
            .scripts
            .iter()
            .flat_map(|line| commands(&line.value))
            .collect();
        // Last: the shell of the server runs the lines above, then is replaced.
        if let Some(entry) = entry
            && effective.resume.is_some_and(|resume| resume.value)
        {
            script.push(crate::tmux::resume_line(&entry.name));
            tmux_session = Some(entry.name.clone());
        }
        let pending = match entry.zip(effective.jumps) {
            Some((entry, jumps)) => match self.applicable(entry, jumps.value, jumps.from) {
                Some(jumps) => Pending::Inventory(jumps),
                None => Pending::Configured(settings.proxy.clone()),
            },
            None => Pending::Configured(settings.proxy.clone()),
        };
        let env = merged(&effective.env);
        Ok(Resolved {
            env,
            places: entry.map_or_else(Vec::new, |entry| self.defaults.catalog.places(entry)),
            identity_secret,
            name: consult.to_owned(),
            designation: entry.map_or_else(
                || Designation::Name(consult.to_owned()),
                |entry| Designation::Server(entry.id.clone()),
            ),
            hop,
            pending,
            delegate: settings.delegate,
            delegation: effective.delegation.map(|delegation| delegation.value),
            forward_agent: effective
                .forward_agent
                .map(|lent| lent.value)
                .or(settings.forward_agent)
                .unwrap_or(false),
            summary: effective.summary.is_some_and(|summary| summary.value),
            script,
            tmux_session,
            fill_passwords: effective.fill_passwords.map(|fill| fill.value),
            record: effective.record.and_then(|record| record.value.kind()),
            proxy: effective.proxy.and_then(|proxy| proxy.value.parse().ok()),
            alert: None,
            server: None,
            sensitive: false,
            identity: used,
            offered,
            missing_identity,
            identity_colour,
        })
    }

    /// The jump hosts that apply to a server. Those of a folder stop before the
    /// server itself: a jump host kept with the servers behind it is reached as
    /// the ones before it lead. `None` when nothing is then left to say.
    fn applicable(&self, entry: &Entry, mut jumps: Vec<Jump>, from: Source) -> Option<Vec<Jump>> {
        if from == Source::Server {
            return Some(jumps);
        }
        match jumps.iter().position(|jump| self.is_itself(jump, entry)) {
            Some(0) => None,
            Some(rank) => {
                jumps.truncate(rank);
                Some(jumps)
            }
            None => Some(jumps),
        }
    }

    /// Whether a jump host is the server itself.
    fn is_itself(&self, jump: &Jump, entry: &Entry) -> bool {
        let catalog = &self.defaults.catalog;
        match jump {
            Jump::Server { server, .. } => catalog
                .entry(server)
                .is_some_and(|found| found.id == entry.id),
            Jump::Written(text) => {
                let address = text
                    .rsplit_once('@')
                    .map_or(text.as_str(), |(_, rest)| rest);
                let (name, _) = split_port(address);
                matches!(catalog.named(name).as_slice(), [found] if found.id == entry.id)
                    || (!entry.address.is_empty() && entry.address.eq_ignore_ascii_case(name))
            }
        }
    }

    /// The full name of the only discovered server a short name designates,
    /// unless the configuration file speaks of that name.
    fn full_name(&self, short: &str) -> Option<String> {
        let config = &self.defaults.config;
        if short.contains(['.', ':'])
            || config.names(short)
            || config.resolve(short).host_name.is_some()
        {
            return None;
        }
        let short = in_directory(short);
        let directory = &self.defaults.directory;
        if directory.contains_key(&short) {
            return None;
        }
        let start = format!("{short}.");
        let mut found = directory.keys().filter(|name| name.starts_with(&start));
        match (found.next(), found.next()) {
            (Some(only), None) => Some(only.clone()),
            // None, or several: nothing is guessed.
            _ => None,
        }
    }

    /// Gives a hop the options of its settings.
    fn apply(&self, hop: &mut Hop, name: &str, settings: &Settings) -> Result<(), RouteError> {
        let defaults = self.defaults;
        let expanded = |raw: &Raw| {
            substitute(raw, |token| match token {
                'h' => Some(hop.address.host().to_owned()),
                'n' => Some(name.to_owned()),
                'p' => Some(hop.address.port().to_string()),
                'r' => Some(hop.user.clone()),
                'u' => Some(defaults.user.clone()),
                'd' => Some(defaults.home.display().to_string()),
                _ => None,
            })
        };
        let path = |raw: &Raw| Ok::<_, RouteError>(local_path(&expanded(raw)?, &defaults.home));
        let paths = |raws: &[Raw]| {
            raws.iter()
                .filter(|raw| raw.text != "none")
                .map(path)
                .collect::<Result<Vec<_>, _>>()
        };

        let identity_files = match &settings.identity_files {
            Some(files) => paths(files)?,
            None => {
                let folder = defaults.home.join(".ssh");
                USUAL_KEYS.iter().map(|name| folder.join(name)).collect()
            }
        };
        let agent = match &settings.identity_agent {
            None => defaults.agent.clone(),
            Some(raw) => match raw.text.as_str() {
                "none" => None,
                "SSH_AUTH_SOCK" => defaults.agent.clone(),
                variable if variable.starts_with('$') => {
                    let variable = variable
                        .trim_start_matches(['$', '{'])
                        .trim_end_matches('}');
                    env::var_os(variable).map(PathBuf::from)
                }
                _ => Some(path(raw)?),
            },
        };
        let known_hosts =
            if settings.user_known_hosts.is_some() || settings.global_known_hosts.is_some() {
                let usual = KnownHosts::standard(&defaults.home, Path::new("")).read;
                let (user, system) = usual.split_at(2);
                let mut files = match &settings.user_known_hosts {
                    Some(raws) => paths(raws)?,
                    None => user.to_vec(),
                };
                files.extend(match &settings.global_known_hosts {
                    Some(raws) => paths(raws)?,
                    None => system.to_vec(),
                });
                Some(files)
            } else {
                None
            };

        let mut methods = settings
            .preferred
            .clone()
            .unwrap_or_else(|| hop.methods.clone());
        allowed(&mut methods, settings);

        hop.delegation = match settings.delegate {
            Some(true) => Delegation::Always,
            Some(false) | None => Delegation::Never,
        };
        let known = defaults.directory.get(&in_directory(hop.address.host()));
        hop.directory_keys = known.cloned().unwrap_or_default();
        hop.identity_files = identity_files;
        hop.agent = agent;
        hop.known_hosts = known_hosts;
        hop.methods = methods;
        hop.identities_only = settings.identities_only == Some(true);
        hop.host_key_alias.clone_from(&settings.host_key_alias);
        // A delay of zero would give up before trying.
        hop.connect_timeout = settings
            .connect_timeout
            .filter(|delay| *delay > Duration::ZERO);
        hop.keepalive = settings.alive_interval;
        hop.keepalive_max = settings.alive_count;
        hop.ignored.clone_from(&settings.ignored);
        Ok(())
    }
}

/// The methods of the groups, in the order of the groups.
fn ordered(groups: &[MethodGroup]) -> Vec<Method> {
    let mut methods = Vec::new();
    for group in groups {
        let of_group: &[Method] = match group {
            MethodGroup::Kerberos => &[Method::Kerberos],
            MethodGroup::Keys => &[Method::PublicKey],
            MethodGroup::Password => &[Method::KeyboardInteractive, Method::Password],
        };
        for method in of_group {
            if !methods.contains(method) {
                methods.push(*method);
            }
        }
    }
    methods
}

/// The groups the methods belong to, in their order.
pub(crate) fn ordered_groups(methods: &[Method]) -> Vec<MethodGroup> {
    let mut groups = Vec::new();
    for method in methods {
        let group = match method {
            Method::Kerberos => MethodGroup::Kerberos,
            Method::PublicKey => MethodGroup::Keys,
            Method::KeyboardInteractive | Method::Password => MethodGroup::Password,
        };
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups
}

/// Leaves out the methods the configuration cuts.
pub(super) fn allowed(methods: &mut Vec<Method>, settings: &Settings) {
    methods.retain(|method| match method {
        Method::Kerberos => settings.kerberos != Some(false),
        Method::PublicKey => settings.public_key != Some(false),
        Method::Password => settings.password != Some(false),
        Method::KeyboardInteractive => true,
    });
}

/// The host the configuration gives for a name, the name itself otherwise.
fn host_name(settings: &Settings, name: &str) -> Result<String, RouteError> {
    match &settings.host_name {
        Some(raw) => substitute(raw, |token| (token == 'h').then(|| name.to_owned())),
        None => Ok(name.to_owned()),
    }
}

impl SshConfig {
    /// The host the file gives for a name it has a block for.
    pub fn host(&self, name: &str) -> Option<String> {
        self.names(name)
            .then(|| host_name(&self.resolve(name), name).ok())
            .flatten()
    }
}

/// Whether opening `route` calls for a Kerberos ticket: a server on the way is
/// one of the `directory`, and Kerberos is among its methods.
pub fn needs_ticket(route: &[Hop], directory: &BTreeMap<String, Vec<String>>) -> bool {
    route.iter().any(|hop| {
        hop.methods.contains(&Method::Kerberos)
            && directory.contains_key(&in_directory(hop.address.host()))
    })
}

/// A host name as the directory records are looked up by.
fn in_directory(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// Separates a typed port. An IPv6 address without brackets has none.
pub(crate) fn split_port(address: &str) -> (&str, Option<&str>) {
    if let Some((host, rest)) = address
        .strip_prefix('[')
        .and_then(|bracketed| bracketed.split_once(']'))
    {
        return match rest.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if rest.is_empty() => (host, None),
            // Left whole, so that it is refused.
            None => (address, None),
        };
    }
    match address.split_once(':') {
        Some((host, port)) if !port.contains(':') => (host, Some(port)),
        _ => (address, None),
    }
}

/// A path of this computer: `~` is the home folder, where relative paths start.
pub(super) fn local_path(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => home.join(path),
    }
}

/// Replaces `%x` tokens; `%%` is a percent sign.
pub(super) fn substitute(
    raw: &Raw,
    token: impl Fn(char) -> Option<String>,
) -> Result<String, RouteError> {
    let mut text = String::new();
    let mut characters = raw.text.chars();
    while let Some(c) = characters.next() {
        if c != '%' {
            text.push(c);
            continue;
        }
        match characters.next() {
            Some('%') => text.push('%'),
            Some(name) if token(name).is_some() => text.extend(token(name)),
            _ => return Err(raw.origin.clone().into()),
        }
    }
    Ok(text)
}

/// The commands one level records, one a line.
fn commands(recorded: &str) -> Vec<String> {
    let lines = recorded.split('\n').filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}
