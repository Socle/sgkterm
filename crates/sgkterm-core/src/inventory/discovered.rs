// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The discovered servers of the user: what each discovery adds, removes or
//! keeps, and when to discover again.

use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    discovery::{Access, DirectoryKind, DiscoveredServer, Discovery},
    files,
    ticket::TicketStatus,
};

/// How long a removed server is kept, in case it comes back.
const ARCHIVE: Duration = Duration::from_secs(30 * 24 * 3600);
/// Time between two discoveries with the same ticket.
const EVERY: Duration = Duration::from_secs(4 * 3600);

/// A discovered server of the inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryServer {
    /// Its full name.
    pub name: String,
    /// Whether the rules let the user open it.
    pub access: Access,
    /// Its SSH keys, as the directory writes them.
    #[serde(default)]
    pub keys: Vec<String>,
    /// The host groups it belongs to.
    #[serde(default)]
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Archived {
    /// When it was removed, in seconds since 1970.
    since: u64,
    server: InventoryServer,
}

/// What a discovery did, by name of server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// New servers.
    pub added: Vec<String>,
    /// Servers back from the archive.
    pub returned: Vec<String>,
    /// Servers that left the inventory.
    pub removed: Vec<String>,
    /// Removals waiting to be confirmed.
    pub awaiting: Vec<String>,
    /// Archived servers kept long enough: what was noted of them goes too.
    pub forgotten: Vec<String>,
}

impl Changes {
    /// Whether nothing happened and nothing waits that is worth telling.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.returned.is_empty()
            && self.removed.is_empty()
            && self.awaiting.is_empty()
    }
}

/// The discovered servers, and those lately removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Inventory {
    realm: Option<String>,
    /// The account that last read the directory.
    reader: Option<String>,
    /// When the directory was last read, in seconds since 1970.
    read_at: Option<u64>,
    /// Whether the access rules of the realm were ever read.
    rules_read_once: bool,
    /// The kind of directory last read, said only when it is not FreeIPA: the
    /// versions before this one know no other.
    #[serde(skip_serializing_if = "is_freeipa")]
    kind: DirectoryKind,
    /// Servers a discovery would remove, waiting for the user.
    awaiting: Vec<String>,
    servers: Vec<InventoryServer>,
    archived: Vec<Archived>,
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn is_freeipa(kind: &DirectoryKind) -> bool {
    *kind == DirectoryKind::FreeIpa
}

