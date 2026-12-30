// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every server of the inventory in one list, discovered or manual, with what it
//! inherits and the names it can be designated by.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::Query;
use super::{
    AlertColour, Applied, FilingRule, Folder, FolderId, Identity, IdentityError, IdentityScope,
    Inventory, Jump, Known, MethodGroup, Organisation, ServerId, ServerSettings, SmartView,
    SudoScope, TagRule, organisation,
};
use crate::{discovery::Access, recording::Record, settings::TicketDelegation};

/// A server of the inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What designates it.
    pub id: ServerId,
    /// Its name; the full one for a discovered server.
    pub name: String,
    /// Its host name or IP address; empty when the SSH configuration says it.
    pub address: String,
    /// The name of the SSH configuration whose options apply to it.
    pub link: Option<String>,
    /// The folder holding it.
    pub folder: FolderId,
    /// The tags of the user.
    pub tags: Vec<String>,
    /// Those its folders give it, from the top.
    pub inherited: Vec<String>,
    /// The tags the rules give it.
    pub ruled: Vec<String>,
    /// The host groups of the directory, which the user cannot change.
    pub groups: Vec<String>,
    /// Other names it answers to.
    pub aliases: Vec<String>,
    /// Whether the rules let the user open it; absent for a manual server.
    pub access: Option<Access>,
    /// Its own settings.
    pub settings: ServerSettings,
    /// The identities it defines for itself alone.
    pub identities: Vec<Identity>,
}

/// Where an applied setting comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The server itself.
    Server,
    /// A folder above it.
    Folder(FolderId),
    /// The identity a session is opened with.
    Identity,
}

/// A setting of the inventory that applies to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inherited<T> {
    /// What applies.
    pub value: T,
    /// Where it was set.
    pub from: Source,
}

/// The tags every rule fitting a server gives it, each once, in order.
fn ruled(rules: &[TagRule], name: &str, groups: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut tags: Vec<String> = rules
        .iter()
        .filter(|rule| rule.criterion.fits(name, groups))
        .flat_map(|rule| &rule.tags)
        .filter(|tag| seen.insert(key(tag)))
        .cloned()
        .collect();
    tags.sort_by_key(|tag| key(tag));
    tags
}

/// What the password of `sudo` kept for an account name does on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sudo {
    /// No scope was ever said: it is offered wherever passwords are filled, as
    /// before scopes existed.
    Follows,
    /// Its scope reaches the server: offered, and passwords are filled.
    Offered,
    /// Its scope does not reach the server.
    Withheld,
}

/// Servers that may be opened together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Group {
    /// Those of a folder and of the folders it holds.
    Folder(FolderId),
    /// Those carrying a tag, however it is written: their own, one of their
    /// folders', or a group of the directory.
    Tag(String),
}

/// Every tag of a server, as often as it is given.
fn tagged(entry: &Entry) -> impl Iterator<Item = &String> {
    entry
        .tags
        .iter()
        .chain(&entry.inherited)
        .chain(&entry.ruled)
        .chain(&entry.groups)
}

/// What the inventory sets for a server, each setting from the nearest place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effective {
    /// The account.
    pub user: Option<Inherited<String>>,
    /// The port.
    pub port: Option<Inherited<u16>>,
    /// The jump hosts.
    pub jumps: Option<Inherited<Vec<Jump>>>,
    /// The key file.
    pub key_file: Option<Inherited<String>>,
    /// The ways of signing in.
    pub methods: Option<Inherited<Vec<MethodGroup>>>,
    /// The delegation of the ticket.
    pub delegation: Option<Inherited<TicketDelegation>>,
    /// The alert colour.
    pub colour: Option<Inherited<AlertColour>>,
    /// Whether the server is sensitive.
    pub sensitive: Option<Inherited<bool>>,
    /// Whether the server may use the keys of the SSH agent.
    pub forward_agent: Option<Inherited<bool>>,
    /// Whether a session reads the summary of the machine once connected.
    pub summary: Option<Inherited<bool>>,
    /// Whether the kept password is offered at the prompts of `sudo` and `su`.
    pub fill_passwords: Option<Inherited<bool>>,
    /// Whether a session joins a `tmux` session of the server.
    pub resume: Option<Inherited<bool>>,
    /// What a session records of its output.
    pub record: Option<Inherited<Record>>,
    /// The proxy a session goes through, empty when none.
    pub proxy: Option<Inherited<String>>,
    /// The lines typed once the shell is open, the top folder's first.
    pub scripts: Vec<Inherited<String>>,
    /// The lines of variables, the top folder's first.
    pub env: Vec<Inherited<String>>,
    /// The name of the identity opened by default.
    pub identity: Option<Inherited<String>>,
    /// The SSH agent: a socket, `none`, or empty to leave it to the SSH
    /// configuration.
    pub agent: Option<Inherited<String>>,
}