/// Names of servers are compared without case.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl Inventory {
    /// Reads the inventory; its absence gives an empty one. A damaged file is an
    /// error: writing over it would lose what it held.
    pub fn load(file: &Path) -> io::Result<Self> {
        match fs::read_to_string(file) {
            Ok(text) => toml::from_str(&text).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Writes the inventory, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }

    /// The servers, by name.
    pub fn servers(&self) -> &[InventoryServer] {
        &self.servers
    }

    /// The realm last read.
    pub fn realm(&self) -> Option<&str> {
        self.realm.as_deref()
    }

    /// The kind of directory last read.
    pub fn kind(&self) -> DirectoryKind {
        self.kind
    }

    /// When the directory was last read.
    pub fn read_at(&self) -> Option<SystemTime> {
        self.read_at
            .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
    }

    /// The servers a discovery would remove, waiting to be confirmed.
    pub fn awaiting(&self) -> &[String] {
        &self.awaiting
    }

    /// The names of the servers lately removed.
    pub fn archived_names(&self) -> Vec<String> {
        self.archived
            .iter()
            .map(|archived| archived.server.name.clone())
            .collect()
    }

    /// Notes the account that read the directory.
    pub fn read_by(&mut self, principal: &str) {
        self.reader = Some(principal.to_owned());
    }

    /// The account to open the discovered servers with: that of the ticket held
    /// when it is of the realm of the inventory, else the one that read the
    /// directory, else that of whatever ticket is known.
    pub fn account_for(&self, ticket: Option<&str>) -> Option<String> {
        let ours = ticket.filter(|principal| {
            principal
                .rsplit_once('@')
                .zip(self.realm())
                .is_some_and(|((_, realm), kept)| realm.eq_ignore_ascii_case(kept))
        });
        let principal = ours.or(self.reader.as_deref()).or(ticket)?;
        let account = principal.split('@').next()?;
        Some(account.to_owned()).filter(|account| !account.is_empty())
    }

    /// The keys the directory records for each server, by its name in lower
    /// case.
    pub fn keys(&self) -> BTreeMap<String, Vec<String>> {
        self.servers
            .iter()
            .map(|server| (server.name.to_ascii_lowercase(), server.keys.clone()))
            .collect()
    }

    /// Takes what a discovery of `realm` found. Only a complete one removes
    /// servers, and removing more than a fifth of them waits for the user.
    pub fn apply(&mut self, realm: &str, discovery: &Discovery, now: SystemTime) -> Changes {
        let mut changes = Changes::default();
        if self.realm.as_deref() != Some(realm) || self.kind != discovery.kind {
            self.rules_read_once = false;
        }
        self.kind = discovery.kind;
        // Rules once read that no longer are say nothing about new hosts.
        let welcoming = discovery.rules_read || !self.rules_read_once;
        let complete = discovery.is_complete();
        let before = self.servers.len();
        changes.forgotten = self.forget(now);
        for found in &discovery.servers {
            let known = self
                .servers
                .iter_mut()
                .find(|server| same(&server.name, &found.name));
            match known {
                Some(server) => update(server, found, discovery.rules_read, complete),
                None if welcoming => {
                    let archived = self
                        .archived
                        .iter()
                        .position(|a| same(&a.server.name, &found.name));
                    let mut server = match archived {
                        Some(rank) => {
                            changes.returned.push(found.name.clone());
                            self.archived.remove(rank).server
                        }
                        None => {
                            changes.added.push(found.name.clone());
                            InventoryServer {
                                name: found.name.clone(),
                                access: found.access,
                                keys: Vec::new(),
                                groups: Vec::new(),
                            }
                        }
                    };
                    server.access = found.access;
                    update(&mut server, found, discovery.rules_read, complete);
                    self.servers.push(server);
                }
                None => {}
            }
        }
        let found = |name: &str| discovery.servers.iter().any(|s| same(&s.name, name));
        if complete {
            let missing: Vec<String> = self
                .servers
                .iter()
                .filter(|server| !found(&server.name))
                .map(|server| server.name.clone())
                .collect();
            if missing.len() * 5 > before {
                changes.awaiting.clone_from(&missing);
                self.awaiting = missing;
            } else {
                self.awaiting.clear();
                self.archive(&missing, now);
                changes.removed = missing;
            }
        } else {
            self.awaiting.retain(|name| !found(name));
        }
        self.rules_read_once |= discovery.rules_read;
        self.realm = Some(realm.to_owned());
        self.read_at = Some(seconds(now));
        self.servers.sort_by(|a, b| a.name.cmp(&b.name));
        changes.added.sort();
        changes
    }

    /// Removes the servers whose removal waited, and gives their names.
    pub fn confirm_removals(&mut self, now: SystemTime) -> Vec<String> {
        let removed = std::mem::take(&mut self.awaiting);
        self.archive(&removed, now);
        removed
    }

    /// Keeps the servers whose removal waited; a later discovery may ask again.
    pub fn keep_awaiting(&mut self) {
        self.awaiting.clear();
    }

    fn archive(&mut self, names: &[String], now: SystemTime) {
        let since = seconds(now);
        let (gone, kept) = std::mem::take(&mut self.servers)
            .into_iter()
            .partition(|server| names.contains(&server.name));
        self.servers = kept;
        let gone: Vec<InventoryServer> = gone;
        self.archived
            .extend(gone.into_iter().map(|server| Archived { since, server }));
    }

    /// Drops what the archive kept long enough, and names it.
    fn forget(&mut self, now: SystemTime) -> Vec<String> {
        let now = seconds(now);
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.archived)
            .into_iter()
            .partition(|archived| now.saturating_sub(archived.since) <= ARCHIVE.as_secs());
        self.archived = kept;
        gone.into_iter()
            .map(|archived| archived.server.name)
            .collect()
    }
}

/// Brings a server up to date with what was found of it.
fn update(
    server: &mut InventoryServer,
    found: &DiscoveredServer,
    rules_read: bool,
    complete: bool,
) {
    server.name.clone_from(&found.name);
    if rules_read {
        server.access = Access::Verified;
    }
    // A partial reading may hide what a server has: it removes nothing.
    if complete || !found.keys.is_empty() {
        server.keys.clone_from(&found.keys);
    }
    if complete || !found.groups.is_empty() {
        server.groups.clone_from(&found.groups);
    }
}

/// The realm and directory the user chose, instead of those found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectorySettings {
    /// The realm to read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    /// The directory server, written `name[:port]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The kind of the directory; recognised when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<DirectoryKind>,
    /// Whether the computers of an Active Directory that run Windows are listed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub windows: bool,
}

impl DirectorySettings {
    /// Reads the settings; their absence, or a damaged file, chooses nothing.
    pub fn load(file: &Path) -> Self {
        fs::read_to_string(file)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the settings.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }
}

/// Remembers when the directory was last asked, and with which ticket.
#[derive(Debug, Default)]
pub struct Schedule {
    attempted: Option<SystemTime>,
    ticket: Option<(String, SystemTime)>,
}

impl Schedule {
    /// Whether a discovery is due: a ticket not seen before, or four hours since
    /// the last attempt. The attempt is then counted.
    pub fn due(&mut self, status: &TicketStatus, now: SystemTime) -> bool {
        let TicketStatus::Valid(held) = status else {
            return false;
        };
        let ticket = (held.principal.clone(), held.ends);
        let new = self.ticket.as_ref() != Some(&ticket);
        let old = self
            .attempted
            .is_none_or(|last| now.duration_since(last).is_ok_and(|since| since >= EVERY));
        if !(new || old) {
            return false;
        }
        self.ticket = Some(ticket);
        self.attempted = Some(now);
        true
    }
}