/// What a warning colour is shown with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertLabel {
    /// The folder of the server.
    Folder(String),
    /// The folder discovered servers arrive in.
    Unsorted,
    /// The server, when it is in no folder.
    Server(String),
    /// The identity the session was opened with.
    Identity(String),
}

/// The warning of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// Its colour, never [`AlertColour::Off`].
    pub colour: AlertColour,
    /// What is written on it.
    pub label: AlertLabel,
}

/// Why a typed jump host cannot be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JumpError {
    /// It is not written `[account@]name[:port]`.
    Unreadable,
    /// Several servers bear its name.
    Ambiguous {
        /// What was typed.
        name: String,
        /// How to designate each.
        candidates: Vec<String>,
    },
}

/// The servers of the inventory, ready to be searched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    fill_everywhere: bool,
    sudo: BTreeMap<String, SudoScope>,
    folders: BTreeMap<FolderId, Folder>,
    unsorted: ServerSettings,
    unsorted_tags: Vec<String>,
    views: Vec<SmartView>,
    rules: Vec<FilingRule>,
    tag_rules: Vec<TagRule>,
    identities: Vec<Identity>,
    entries: Vec<Entry>,
    ids: BTreeMap<ServerId, usize>,
    /// The discovered servers, by full name.
    full_names: HashMap<String, usize>,
    /// The manual servers, by name.
    names: HashMap<String, Vec<usize>>,
    aliases: HashMap<String, Vec<usize>>,
    addresses: HashMap<String, Vec<usize>>,
    /// The manual servers whose address the SSH configuration says.
    unplaced: Vec<usize>,
}

/// A name or address as it is looked up.
fn key(text: &str) -> String {
    text.to_lowercase()
}

/// An identifier as it is looked up: the case of a name does not count.
fn canonical(id: &ServerId) -> ServerId {
    match id {
        ServerId::Manual(id) => ServerId::Manual(*id),
        ServerId::Discovered(name) => ServerId::Discovered(key(name)),
    }
}

/// Takes the value of the first place that sets it.
fn take<T: Clone>(slot: &mut Option<Inherited<T>>, value: &Option<T>, from: Source) {
    if slot.is_none() {
        *slot = value.clone().map(|value| Inherited { value, from });
    }
}

impl Catalog {
    /// Brings together the discovered servers and what the user made of them.
    pub fn new(inventory: &Inventory, organisation: &Organisation) -> Self {
        let discovered = inventory.servers().iter().map(|server| {
            let note = organisation.note(&server.name);
            Entry {
                id: ServerId::Discovered(server.name.clone()),
                name: server.name.clone(),
                address: server.name.clone(),
                link: note.and_then(|note| note.link.clone()),
                folder: note.map_or(FolderId::UNSORTED, |note| note.folder),
                tags: note.map_or_else(Vec::new, |note| note.tags.clone()),
                inherited: Vec::new(),
                ruled: Vec::new(),
                groups: server.groups.clone(),
                aliases: note.map_or_else(Vec::new, |note| note.aliases.clone()),
                access: Some(server.access),
                settings: note.map_or_else(Default::default, |note| note.settings.clone()),
                identities: note.map_or_else(Vec::new, |note| note.identities.clone()),
            }
        });
        let manual = organisation.servers().map(|server| Entry {
            id: ServerId::Manual(server.id),
            name: server.name.clone(),
            address: server.address.clone(),
            link: server.link.clone(),
            folder: server.folder,
            tags: server.tags.clone(),
            inherited: Vec::new(),
            ruled: Vec::new(),
            groups: Vec::new(),
            aliases: Vec::new(),
            access: None,
            settings: server.settings.clone(),
            identities: server.identities.clone(),
        });
        let mut entries: Vec<Entry> = discovered.chain(manual).collect();
        entries.sort_by_cached_key(|entry| (key(&entry.name), entry.id.clone()));

        let mut catalog = Self {
            folders: organisation
                .folders()
                .map(|folder| (folder.id, folder.clone()))
                .collect(),
            unsorted: organisation
                .folder_settings(FolderId::UNSORTED)
                .cloned()
                .unwrap_or_default(),
            fill_everywhere: organisation.fills_everywhere(),
            sudo: organisation
                .sudo_scopes()
                .map(|(account, scope)| (account.to_owned(), scope.clone()))
                .collect(),
            ..Self::default()
        };
        catalog.unsorted_tags = organisation
            .folder_tags(FolderId::UNSORTED)
            .unwrap_or_default()
            .to_vec();
        for entry in &mut entries {
            entry.inherited = catalog.passed_tags(entry.folder);
            entry.ruled = ruled(organisation.tag_rules(), &entry.name, &entry.groups);
        }
        catalog.rules = organisation.rules().to_vec();
        catalog.tag_rules = organisation.tag_rules().to_vec();
        catalog.identities = organisation.identities().to_vec();
        catalog.views = organisation.views().cloned().collect();
        catalog
            .views
            .sort_by_cached_key(|view| view.name.to_lowercase());
        for (rank, entry) in entries.iter().enumerate() {
            catalog.ids.insert(canonical(&entry.id), rank);
            match entry.id {
                ServerId::Discovered(_) => {
                    catalog.full_names.insert(key(&entry.name), rank);
                }
                ServerId::Manual(_) => {
                    let named = catalog.names.entry(key(&entry.name)).or_default();
                    named.push(rank);
                }
            }
            for alias in &entry.aliases {
                catalog.aliases.entry(key(alias)).or_default().push(rank);
            }
            if entry.address.is_empty() {
                catalog.unplaced.push(rank);
            } else {
                let there = catalog.addresses.entry(key(&entry.address)).or_default();
                there.push(rank);
            }
        }
        catalog.entries = entries;
        catalog
    }

    /// The tags a folder gives what it holds: its own and those of the folders
    /// above, from the top, each once.
    pub fn passed_tags(&self, folder: FolderId) -> Vec<String> {
        let mut chain: Vec<&[String]> = Vec::new();
        let mut next = folder;
        if next == FolderId::UNSORTED {
            chain.push(&self.unsorted_tags);
        }
        while let Some(found) = self.folders.get(&next) {
            chain.push(&found.tags);
            next = found.parent;
        }
        let mut seen = BTreeSet::new();
        chain
            .into_iter()
            .rev()
            .flatten()
            .filter(|tag| seen.insert(key(tag)))
            .cloned()
            .collect()
    }

    /// Every server, by name.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A server.
    pub fn entry(&self, id: &ServerId) -> Option<&Entry> {
        self.entries.get(*self.ids.get(&canonical(id))?)
    }

    /// The folders of the user.
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders.values()
    }

    /// A folder of the user.
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.get(&id)
    }

    /// The filing rules, in the order they are tried.
    pub fn rules(&self) -> &[FilingRule] {
        &self.rules
    }

    /// The rules giving tags.
    pub fn tag_rules(&self) -> &[TagRule] {
        &self.tag_rules
    }

    /// The saved searches, by name.
    pub fn views(&self) -> &[SmartView] {
        &self.views
    }

    /// Whether a folder is `ancestor` or lies under it.
    pub fn is_within(&self, mut folder: FolderId, ancestor: FolderId) -> bool {
        loop {
            if folder == ancestor {
                return true;
            }
            match self.folders.get(&folder) {
                Some(found) => folder = found.parent,
                None => return false,
            }
        }
    }

    /// The names leading to a folder of the user.
    pub fn path(&self, folder: FolderId) -> String {
        organisation::path_of(&self.folders, folder)
    }

    /// The folder a path leads to.
    pub fn find_folder(&self, path: &str) -> Option<FolderId> {
        organisation::find_in(&self.folders, path)
    }

    /// The servers a name designates, without guessing: a path leads to one; a
    /// full name is that of a discovered server before anything else; then come
    /// the names of manual servers, then the other names.
    pub fn named(&self, text: &str) -> Vec<&Entry> {
        let at = |ranks: &[usize]| -> Vec<&Entry> {
            ranks
                .iter()
                .filter_map(|&rank| self.entries.get(rank))
                .collect()
        };
        if let Some((path, name)) = text.rsplit_once('/') {
            let Some(folder) = self.find_folder(path) else {
                return Vec::new();
            };
            let name = key(name);
            let manual = self.names.get(&name).map_or(&[][..], Vec::as_slice);
            let mut there = at(manual);
            there.retain(|entry| entry.folder == folder);
            if there.is_empty()
                && let Some(&rank) = self.full_names.get(&name)
            {
                there = at(&[rank]);
                there.retain(|entry| entry.folder == folder);
            }
            return there;
        }
        let name = key(text);
        if let Some(&rank) = self.full_names.get(&name) {
            return at(&[rank]);
        }
        self.names
            .get(&name)
            .or_else(|| self.aliases.get(&name))
            .map_or_else(Vec::new, |ranks| at(ranks))
    }

    /// The servers of a group, by name, each as it is designated.
    pub fn members(&self, group: &Group) -> Vec<String> {
        let wanted = match group {
            Group::Tag(tag) => tag.to_lowercase(),
            Group::Folder(_) => String::new(),
        };
        let mut members: Vec<(String, String)> = self
            .entries()
            .iter()
            .filter(|entry| match group {
                Group::Folder(folder) => self.is_within(entry.folder, *folder),
                Group::Tag(_) => tagged(entry).any(|tag| tag.to_lowercase() == wanted),
            })
            .map(|entry| (entry.name.to_lowercase(), self.designation(entry)))
            .collect();
        members.sort();
        members
            .into_iter()
            .map(|(_, designation)| designation)
            .collect()
    }

    /// The folders and then the tags that hold servers, each with its name and
    /// how many.
    pub fn groups(&self) -> Vec<(Group, String, usize)> {
        let mut folders: Vec<(Group, String, usize)> = self
            .folders()
            .map(|folder| {
                let held = self
                    .entries()
                    .iter()
                    .filter(|entry| self.is_within(entry.folder, folder.id))
                    .count();
                (Group::Folder(folder.id), self.path(folder.id), held)
            })
            .filter(|&(.., held)| held > 0)
            .collect();
        folders.sort_by_cached_key(|(_, name, _)| name.to_lowercase());
        // Each tag under the first spelling met.
        let mut tags = BTreeMap::<String, (String, usize)>::new();
        for entry in self.entries() {
            let mut counted = BTreeSet::new();
            for tag in tagged(entry) {
                let key = tag.to_lowercase();
                if counted.insert(key.clone()) {
                    tags.entry(key).or_insert_with(|| (tag.clone(), 0)).1 += 1;
                }
            }
        }
        folders.extend(
            tags.into_values()
                .map(|(name, held)| (Group::Tag(name.clone()), name, held)),
        );
        folders
    }

    /// The servers a name said rather than written may stand for, as they are
    /// designated. A name written exactly stands for itself; else the one that
    /// differs by case, spaces or separators only, the part before the domain
    /// being enough; else those of a tag or folder of that name; else what the
    /// search of the inventory finds.
    pub fn meant(&self, text: &str) -> Vec<String> {
        let mut found = self.called(text);
        if found.is_empty() && !plain(text).is_empty() {
            found = self.found_by(text);
        }
        found
    }

    /// The servers, or the group, going by this name.
    fn called(&self, text: &str) -> Vec<String> {
        let exact = self.named(text);
        if !exact.is_empty() {
            return exact.iter().map(|entry| self.designation(entry)).collect();
        }
        let said = plain(text);
        if said.is_empty() {
            return Vec::new();
        }
        let close = |entry: &&Entry| {
            let short = entry.name.split('.').next().unwrap_or_default();
            plain(&entry.name) == said || plain(short) == said
        };
        let found: Vec<&Entry> = self.entries.iter().filter(close).collect();
        if !found.is_empty() {
            return self.designations(found);
        }
        let tag = self
            .entries
            .iter()
            .flat_map(tagged)
            .find(|tag| plain(tag) == said)
            .map(|tag| Group::Tag(tag.clone()));
        let group = tag.or_else(|| {
            self.folders()
                .find(|folder| plain(&folder.name) == said || plain(&self.path(folder.id)) == said)
                .map(|folder| Group::Folder(folder.id))
        });
        group.map_or_else(Vec::new, |group| self.members(&group))
    }

    /// What the search of the inventory finds. Where the names of some servers
    /// hold every word, those are meant: a group whose name holds one of them
    /// would otherwise bring all its members.
    fn found_by(&self, text: &str) -> Vec<String> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let by_name: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| {
                let name = entry.name.to_lowercase();
                words.iter().all(|word| name.contains(word))
            })
            .collect();
        if !by_name.is_empty() {
            return self.designations(by_name);
        }
        let query = Query::new(text, self);
        let matching = self.entries.iter().filter(|entry| query.matches(entry));
        self.designations(matching.collect())
    }

    fn designations(&self, entries: Vec<&Entry>) -> Vec<String> {
        let mut found: Vec<String> = entries
            .into_iter()
            .map(|entry| self.designation(entry))
            .collect();
        found.sort();
        found
    }

    /// What several names said stand for together, each server once; a name
    /// nothing answers to stays as said.
    ///
    /// A name of several words may come cut in pieces: unless one of them is a
    /// server written exactly, what they stand for together comes first.
    pub fn meant_all(&self, names: &[String]) -> Vec<String> {
        if names.len() > 1 && names.iter().all(|name| self.named(name).is_empty()) {
            let together = self.meant(&names.join(" "));
            if !together.is_empty() {
                return together;
            }
        }
        let mut all: Vec<String> = Vec::new();
        for name in names {
            let mut found = self.meant(name);
            if found.is_empty() {
                found.push(name.clone());
            }
            found.retain(|server| !all.contains(server));
            all.append(&mut found);
        }
        all
    }

    /// The shortest way to write a server so that it alone is designated.
    pub fn designation(&self, entry: &Entry) -> String {
        match self.named(&entry.name).as_slice() {
            [only] if only.id == entry.id => entry.name.clone(),
            _ => format!("{}/{}", self.path(entry.folder), entry.name),
        }
    }

    /// The servers at a host name or IP address, those the SSH configuration
    /// places left aside.
    pub fn at_address(&self, host: &str) -> impl Iterator<Item = &Entry> {
        self.addresses
            .get(&key(host))
            .into_iter()
            .flatten()
            .filter_map(|&rank| self.entries.get(rank))
    }

    /// The servers whose address the SSH configuration says.
    pub fn unplaced(&self) -> impl Iterator<Item = &Entry> {
        self.unplaced
            .iter()
            .filter_map(|&rank| self.entries.get(rank))
    }

    /// The tags put on a folder itself.
    pub fn folder_tags(&self, folder: FolderId) -> &[String] {
        if folder == FolderId::UNSORTED {
            return &self.unsorted_tags;
        }
        self.folders
            .get(&folder)
            .map_or(&[], |folder| folder.tags.as_slice())
    }

    /// What the folder discovered servers arrive in sets.
    pub fn unsorted_settings(&self) -> &ServerSettings {
        &self.unsorted
    }

    /// A jump host as it is typed.
    pub fn written(&self, jump: &Jump) -> String {
        let (server, user, port) = match jump {
            Jump::Written(text) => return text.clone(),
            Jump::Server { server, user, port } => (server, user, port),
        };
        let mut written = match (self.entry(server), server) {
            (Some(entry), _) => self.designation(entry),
            (None, ServerId::Discovered(name)) => name.clone(),
            (None, ServerId::Manual(id)) => format!("#{id}"),
        };
        if let Some(user) = user {
            written = format!("{user}@{written}");
        }
        if let Some(port) = port {
            written = format!("{written}:{port}");
        }
        written
    }

    /// The jump host a text typed `[account@]name[:port]` stands for: a server
    /// of the inventory when the name designates one, the text itself
    /// otherwise.
    pub fn jump(&self, typed: &str) -> Result<Jump, JumpError> {
        let typed = typed.trim();
        let (user, address) = match typed.rsplit_once('@') {
            Some((user, address)) => (Some(user), address),
            None => (None, typed),
        };
        let (name, port) = match address.rsplit_once(':') {
            Some((name, port)) if !name.contains(':') => {
                let port = port.parse().ok().filter(|port| *port > 0);
                (name, Some(port.ok_or(JumpError::Unreadable)?))
            }
            _ => (address, None),
        };
        match self.named(name).as_slice() {
            [] if organisation::is_destination(typed) => Ok(Jump::Written(typed.to_owned())),
            [] => Err(JumpError::Unreadable),
            [only] if user.is_none_or(organisation::is_account) => Ok(Jump::Server {
                server: only.id.clone(),
                user: user.map(str::to_owned),
                port,
            }),
            [_] => Err(JumpError::Unreadable),
            several => {
                let mut candidates: Vec<String> = several
                    .iter()
                    .map(|entry| self.designation(entry))
                    .collect();
                candidates.sort();
                Err(JumpError::Ambiguous {
                    name: name.to_owned(),
                    candidates,
                })
            }
        }
    }

    /// Whether the prompts of `sudo` and `su` are filled where nothing says.
    pub fn fills_everywhere(&self) -> bool {
        self.fill_everywhere
    }

    /// What the password of `sudo` kept for an account name does on a server of
    /// the inventory, or on a destination that is none (`entry` is `None`).
    pub fn sudo_for(&self, account: &str, entry: Option<&Entry>) -> Sudo {
        match self.sudo.get(account) {
            None => Sudo::Follows,
            Some(SudoScope::Everywhere) => Sudo::Offered,
            Some(SudoScope::Off) => Sudo::Withheld,
            Some(SudoScope::Targets {
                tags: wanted,
                servers,
            }) => {
                let carried = entry.is_some_and(|entry| {
                    servers
                        .iter()
                        .any(|server| canonical(server) == canonical(&entry.id))
                        || tagged(entry)
                            .any(|tag| wanted.iter().any(|wanted| key(wanted) == key(tag)))
                });
                if carried {
                    Sudo::Offered
                } else {
                    Sudo::Withheld
                }
            }
        }
    }

    /// Whether some server, folder or rule still carries `tag`.
    pub fn tag_in_use(&self, tag: &str) -> bool {
        let same = |other: &String| key(other) == key(tag);
        self.entries.iter().any(|entry| tagged(entry).any(same))
            || self
                .folders
                .values()
                .any(|folder| folder.tags.iter().any(same))
            || self.tag_rules.iter().any(|rule| rule.tags.iter().any(same))
    }

    /// The accounts whose password of `sudo` is offered on tags that nothing
    /// carries any more and on servers that no longer exist, which can
    /// therefore never be offered.
    pub fn sudo_unreachable(&self) -> Vec<String> {
        self.sudo
            .iter()
            .filter_map(|(account, scope)| match scope {
                SudoScope::Targets { tags, servers }
                    if !tags.iter().any(|tag| self.tag_in_use(tag))
                        && !servers.iter().any(|server| self.entry(server).is_some()) =>
                {
                    Some(account.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// What the inventory sets for a server.
    pub fn effective(&self, entry: &Entry) -> Effective {
        let mut effective = Effective::default();
        let mut apply = |settings: &ServerSettings, from| {
            take(&mut effective.user, &settings.user, from);
            take(&mut effective.port, &settings.port, from);
            take(&mut effective.jumps, &settings.jumps, from);
            take(&mut effective.key_file, &settings.key_file, from);
            take(&mut effective.methods, &settings.methods, from);
            take(&mut effective.delegation, &settings.delegation, from);
            take(&mut effective.colour, &settings.colour, from);
            take(&mut effective.sensitive, &settings.sensitive, from);
            take(&mut effective.forward_agent, &settings.forward_agent, from);
            take(&mut effective.summary, &settings.summary, from);
            take(
                &mut effective.fill_passwords,
                &settings.fill_passwords,
                from,
            );
            take(&mut effective.resume, &settings.resume, from);
            take(&mut effective.record, &settings.record, from);
            take(&mut effective.proxy, &settings.proxy, from);
            take(&mut effective.identity, &settings.identity, from);
            take(&mut effective.agent, &settings.agent, from);
        };
        // From the server up; an empty line stops what is above it.
        let mut cut = false;
        let mut scripts = Vec::new();
        let mut gather = |settings: &ServerSettings, from| match settings.script.as_deref() {
            Some("") => cut = true,
            Some(line) if !cut => scripts.push(Inherited {
                value: line.to_owned(),
                from,
            }),
            _ => {}
        };
        apply(&entry.settings, Source::Server);
        gather(&entry.settings, Source::Server);
        let mut next = entry.folder;
        loop {
            if next == FolderId::UNSORTED {
                apply(&self.unsorted, Source::Folder(next));
                gather(&self.unsorted, Source::Folder(next));
                break;
            }
            let Some(folder) = self.folders.get(&next) else {
                break;
            };
            apply(&folder.settings, Source::Folder(next));
            gather(&folder.settings, Source::Folder(next));
            next = folder.parent;
        }
        scripts.reverse();
        effective.scripts = scripts;
        effective.env = self.gathered(entry, |settings| settings.env.as_deref());
        effective
    }

    /// The folders above a server, the nearest first, as far as they are known.
    fn chain(&self, folder: FolderId) -> Vec<FolderId> {
        let mut chain = Vec::new();
        let mut next = folder;
        while let Some(found) = self.folders.get(&next) {
            chain.push(next);
            next = found.parent;
        }
        chain
    }

    /// The identities that apply to a server, whatever is offered, by name: the
    /// global ones, each hidden by one of the same name defined in a folder
    /// above the server, the nearest folder first.
    fn visible(&self, entry: &Entry) -> BTreeMap<String, Known> {
        let mut seen = self.visible_in(entry.folder);
        // What the server defines for itself is the nearest of all.
        for identity in &entry.identities {
            let known = Known {
                identity: identity.clone(),
                scope: IdentityScope::Server(entry.id.clone()),
            };
            seen.insert(key(&identity.name), known);
        }
        seen
    }

    /// The same for what a folder holds.
    fn visible_in(&self, folder: FolderId) -> BTreeMap<String, Known> {
        let mut seen: BTreeMap<String, Known> = self
            .identities
            .iter()
            .map(|identity| {
                let known = Known {
                    identity: identity.clone(),
                    scope: IdentityScope::Global,
                };
                (key(&identity.name), known)
            })
            .collect();
        // From the top: what is nearer comes last and takes the name.
        for folder in self.chain(folder).into_iter().rev() {
            for identity in &self.folders[&folder].identities {
                let known = Known {
                    identity: identity.clone(),
                    scope: IdentityScope::Folder(folder),
                };
                seen.insert(key(&identity.name), known);
            }
        }
        seen
    }

    /// Every identity of the organisation: the global ones by name, then those
    /// of the folders, by path and name.
    pub fn all_identities(&self) -> Vec<Known> {
        let mut known: Vec<Known> = self
            .identities
            .iter()
            .map(|identity| Known {
                identity: identity.clone(),
                scope: IdentityScope::Global,
            })
            .collect();
        known.sort_by_cached_key(|known| key(&known.identity.name));
        let mut folders: Vec<(String, FolderId)> = self
            .folders
            .keys()
            .map(|&folder| (key(&self.path(folder)), folder))
            .collect();
        folders.sort();
        for (_, folder) in folders {
            let mut held: Vec<Known> = self.folders[&folder]
                .identities
                .iter()
                .map(|identity| Known {
                    identity: identity.clone(),
                    scope: IdentityScope::Folder(folder),
                })
                .collect();
            held.sort_by_cached_key(|known| key(&known.identity.name));
            known.extend(held);
        }
        let mut servers: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| !entry.identities.is_empty())
            .collect();
        servers.sort_by_cached_key(|entry| (key(&entry.name), entry.id.clone()));
        for entry in servers {
            let mut held: Vec<Known> = entry
                .identities
                .iter()
                .map(|identity| Known {
                    identity: identity.clone(),
                    scope: IdentityScope::Server(entry.id.clone()),
                })
                .collect();
            held.sort_by_cached_key(|known| key(&known.identity.name));
            known.extend(held);
        }
        known
    }

    /// The names of every identity defined anywhere, once each, sorted.
    pub fn identity_names(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut names: Vec<String> = self
            .all_identities()
            .into_iter()
            .map(|known| known.identity.name)
            .filter(|name| seen.insert(key(name)))
            .collect();
        names.sort_by_cached_key(|name| key(name));
        names
    }

    /// The identities a folder makes available to what it holds, the nearest
    /// first, those of the whole organisation last.
    pub fn identities_in(&self, folder: FolderId) -> Vec<Known> {
        self.nearest_first(folder, self.visible_in(folder))
    }

    /// The identities a server may be opened with: its own, then those visible
    /// from its folder, the nearest first.
    pub fn identities_for(&self, entry: &Entry) -> Vec<Known> {
        self.nearest_first(entry.folder, self.visible(entry))
    }

    fn nearest_first(&self, folder: FolderId, seen: BTreeMap<String, Known>) -> Vec<Known> {
        let depth = |known: &Known| match &known.scope {
            IdentityScope::Server(_) => 0,
            IdentityScope::Folder(held) => self
                .chain(folder)
                .iter()
                .position(|above| above == held)
                .map_or(usize::MAX - 1, |at| at + 1),
            IdentityScope::Global => usize::MAX,
        };
        let mut known: Vec<Known> = seen.into_values().collect();
        known.sort_by_cached_key(|known| (depth(known), key(&known.identity.name)));
        known
    }

    /// What the inventory sets for a server opened with an identity: the
    /// `choice` if there is one, else the default of the server or of its
    /// folders, else none, and the settings are then those of `effective`.
    /// What the identity sets replaces what the server and its folders say.
    /// A default that is gone or single use does not serve and is reported.
    pub fn effective_as(
        &self,
        entry: &Entry,
        choice: Option<&str>,
    ) -> Result<Applied, IdentityError> {
        let mut effective = self.effective(entry);
        let mut missing = None;
        let known = match choice {
            // Chosen apart from every identity: the settings as they are.
            Some(name) if name.trim().is_empty() => None,
            Some(name) => {
                let wanted = key(name.trim());
                let offered = self.identities_for(entry);
                let found = offered
                    .into_iter()
                    .find(|known| key(&known.identity.name) == wanted);
                Some(found.ok_or_else(|| IdentityError::Unknown(name.to_owned()))?)
            }
            None => match effective.identity.as_ref().map(|name| name.value.clone()) {
                None => None,
                Some(name) => {
                    let found = self
                        .visible(entry)
                        .remove(&key(name.trim()))
                        .filter(|known| !known.identity.single_use);
                    if found.is_none() {
                        missing = Some(name);
                    }
                    found
                }
            },
        };
        if let Some(known) = &known {
            let identity = &known.identity;
            let from = Source::Identity;
            fn set<T: Clone>(slot: &mut Option<Inherited<T>>, value: &Option<T>, from: Source) {
                if let Some(value) = value {
                    *slot = Some(Inherited {
                        value: value.clone(),
                        from,
                    });
                }
            }
            set(&mut effective.user, &identity.user, from);
            set(&mut effective.methods, &identity.methods, from);
            set(&mut effective.key_file, &identity.key_file, from);
        }
        Ok(Applied {
            effective,
            identity: known,
            missing,
        })
    }

    /// The lines a server and its folders add one to another, the top folder's
    /// first; an empty line stops what is above it.
    fn gathered(
        &self,
        entry: &Entry,
        line: impl Fn(&ServerSettings) -> Option<&str>,
    ) -> Vec<Inherited<String>> {
        let mut lines = Vec::new();
        let mut settings = Some((&entry.settings, Source::Server));
        let mut next = Some(entry.folder);
        while let Some((held, from)) = settings {
            match line(held) {
                Some("") => break,
                Some(line) => lines.push(Inherited {
                    value: line.to_owned(),
                    from,
                }),
                None => {}
            }
            settings = next.and_then(|folder| {
                let from = Source::Folder(folder);
                if folder == FolderId::UNSORTED {
                    next = None;
                    return Some((&self.unsorted, from));
                }
                let held = self.folders.get(&folder)?;
                next = Some(held.parent);
                Some((&held.settings, from))
            });
        }
        lines.reverse();
        lines
    }

    /// Where the passwords of the inventory for a server are looked for: the
    /// server, then its folders, the nearest first.
    pub fn places(&self, entry: &Entry) -> Vec<String> {
        let mut places = vec![server_place(&entry.id)];
        let mut next = entry.folder;
        while next != FolderId::ROOT {
            places.push(folder_place(next));
            let Some(folder) = self.folders.get(&next) else {
                break;
            };
            next = folder.parent;
        }
        places
    }

    /// The passwords the vault keeps for an account of a server or a folder
    /// that an identity of the same account now stands for, each with the place
    /// it goes to: an identity keeps its password under no account. Only an
    /// identity defined where the password is kept, or the default of a server,
    /// takes it, so that the password is still sent as before.
    pub fn legacy_moves(
        &self,
        entries: &[crate::vault::SecretId],
    ) -> Vec<(crate::vault::SecretId, crate::vault::SecretId)> {
        use crate::vault::SecretId;
        entries
            .iter()
            .filter_map(|entry| {
                let SecretId::Inventory { place, account } = entry else {
                    return None;
                };
                if account.is_empty() || place.starts_with("identity:") {
                    return None;
                }
                let signs_in = |identity: &&Identity| identity.user.as_deref() == Some(account);
                let found = if place.starts_with("folder:") {
                    let folder = self
                        .folders
                        .values()
                        .find(|f| folder_place(f.id) == *place)?;
                    folder.identities.iter().find(signs_in)?.id
                } else {
                    let server = self
                        .entries
                        .iter()
                        .find(|e| server_place(&e.id) == *place)?;
                    match server.identities.iter().find(signs_in) {
                        Some(own) => own.id,
                        None => {
                            let name = self.effective(server).identity?.value;
                            let known = self.visible(server).remove(&key(name.trim()))?;
                            Some(&known.identity).filter(signs_in)?.id
                        }
                    }
                };
                Some((
                    entry.clone(),
                    SecretId::Inventory {
                        place: identity_place(found),
                        account: String::new(),
                    },
                ))
            })
            .collect()
    }

    /// The name of the folder or server a password is kept for, while it is
    /// there.
    pub fn place_name(&self, place: &str) -> Option<String> {
        if place.starts_with("identity:") {
            return self
                .all_identities()
                .into_iter()
                .find(|known| identity_place(known.identity.id) == place)
                .map(|known| known.identity.name);
        }
        if let Some(folder) = self.entries.iter().find_map(|entry| {
            self.places(entry)
                .into_iter()
                .position(|held| held == place)
                .map(|rank| (entry, rank))
        }) {
            let (entry, rank) = folder;
            return Some(match rank {
                0 => entry.name.clone(),
                _ => {
                    let number = place.strip_prefix("folder:")?.parse().ok()?;
                    self.path(FolderId(number))
                }
            });
        }
        let number = place.strip_prefix("folder:")?.parse().ok()?;
        let folder = FolderId(number);
        self.folders
            .contains_key(&folder)
            .then(|| self.path(folder))
    }

    /// The warning a session on a server is shown with.
    pub fn alert(&self, entry: &Entry) -> Option<Alert> {
        let colour = self.effective(entry).colour?.value;
        if colour == AlertColour::Off {
            return None;
        }
        let label = if entry.folder == FolderId::UNSORTED {
            AlertLabel::Unsorted
        } else {
            self.folders.get(&entry.folder).map_or_else(
                || AlertLabel::Server(entry.name.clone()),
                |folder| AlertLabel::Folder(folder.name.clone()),
            )
        };
        Some(Alert { colour, label })
    }
}

/// How a server is designated by the passwords kept for it.
pub(crate) fn server_place(id: &ServerId) -> String {
    match id {
        ServerId::Manual(id) => format!("manual:{id}"),
        ServerId::Discovered(name) => format!("name:{name}"),
    }
}

/// Where the password of an identity is kept in the vault, under no account:
/// the one the identity names is checked when it is offered. It is the number
/// of the identity, which neither a new name nor a new account changes.
pub(crate) fn identity_place(id: u64) -> String {
    format!("identity:{id}")
}

/// How a folder is designated by the passwords kept for it.
pub(crate) fn folder_place(folder: FolderId) -> String {
    format!("folder:{}", folder.0)
}

/// A name without its case, spaces and separators, to compare what is said.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|letter| !letter.is_whitespace() && !"-_./".contains(*letter))
        .flat_map(char::to_lowercase)
        .collect()
}
