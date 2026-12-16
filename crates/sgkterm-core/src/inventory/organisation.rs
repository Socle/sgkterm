// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the user does with the inventory: folders, manual servers, tags, and
//! what they note of discovered servers. It is kept in a file of its own,
//! written by their actions alone, so that the list of discovered servers can be
//! read anew without losing any of it.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    net::Ipv6Addr,
    path::Path,
};

use serde::{Deserialize, Serialize};

use super::{FolderId, Identity, IdentityScope, Inventory, Jump, ServerId, ServerSettings, query};
use crate::{
    ServerAddress, files,
    ssh::{matches_pattern, printable},
};

pub(super) mod exchange;

/// The newest version of the file this one reads. A file stays in the oldest
/// version that holds all it says.
const VERSION: u32 = 15;
/// The first version with the scope of the passwords of `sudo`.
const WITH_SUDO_SCOPES: u32 = 15;
/// The first version with a choice of SSH agent.
const WITH_AGENT: u32 = 14;
/// The first version with named identities.
const WITH_IDENTITIES: u32 = 13;
/// The first version with variables for sessions.
const WITH_VARIABLES: u32 = 12;
/// The first version with rules giving tags.
const WITH_TAG_RULES: u32 = 11;
/// The first version whose rules may name several groups.
const WITH_GROUP_LISTS: u32 = 10;
/// That of an organisation filling the prompts of `sudo` everywhere.
const FILLING_EVERYWHERE: u32 = 9;
/// That of an organisation reaching servers through a proxy.
const WITH_PROXY: u32 = 8;
/// That of an organisation recording sessions.
const WITH_RECORD: u32 = 7;
/// That of an organisation joining `tmux` sessions.
const WITH_RESUME: u32 = 6;
/// That of an organisation holding opening scripts or filling passwords.
const WITH_SCRIPTS: u32 = 5;
/// That of an organisation asking for the summary of machines.
const WITH_SUMMARY: u32 = 4;
/// That of an organisation lending the agent to servers.
const WITH_LENDING: u32 = 3;
/// That of an organisation marking servers sensitive.
const WITH_MARKS: u32 = 2;
const WITHOUT_MARKS: u32 = 1;
/// A larger file is something else.
const LARGEST: u64 = 16 * 1024 * 1024;
/// The first identifier the user's folders and servers can take.
const FIRST: u64 = 2;

/// A folder of the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    /// What designates it, whatever its name.
    pub id: FolderId,
    /// Its name, unique among its neighbours.
    pub name: String,
    /// The folder holding it.
    pub parent: FolderId,
    /// The tags everything in it carries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// What its content inherits.
    #[serde(default, skip_serializing_if = "ServerSettings::is_default")]
    pub settings: ServerSettings,
    /// The identities it defines for what it holds.
    #[serde(default, rename = "identity", skip_serializing_if = "Vec::is_empty")]
    pub identities: Vec<Identity>,
}

/// A server the user added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualServer {
    /// What designates it, whatever its name.
    pub id: u64,
    /// Its name, unique in its folder.
    pub name: String,
    /// Its host name or IP address; empty when it is linked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// The name of the SSH configuration that says where and how to open it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The folder holding it.
    pub folder: FolderId,
    /// Its tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Its own settings.
    #[serde(default, skip_serializing_if = "ServerSettings::is_default")]
    pub settings: ServerSettings,
    /// The identities it defines for itself alone.
    #[serde(default, rename = "identity", skip_serializing_if = "Vec::is_empty")]
    pub identities: Vec<Identity>,
}

/// What the user noted of a discovered server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    /// The full name of the server.
    pub name: String,
    /// The folder holding it.
    pub folder: FolderId,
    /// The tags of the user, beside the groups of the directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Names it also answers to, from the manual servers merged into it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The name of the SSH configuration whose options apply to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Whether a manual server was merged into it: no other is then proposed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
    /// Its own settings.
    #[serde(default, skip_serializing_if = "ServerSettings::is_default")]
    pub settings: ServerSettings,
    /// The identities it defines for itself alone.
    #[serde(default, rename = "identity", skip_serializing_if = "Vec::is_empty")]
    pub identities: Vec<Identity>,
}

/// A saved search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartView {
    /// What designates it, whatever its name.
    pub id: u64,
    /// Its name, unique among the views.
    pub name: String,
    /// What it asks of the servers.
    pub query: String,
}

/// What a filing rule looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Criterion {
    /// A host group of the directory, whatever its case.
    Group(String),
    /// Several host groups: being in any one of them is enough.
    Groups(Vec<String>),
    /// The full name, where `*` stands for any text and `?` for one character.
    Name(String),
}

impl Criterion {
    /// The group, groups or pattern looked for.
    pub fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Group(text) | Self::Name(text) => text.into(),
            Self::Groups(groups) => groups.join(", ").into(),
        }
    }

    /// The groups looked for; none for a pattern of names.
    pub(crate) fn groups(&self) -> &[String] {
        match self {
            Self::Group(group) => std::slice::from_ref(group),
            Self::Groups(groups) => groups,
            Self::Name(_) => &[],
        }
    }

    /// Whether nothing is looked for.
    pub(crate) fn is_empty(&self) -> bool {
        self.text().is_empty()
    }

    /// Whether a server of this name, in these groups, is one looked for.
    pub(crate) fn fits(&self, name: &str, groups: &[String]) -> bool {
        match self {
            Self::Group(_) | Self::Groups(_) => self
                .groups()
                .iter()
                .any(|wanted| groups.iter().any(|group| same(group, wanted))),
            Self::Name(pattern) => matches_pattern(&pattern.to_lowercase(), &name.to_lowercase()),
        }
    }

    /// Trimmed, when it looks for something. Several groups are each said
    /// once, and a single one is written as a rule of one group.
    fn checked(&self) -> Result<Self, OrganisationError> {
        let trimmed = |text: &str| {
            let text = text.trim();
            if text.is_empty() || text.chars().any(char::is_control) {
                return Err(OrganisationError::BadPattern);
            }
            Ok(text.to_owned())
        };
        Ok(match self {
            Self::Group(group) => Self::Group(trimmed(group)?),
            Self::Name(name) => Self::Name(trimmed(name)?),
            Self::Groups(groups) => {
                let mut kept: Vec<String> = Vec::new();
                for group in groups {
                    let group = trimmed(group)?;
                    if !kept.iter().any(|held| same(held, &group)) {
                        kept.push(group);
                    }
                }
                match kept.len() {
                    0 => return Err(OrganisationError::BadPattern),
                    1 => Self::Group(kept.remove(0)),
                    _ => Self::Groups(kept),
                }
            }
        })
    }
}

/// A rule placing a discovered server in a folder when it arrives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilingRule {
    /// What designates it.
    pub id: u64,
    /// The folder it files into.
    pub folder: FolderId,
    /// The servers it applies to.
    pub criterion: Criterion,
}

/// A rule giving tags to the servers it fits, for as long as it fits them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagRule {
    /// What designates it.
    pub id: u64,
    /// The tags it gives.
    pub tags: Vec<String>,
    /// The servers it applies to.
    pub criterion: Criterion,
}

/// A manual server and the discovered one that designates the same machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duplicate {
    /// The manual server.
    pub manual: u64,
    /// The full name of the discovered one.
    pub discovered: String,
}

/// A merge the user does not want.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Refused {
    server: u64,
    discovered: String,
}

/// A manual server to be added or saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewServer {
    /// Its name.
    pub name: String,
    /// Its host name or IP address; empty when it is linked.
    pub address: String,
    /// The name of the SSH configuration it is linked to.
    pub link: Option<String>,
    /// The folder to put it in.
    pub folder: FolderId,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its own settings.
    pub settings: ServerSettings,
}

/// Why the organisation was not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrganisationError {
    /// This name cannot be used.
    BadName(String),
    /// This name is taken where it would go.
    NameTaken(String),
    /// This is neither a host name nor an IP address.
    BadAddress(String),
    /// This account cannot be used.
    BadAccount(String),
    /// A port is between 1 and 65535.
    BadPort,
    /// This jump host cannot be read.
    BadJump(String),
    /// A key file is a path.
    BadKeyFile,
    /// This agent is neither `none` nor the absolute path of a socket.
    BadAgent(String),
    /// An opening script is lines of text, without control characters.
    BadScript,
    /// Variables are written `NAME=value`, separated by semicolons.
    BadVariables,
    /// This proxy cannot be used, for this reason.
    BadProxy(String),
    /// At least one way of signing in is needed, each named once.
    NoMethod,
    /// This tag cannot be used.
    BadTag(String),
    /// The folder is gone.
    NoSuchFolder,
    /// The server is gone.
    NoSuchServer,
    /// The folder to file into, and the whole inventory, cannot be changed that
    /// way.
    FixedFolder,
    /// A folder cannot hold itself.
    FolderCycle,
    /// A view needs something to search.
    BadQuery,
    /// The view is gone.
    NoSuchView,
    /// A rule needs a group or a pattern.
    BadPattern,
    /// The identity is gone.
    NoSuchIdentity,
    /// The rule is gone.
    NoSuchRule,
    /// A rule giving tags needs one.
    NoTag,
    /// A password of `sudo` is kept for an account name.
    NoAccount,
}

/// Why the file of the organisation was not read. It is then never written over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The file exists and cannot be read.
    Unreadable(String),
    /// The file does not describe an organisation.
    Damaged(String),
    /// The file comes from a newer version.
    Newer,
}

/// The file as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default)]
    next_id: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fill_passwords_everywhere: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unsorted_tags: Vec<String>,
    #[serde(default)]
    unsorted: ServerSettings,
    #[serde(default, rename = "folder")]
    folders: Vec<Folder>,
    #[serde(default, rename = "server")]
    servers: Vec<ManualServer>,
    #[serde(default, rename = "discovered")]
    notes: Vec<Note>,
    #[serde(default, rename = "view")]
    views: Vec<SmartView>,
    #[serde(default, rename = "rule")]
    rules: Vec<FilingRule>,
    #[serde(default, rename = "tag_rule", skip_serializing_if = "Vec::is_empty")]
    tag_rules: Vec<TagRule>,
    #[serde(default)]
    refused: Vec<Refused>,
    #[serde(default, rename = "identity", skip_serializing_if = "Vec::is_empty")]
    identities: Vec<Identity>,
    #[serde(default, skip_serializing_if = "is_unnumbered")]
    identity_top: u64,
    #[serde(default, rename = "sudo", skip_serializing_if = "Vec::is_empty")]
    sudo: Vec<SudoEntry>,
}

/// Where a password of `sudo` kept in the vault is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SudoScope {
    /// On every server.
    Everywhere,
    /// On the servers carrying one of these tags (their own, those of their
    /// folders, those a rule gives them, or a group of the directory), and on
    /// these servers.
    Targets {
        /// The tags.
        tags: Vec<String>,
        /// The servers, each by what designates it.
        servers: Vec<ServerId>,
    },
    /// Nowhere: the password is kept, and not offered.
    Off,
}

/// How a scope is written in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SudoKind {
    All,
    Tags,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SudoEntry {
    account: String,
    scope: SudoKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    servers: Vec<ServerId>,
}

fn is_unnumbered(top: &u64) -> bool {
    *top == 0
}

/// The folders and servers of the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organisation {
    next_id: u64,
    /// Whether the prompts of `sudo` and `su` are filled wherever no folder or
    /// server says otherwise.
    fill_everywhere: bool,
    /// Settings of the folder discovered servers arrive in.
    unsorted: ServerSettings,
    /// And its tags.
    unsorted_tags: Vec<String>,
    folders: BTreeMap<FolderId, Folder>,
    servers: BTreeMap<u64, ManualServer>,
    /// By name in lower case.
    notes: BTreeMap<String, Note>,
    views: BTreeMap<u64, SmartView>,
    /// In the order they are tried.
    rules: Vec<FilingRule>,
    /// All of them apply, whatever their order.
    tag_rules: Vec<TagRule>,
    refused: Vec<Refused>,
    /// The identities of the whole organisation.
    identities: Vec<Identity>,
    /// The highest number ever given to an identity, so that none is given
    /// twice, even after the last one was deleted.
    identity_top: u64,
    /// Where the password of `sudo` of each account name is offered; an account
    /// with no scope here follows `fill_everywhere`, as before scopes existed.
    sudo: BTreeMap<String, SudoScope>,
}

impl Default for Organisation {
    fn default() -> Self {
        Self {
            next_id: FIRST,
            fill_everywhere: false,
            unsorted: ServerSettings::default(),
            unsorted_tags: Vec::new(),
            folders: BTreeMap::new(),
            servers: BTreeMap::new(),
            notes: BTreeMap::new(),
            views: BTreeMap::new(),
            rules: Vec::new(),
            tag_rules: Vec::new(),
            refused: Vec::new(),
            identities: Vec::new(),
            identity_top: 0,
            sudo: BTreeMap::new(),
        }
    }
}

/// A name of a view, trimmed.
fn view_name(name: &str) -> Result<String, OrganisationError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || disguised(trimmed) {
        return Err(OrganisationError::BadName(name.to_owned()));
    }
    Ok(trimmed.to_owned())
}

/// What a view searches, trimmed.
fn view_query(query: &str) -> Result<String, OrganisationError> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(OrganisationError::BadQuery);
    }
    Ok(trimmed.to_owned())
}

/// Whether a text would not be shown as it is: it holds control characters or
/// characters reversing the reading order, or is too long to be read.
fn disguised(text: &str) -> bool {
    printable(text) != text
}

/// Whether two names differ by their case only, if at all.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A name of a discovered server, as its note is kept under.
fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// A name of a server, trimmed: it must be typable as a destination.
fn server_name(name: &str) -> Result<String, OrganisationError> {
    let trimmed = name.trim();
    if trimmed.starts_with('-')
        || trimmed.contains(['/', '@', ',', ':'])
        || trimmed.is_empty()
        || disguised(trimmed)
    {
        return Err(OrganisationError::BadName(name.to_owned()));
    }
    Ok(trimmed.to_owned())
}

/// A name of a folder, trimmed: it is a part of a path.
fn folder_name(name: &str) -> Result<String, OrganisationError> {
    let trimmed = name.trim();
    // A quote would break the search criterion naming the folder.
    if trimmed.is_empty() || trimmed.contains(['/', '@', ',', ':', '"']) || disguised(trimmed) {
        return Err(OrganisationError::BadName(name.to_owned()));
    }
    Ok(trimmed.to_owned())
}

/// The longest name of an identity.
const LONGEST_IDENTITY_NAME: usize = 64;

/// Whether a text can name an identity: no separator, no control character.
pub(super) fn is_identity_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= LONGEST_IDENTITY_NAME
        && !name.contains(['/', '@', ',', ':', '"'])
        && !name.chars().any(char::is_control)
}

/// A name for the identity that stands for an account written before
/// identities: the account, without what a name cannot hold, and short enough
/// to be told apart by a number.
fn identity_base(user: Option<&str>) -> String {
    let name: String = user
        .unwrap_or_default()
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '@' | ',' | ':' | '"') {
                '_'
            } else {
                c
            }
        })
        .take(LONGEST_IDENTITY_NAME - 8)
        .collect();
    if name.trim().is_empty() {
        "default".to_owned()
    } else {
        name
    }
}

/// An identity as it will be kept: its name trimmed, what it sets checked.
/// The identity as it would be kept, or why it cannot be.
pub fn check_identity(identity: &Identity) -> Result<Identity, OrganisationError> {
    checked_identity(identity.clone())
}

fn checked_identity(mut identity: Identity) -> Result<Identity, OrganisationError> {
    if !is_identity_name(&identity.name) {
        return Err(OrganisationError::BadName(identity.name));
    }
    let name = identity.name.trim();
    identity.name = name.to_owned();
    if let Some(user) = &identity.user
        && !is_account(user)
    {
        return Err(OrganisationError::BadAccount(user.clone()));
    }
    if let Some(file) = &identity.key_file
        && file.chars().any(char::is_control)
    {
        return Err(OrganisationError::BadKeyFile);
    }
    Ok(identity)
}

/// A place whose settings name an identity.
enum Holder {
    Unsorted,
    Folder(FolderId),
    Server(ServerId),
}

/// The place of an identity in a list, whatever the case of its name.
fn found(list: &[Identity], name: &str) -> Option<usize> {
    let wanted = name.trim().to_lowercase();
    list.iter()
        .position(|identity| identity.name.to_lowercase() == wanted)
}

/// Adds an identity to a list in which its name is free.
fn add_to(list: &mut Vec<Identity>, identity: Identity) -> Result<(), OrganisationError> {
    let identity = checked_identity(identity)?;
    if found(list, &identity.name).is_some() {
        return Err(OrganisationError::NameTaken(identity.name));
    }
    list.push(identity);
    Ok(())
}

/// The number the next identity will bear: none is ever given twice.
fn numbered(identities: impl Iterator<Item = u64>) -> u64 {
    identities.max().unwrap_or(0) + 1
}

/// Replaces the identity of a list that bears `name`.
fn replace_in(
    list: &mut [Identity],
    name: &str,
    identity: Identity,
) -> Result<(), OrganisationError> {
    let at = found(list, name).ok_or(OrganisationError::NoSuchIdentity)?;
    // Renamed or not, it is the same one for the vault.
    let identity = checked_identity(Identity {
        id: list[at].id,
        ..identity
    })?;
    if found(list, &identity.name).is_some_and(|other| other != at) {
        return Err(OrganisationError::NameTaken(identity.name));
    }
    list[at] = identity;
    Ok(())
}

/// Removes the identity of a list that bears `name`.
fn remove_from(list: &mut Vec<Identity>, name: &str) -> Result<(), OrganisationError> {
    let at = found(list, name).ok_or(OrganisationError::NoSuchIdentity)?;
    list.remove(at);
    Ok(())
}

/// A host name or IP address, without a port.
fn address(text: &str) -> Result<String, OrganisationError> {
    let trimmed = text.trim();
    let alone = trimmed.parse::<Ipv6Addr>().is_ok()
        || trimmed
            .parse::<ServerAddress>()
            .is_ok_and(|parsed| parsed.host() == trimmed);
    if alone {
        Ok(trimmed.to_owned())
    } else {
        Err(OrganisationError::BadAddress(text.to_owned()))
    }
}

/// Whether a connection accepts this account.
pub(super) fn is_account(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('-')
        && !user.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether a text is written `[account@]name[:port]`.
pub(super) fn is_destination(text: &str) -> bool {
    let (user, address) = match text.rsplit_once('@') {
        Some((user, address)) => (Some(user), address),
        None => (None, text),
    };
    user.is_none_or(is_account)
        && !text.contains(',')
        && !address.chars().any(char::is_whitespace)
        && address.parse::<ServerAddress>().is_ok()
}

/// Whether a text, once trimmed, can be a tag.
pub(crate) fn is_tag(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty() && !trimmed.contains([',', '|']) && !disguised(trimmed)
}

/// Tags trimmed, sorted and without doubles, whatever their case.
fn tags(written: &[String]) -> Result<Vec<String>, OrganisationError> {
    let mut seen = BTreeSet::new();
    let mut tags = Vec::new();
    for tag in written {
        let trimmed = tag.trim();
        if !is_tag(trimmed) {
            return Err(OrganisationError::BadTag(tag.clone()));
        }
        if seen.insert(trimmed.to_lowercase()) {
            tags.push(trimmed.to_owned());
        }
    }
    tags.sort_by_key(|tag| tag.to_lowercase());
    Ok(tags)
}

/// The tags a rule gives: at least one.
fn given(written: &[String]) -> Result<Vec<String>, OrganisationError> {
    let tags = tags(written)?;
    if tags.is_empty() {
        return Err(OrganisationError::NoTag);
    }
    Ok(tags)
}

/// The names leading to a folder, separated by `/`.
pub(super) fn path_of(folders: &BTreeMap<FolderId, Folder>, folder: FolderId) -> String {
    let mut names = Vec::new();
    let mut next = folder;
    while let Some(folder) = folders.get(&next) {
        names.push(folder.name.as_str());
        next = folder.parent;
    }
    names.reverse();
    names.join("/")
}

/// The folder a path leads to, whatever its case; the root for an empty one.
pub(super) fn find_in(folders: &BTreeMap<FolderId, Folder>, path: &str) -> Option<FolderId> {
    path.split('/')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .try_fold(FolderId::ROOT, |parent, name| child(folders, parent, name))
}

fn child(folders: &BTreeMap<FolderId, Folder>, parent: FolderId, name: &str) -> Option<FolderId> {
    folders
        .values()
        .find(|folder| folder.parent == parent && same(&folder.name, name))
        .map(|folder| folder.id)
}

impl Organisation {
    /// Reads the organisation; its absence gives an empty one.
    pub fn load(file: &Path) -> Result<Self, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let mut content = String::new();
        match fs::File::open(file) {
            Ok(opened) => {
                let read = opened
                    .take(LARGEST + 1)
                    .read_to_string(&mut content)
                    .map_err(unreadable)?;
                if read as u64 > LARGEST {
                    return Err(LoadError::Damaged("the file is too large".to_owned()));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(unreadable(error)),
        }
        Self::parse(&content)
    }

    pub(crate) fn parse(content: &str) -> Result<Self, LoadError> {
        let damaged = |error: toml::de::Error| LoadError::Damaged(error.message().to_owned());
        // A newer file may hold what this version cannot even read.
        let table: toml::Table = toml::from_str(content).map_err(damaged)?;
        if table
            .get("version")
            .and_then(toml::Value::as_integer)
            .is_some_and(|version| version > i64::from(VERSION))
        {
            return Err(LoadError::Newer);
        }
        let stored: Stored = toml::from_str(content).map_err(damaged)?;
        let wrong = |reason: &str| LoadError::Damaged(reason.to_owned());
        if !(WITHOUT_MARKS..=VERSION).contains(&stored.version) {
            return Err(wrong("unknown version"));
        }
        let mut organisation = Self {
            next_id: stored.next_id.max(FIRST),
            fill_everywhere: stored.fill_passwords_everywhere,
            unsorted: stored.unsorted,
            unsorted_tags: stored.unsorted_tags,
            rules: stored.rules,
            tag_rules: stored.tag_rules,
            refused: stored.refused,
            identities: stored.identities,
            identity_top: stored.identity_top,
            sudo: stored
                .sudo
                .into_iter()
                .map(|entry| {
                    let scope = match entry.scope {
                        SudoKind::All => SudoScope::Everywhere,
                        SudoKind::Tags => SudoScope::Targets {
                            tags: entry.tags,
                            servers: entry.servers,
                        },
                        SudoKind::Off => SudoScope::Off,
                    };
                    (entry.account, scope)
                })
                .collect(),
            ..Self::default()
        };
        for folder in stored.folders {
            let id = folder.id;
            if id.0 < FIRST || organisation.folders.insert(id, folder).is_some() {
                return Err(wrong("a folder identifier is given twice or reserved"));
            }
        }
        for server in stored.servers {
            if organisation.servers.insert(server.id, server).is_some() {
                return Err(wrong("a server identifier is given twice"));
            }
        }
        for note in stored.notes {
            if organisation.notes.insert(key(&note.name), note).is_some() {
                return Err(wrong("a discovered server is noted twice"));
            }
        }
        for view in stored.views {
            if organisation.views.insert(view.id, view).is_some() {
                return Err(wrong("a view identifier is given twice"));
            }
        }
        // Two identities of one number would share a password.
        let numbers = organisation.identity_ids();
        let distinct: BTreeSet<u64> = numbers.iter().filter(|&&id| id != 0).copied().collect();
        if distinct.len() != numbers.iter().filter(|&&id| id != 0).count() {
            return Err(wrong("an identity number is given twice"));
        }
        organisation.number_identities();
        organisation.absorb_all();
        organisation.move_lent();
        let highest = organisation
            .folders
            .keys()
            .map(|id| id.0)
            .chain(organisation.servers.keys().copied())
            .chain(organisation.views.keys().copied())
            .chain(organisation.rules.iter().map(|rule| rule.id))
            .chain(organisation.tag_rules.iter().map(|rule| rule.id))
            .max()
            .unwrap_or(0);
        organisation.next_id = organisation.next_id.max(highest.saturating_add(1));
        organisation
            .check()
            .map_err(|error| LoadError::Damaged(format!("{error:?}")))?;
        Ok(organisation)
    }

    /// Whether what was read holds together, as what the application writes.
    fn check(&self) -> Result<(), OrganisationError> {
        self.unsorted.validate()?;
        tags(&self.unsorted_tags)?;
        self.check_identities(&self.identities)?;
        let mut names = BTreeSet::new();
        for folder in self.folders.values() {
            folder_name(&folder.name)?;
            folder.settings.validate()?;
            self.check_identities(&folder.identities)?;
            tags(&folder.tags)?;
            // Going up must reach the root.
            let mut above = folder.parent;
            for _ in 0..=self.folders.len() {
                if above == FolderId::ROOT {
                    break;
                }
                above = self
                    .folders
                    .get(&above)
                    .ok_or(OrganisationError::NoSuchFolder)?
                    .parent;
            }
            if above != FolderId::ROOT {
                return Err(OrganisationError::FolderCycle);
            }
            if !names.insert((folder.parent, folder.name.to_lowercase())) {
                return Err(OrganisationError::NameTaken(folder.name.clone()));
            }
        }
        let mut names = BTreeSet::new();
        for note in self.notes.values() {
            self.check_identities(&note.identities)?;
        }
        for server in self.servers.values() {
            self.check_identities(&server.identities)?;
            server_name(&server.name)?;
            if server.link.is_none() {
                address(&server.address)?;
            }
            self.exists(server.folder)?;
            tags(&server.tags)?;
            server.settings.validate()?;
            if !names.insert((server.folder, server.name.to_lowercase())) {
                return Err(OrganisationError::NameTaken(server.name.clone()));
            }
        }
        let mut ids = BTreeSet::new();
        for rule in &self.rules {
            rule.criterion.checked()?;
            self.made(rule.folder)?;
            if !ids.insert(rule.id) {
                return Err(OrganisationError::NoSuchRule);
            }
        }
        for rule in &self.tag_rules {
            rule.criterion.checked()?;
            given(&rule.tags)?;
            if !ids.insert(rule.id) {
                return Err(OrganisationError::NoSuchRule);
            }
        }
        let mut names = BTreeSet::new();
        for view in self.views.values() {
            view_name(&view.name)?;
            view_query(&view.query)?;
            if !names.insert(view.name.to_lowercase()) {
                return Err(OrganisationError::NameTaken(view.name.clone()));
            }
        }
        for note in self.notes.values() {
            if note.name.is_empty() {
                return Err(OrganisationError::BadName(String::new()));
            }
            self.exists(note.folder)?;
            tags(&note.tags)?;
            note.settings.validate()?;
        }
        Ok(())
    }

    /// Whether identities read from the file are as the application writes them:
    /// each valid, and its name free.
    fn check_identities(&self, list: &[Identity]) -> Result<(), OrganisationError> {
        let mut seen = BTreeSet::new();
        for identity in list {
            let kept = checked_identity(identity.clone())?;
            if kept != *identity {
                // Written with spaces around its name: not as we write it.
                return Err(OrganisationError::BadName(identity.name.clone()));
            }
            if !seen.insert(identity.name.to_lowercase()) {
                return Err(OrganisationError::NameTaken(identity.name.clone()));
            }
        }
        Ok(())
    }

    /// The oldest version of the file holding all the organisation says.
    fn version(&self) -> u32 {
        let several = |rule: &FilingRule| matches!(rule.criterion, Criterion::Groups(_));
        let settings = || {
            std::iter::once(&self.unsorted)
                .chain(self.folders.values().map(|folder| &folder.settings))
                .chain(self.servers.values().map(|server| &server.settings))
                .chain(self.notes.values().map(|note| &note.settings))
        };
        let several_commands = |script: &String| script.contains('\n');
        if !self.sudo.is_empty() {
            return WITH_SUDO_SCOPES;
        }
        if settings().any(|settings| settings.agent.is_some()) {
            return WITH_AGENT;
        }
        if !self.identities.is_empty()
            || self.identity_top != 0
            || self
                .folders
                .values()
                .any(|folder| !folder.identities.is_empty())
            || self
                .servers
                .values()
                .any(|server| !server.identities.is_empty())
            || self.notes.values().any(|note| !note.identities.is_empty())
            || settings().any(|settings| settings.identity.is_some())
        {
            return WITH_IDENTITIES;
        }
        // Earlier versions refuse a server added by hand that waits to be
        // sorted.
        let waits = |server: &ManualServer| server.folder == FolderId::UNSORTED;
        if self.servers.values().any(waits) {
            return WITH_VARIABLES;
        }
        if settings().any(|settings| {
            settings.env.is_some() || settings.script.as_ref().is_some_and(several_commands)
        }) {
            return WITH_VARIABLES;
        }
        if !self.tag_rules.is_empty() {
            return WITH_TAG_RULES;
        }
        if self.rules.iter().any(several) {
            return WITH_GROUP_LISTS;
        }
        if self.fill_everywhere {
            return FILLING_EVERYWHERE;
        }
        settings()
            .map(|settings| {
                if settings.proxy.is_some() {
                    WITH_PROXY
                } else if settings.record.is_some() {
                    WITH_RECORD
                } else if settings.resume.is_some() {
                    WITH_RESUME
                } else if settings.script.is_some() || settings.fill_passwords.is_some() {
                    WITH_SCRIPTS
                } else if settings.summary.is_some() {
                    WITH_SUMMARY
                } else if settings.forward_agent.is_some() {
                    WITH_LENDING
                } else if settings.sensitive.is_some() {
                    WITH_MARKS
                } else {
                    WITHOUT_MARKS
                }
            })
            .max()
            .unwrap_or(WITHOUT_MARKS)
    }

    /// Writes the organisation, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        files::replace(file, self.written()?.as_bytes())
    }

    /// The organisation as its file holds it.
    fn written(&self) -> io::Result<String> {
        let stored = Stored {
            version: self.version(),
            next_id: self.next_id,
            fill_passwords_everywhere: self.fill_everywhere,
            unsorted_tags: self.unsorted_tags.clone(),
            unsorted: self.unsorted.clone(),
            folders: self.folders.values().cloned().collect(),
            servers: self.servers.values().cloned().collect(),
            notes: self.notes.values().cloned().collect(),
            views: self.views.values().cloned().collect(),
            rules: self.rules.clone(),
            tag_rules: self.tag_rules.clone(),
            refused: self.refused.clone(),
            identities: self.identities.clone(),
            identity_top: self.identity_top,
            sudo: self
                .sudo
                .iter()
                .map(|(account, scope)| match scope {
                    SudoScope::Everywhere => SudoEntry {
                        account: account.clone(),
                        scope: SudoKind::All,
                        tags: Vec::new(),
                        servers: Vec::new(),
                    },
                    SudoScope::Targets { tags, servers } => SudoEntry {
                        account: account.clone(),
                        scope: SudoKind::Tags,
                        tags: tags.clone(),
                        servers: servers.clone(),
                    },
                    SudoScope::Off => SudoEntry {
                        account: account.clone(),
                        scope: SudoKind::Off,
                        tags: Vec::new(),
                        servers: Vec::new(),
                    },
                })
                .collect(),
        };
        toml::to_string(&stored).map_err(io::Error::other)
    }

    /// Whether the prompts of `sudo` and `su` are filled wherever no folder or
    /// server says otherwise.
    pub fn fills_everywhere(&self) -> bool {
        self.fill_everywhere
    }

    /// Asks, or no longer asks, for those prompts to be filled everywhere.
    pub fn set_fill_everywhere(&mut self, everywhere: bool) {
        self.fill_everywhere = everywhere;
    }

    /// Where the password of `sudo` kept for an account name is offered; `None`
    /// when it was never said.
    pub fn sudo_scope(&self, account: &str) -> Option<&SudoScope> {
        self.sudo.get(account)
    }

    /// The accounts whose password of `sudo` has a scope.
    pub fn sudo_scopes(&self) -> impl Iterator<Item = (&str, &SudoScope)> {
        self.sudo
            .iter()
            .map(|(account, scope)| (account.as_str(), scope))
    }

    /// Says where the password of `sudo` kept for an account name is offered.
    pub fn set_sudo_scope(
        &mut self,
        account: &str,
        scope: SudoScope,
    ) -> Result<(), OrganisationError> {
        if account.trim().is_empty() {
            return Err(OrganisationError::NoAccount);
        }
        let scope = match scope {
            SudoScope::Targets {
                tags: written,
                servers,
            } => {
                let tags = tags(&written)?;
                let mut kept: Vec<ServerId> = Vec::new();
                for server in servers {
                    if !kept.contains(&server) {
                        kept.push(server);
                    }
                }
                if tags.is_empty() && kept.is_empty() {
                    return Err(OrganisationError::NoTag);
                }
                SudoScope::Targets {
                    tags,
                    servers: kept,
                }
            }
            other => other,
        };
        self.sudo.insert(account.to_owned(), scope);
        Ok(())
    }

    /// Forgets the scope of an account name: it follows what it followed before
    /// scopes existed.
    pub fn remove_sudo_scope(&mut self, account: &str) {
        self.sudo.remove(account);
    }

    /// The folders of the user, in the order they were made.
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders.values()
    }

    /// A folder of the user.
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.get(&id)
    }

    /// The manual servers, in the order they were added.
    pub fn servers(&self) -> impl Iterator<Item = &ManualServer> {
        self.servers.values()
    }

    /// A manual server.
    pub fn server(&self, id: u64) -> Option<&ManualServer> {
        self.servers.get(&id)
    }

    /// What was noted of discovered servers.
    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.notes.values()
    }

    /// What was noted of a discovered server.
    pub fn note(&self, name: &str) -> Option<&Note> {
        self.notes.get(&key(name))
    }

    /// The folder holding a server.
    pub fn folder_of(&self, server: &ServerId) -> FolderId {
        match server {
            ServerId::Manual(id) => self
                .server(*id)
                .map_or(FolderId::ROOT, |server| server.folder),
            ServerId::Discovered(name) => self
                .note(name)
                .map_or(FolderId::UNSORTED, |note| note.folder),
        }
    }

    /// The names leading to a folder of the user, separated by `/`; empty for
    /// the others.
    pub fn path(&self, folder: FolderId) -> String {
        path_of(&self.folders, folder)
    }

    /// The folder a path leads to, whatever its case; the root for an empty one.
    pub fn find_folder(&self, path: &str) -> Option<FolderId> {
        find_in(&self.folders, path)
    }

    /// A folder that exists, fixed or not.
    fn exists(&self, folder: FolderId) -> Result<(), OrganisationError> {
        if folder == FolderId::ROOT
            || folder == FolderId::UNSORTED
            || self.folders.contains_key(&folder)
        {
            Ok(())
        } else {
            Err(OrganisationError::NoSuchFolder)
        }
    }

    /// A folder that can hold folders and manual servers.
    fn holds_manual(&self, folder: FolderId) -> Result<(), OrganisationError> {
        if folder == FolderId::UNSORTED {
            return Err(OrganisationError::FixedFolder);
        }
        self.exists(folder)
    }

    /// A folder the user made.
    fn made(&self, folder: FolderId) -> Result<&Folder, OrganisationError> {
        if folder == FolderId::ROOT || folder == FolderId::UNSORTED {
            return Err(OrganisationError::FixedFolder);
        }
        self.folders
            .get(&folder)
            .ok_or(OrganisationError::NoSuchFolder)
    }

    /// Refuses a folder name already used under `parent` by another than
    /// `except`.
    fn free_folder(
        &self,
        parent: FolderId,
        name: &str,
        except: Option<FolderId>,
    ) -> Result<(), OrganisationError> {
        match child(&self.folders, parent, name) {
            Some(found) if Some(found) != except => {
                Err(OrganisationError::NameTaken(name.to_owned()))
            }
            _ => Ok(()),
        }
    }

    /// Refuses a server name already used in `folder` by another than `except`.
    fn free_server(
        &self,
        folder: FolderId,
        name: &str,
        except: Option<u64>,
    ) -> Result<(), OrganisationError> {
        let taken = self.servers.values().any(|server| {
            server.folder == folder && Some(server.id) != except && same(&server.name, name)
        });
        if taken {
            Err(OrganisationError::NameTaken(name.to_owned()))
        } else {
            Ok(())
        }
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Makes a folder under `parent`.
    pub fn add_folder(
        &mut self,
        parent: FolderId,
        name: &str,
    ) -> Result<FolderId, OrganisationError> {
        self.holds_manual(parent)?;
        let name = folder_name(name)?;
        self.free_folder(parent, &name, None)?;
        let id = FolderId(self.take_id());
        let folder = Folder {
            id,
            name,
            parent,
            tags: Vec::new(),
            settings: ServerSettings::default(),
            identities: Vec::new(),
        };
        self.folders.insert(id, folder);
        Ok(id)
    }

    /// Renames a folder.
    pub fn rename_folder(&mut self, id: FolderId, name: &str) -> Result<(), OrganisationError> {
        let parent = self.made(id)?.parent;
        let name = folder_name(name)?;
        self.free_folder(parent, &name, Some(id))?;
        let before = self.folders.clone();
        if let Some(folder) = self.folders.get_mut(&id) {
            folder.name = name;
        }
        self.follow(&before, None);
        Ok(())
    }

    /// Whether a folder is `ancestor` or lies under it.
    pub fn is_within(&self, folder: FolderId, ancestor: FolderId) -> bool {
        let mut next = folder;
        loop {
            if next == ancestor {
                return true;
            }
            match self.folders.get(&next) {
                Some(folder) => next = folder.parent,
                None => return false,
            }
        }
    }

    /// Puts a folder under another.
    pub fn move_folder(&mut self, id: FolderId, parent: FolderId) -> Result<(), OrganisationError> {
        let name = self.made(id)?.name.clone();
        self.holds_manual(parent)?;
        if self.is_within(parent, id) {
            return Err(OrganisationError::FolderCycle);
        }
        self.free_folder(parent, &name, Some(id))?;
        let before = self.folders.clone();
        if let Some(folder) = self.folders.get_mut(&id) {
            folder.parent = parent;
        }
        self.follow(&before, None);
        Ok(())
    }

    /// Renames a folder and puts it under `parent`, both or neither.
    pub fn update_folder(
        &mut self,
        id: FolderId,
        parent: FolderId,
        name: &str,
    ) -> Result<(), OrganisationError> {
        self.made(id)?;
        self.holds_manual(parent)?;
        if self.is_within(parent, id) {
            return Err(OrganisationError::FolderCycle);
        }
        let name = folder_name(name)?;
        self.free_folder(parent, &name, Some(id))?;
        let before = self.folders.clone();
        if let Some(folder) = self.folders.get_mut(&id) {
            folder.name = name;
            folder.parent = parent;
        }
        self.follow(&before, None);
        Ok(())
    }

    /// Removes a folder. The servers it holds itself wait to be sorted again,
    /// or are removed if `servers` says so: one of the directory cannot be, and
    /// waits all the same. The filing rules into it go with it if `rules` says
    /// so, and otherwise file into the folder that held it, as its folders do.
    pub fn remove_folder_with(
        &mut self,
        id: FolderId,
        servers: bool,
        rules: bool,
    ) -> Result<(), OrganisationError> {
        self.made(id)?;
        let mut changed = self.clone();
        let waiting: Vec<ServerId> = changed
            .notes
            .values()
            .filter(|note| note.folder == id)
            .map(|note| ServerId::Discovered(note.name.clone()))
            .collect();
        let manual: Vec<u64> = changed
            .servers
            .values()
            .filter(|server| server.folder == id)
            .map(|server| server.id)
            .collect();
        for server in manual {
            if servers {
                changed.remove_server(server)?;
                continue;
            }
            // Only this puts a server added by hand among those waiting.
            let name = changed.server(server).map(|held| held.name.clone());
            let name = name.ok_or(OrganisationError::NoSuchServer)?;
            changed.free_server(FolderId::UNSORTED, &name, Some(server))?;
            if let Some(held) = changed.servers.get_mut(&server) {
                held.folder = FolderId::UNSORTED;
            }
        }
        changed.place(&waiting, FolderId::UNSORTED)?;
        if rules {
            changed.rules.retain(|rule| rule.folder != id);
        }
        changed.remove_folder(id)?;
        *self = changed;
        Ok(())
    }

    /// Removes a folder; what it held goes to the folder that held it.
    pub fn remove_folder(&mut self, id: FolderId) -> Result<(), OrganisationError> {
        let parent = self.made(id)?.parent;
        // Nothing changes unless everything finds room.
        let below: Vec<FolderId> = self
            .folders
            .values()
            .filter(|folder| folder.parent == id)
            .map(|folder| folder.id)
            .collect();
        for child in &below {
            let name = &self.made(*child)?.name;
            self.free_folder(parent, name, Some(id))?;
        }
        let held: Vec<u64> = self
            .servers
            .values()
            .filter(|server| server.folder == id)
            .map(|server| server.id)
            .collect();
        for server in held.iter().filter_map(|id| self.server(*id)) {
            self.free_server(parent, &server.name, None)?;
        }
        let before = self.folders.clone();
        for child in below {
            if let Some(folder) = self.folders.get_mut(&child) {
                folder.parent = parent;
            }
        }
        for server in held {
            if let Some(server) = self.servers.get_mut(&server) {
                server.folder = parent;
            }
        }
        for note in self.notes.values_mut() {
            if note.folder == id {
                note.folder = parent;
            }
        }
        self.folders.remove(&id);
        self.follow(&before, Some((id, parent)));
        for rule in &mut self.rules {
            if rule.folder == id {
                rule.folder = parent;
            }
        }
        // Filing at the top would file nothing.
        self.rules.retain(|rule| rule.folder != FolderId::ROOT);
        Ok(())
    }

    /// Rewrites the folders the views name, after the folders changed from
    /// `before`; one removed is followed to where its content went.
    fn follow(
        &mut self,
        before: &BTreeMap<FolderId, Folder>,
        removed: Option<(FolderId, FolderId)>,
    ) {
        let folders = &self.folders;
        let moved = |path: &str| {
            let old = find_in(before, path).filter(|&folder| folder != FolderId::ROOT)?;
            let now = match removed {
                Some((gone, into)) if gone == old => into,
                _ => old,
            };
            let new = path_of(folders, now);
            // The top has no path to name.
            (!new.is_empty() && new != path_of(before, old)).then_some(new)
        };
        for view in self.views.values_mut() {
            view.query = query::retarget(&view.query, moved);
        }
    }

    /// The saved searches, in the order they were made.
    pub fn views(&self) -> impl Iterator<Item = &SmartView> {
        self.views.values()
    }

    /// Saves a search under a name, in place of the view bearing it.
    pub fn save_view(&mut self, name: &str, query: &str) -> Result<u64, OrganisationError> {
        let (name, query) = (view_name(name)?, view_query(query)?);
        let kept = self.views.values().find(|view| same(&view.name, &name));
        let id = match kept {
            Some(view) => view.id,
            None => self.take_id(),
        };
        self.views.insert(id, SmartView { id, name, query });
        Ok(id)
    }

    /// Removes a saved search.
    pub fn remove_view(&mut self, id: u64) -> Result<(), OrganisationError> {
        self.views
            .remove(&id)
            .map(|_| ())
            .ok_or(OrganisationError::NoSuchView)
    }

    /// The tags of a folder; the root has none.
    pub fn folder_tags(&self, folder: FolderId) -> Option<&[String]> {
        if folder == FolderId::UNSORTED {
            return Some(&self.unsorted_tags);
        }
        self.folders
            .get(&folder)
            .map(|folder| folder.tags.as_slice())
    }

    /// Replaces the tags everything in a folder carries.
    pub fn set_folder_tags(
        &mut self,
        folder: FolderId,
        written: &[String],
    ) -> Result<(), OrganisationError> {
        let tags = tags(written)?;
        if folder == FolderId::UNSORTED {
            self.unsorted_tags = tags;
            return Ok(());
        }
        self.made(folder)?;
        if let Some(folder) = self.folders.get_mut(&folder) {
            folder.tags = tags;
        }
        Ok(())
    }

    /// The settings of a folder; the root has none.
    pub fn folder_settings(&self, folder: FolderId) -> Option<&ServerSettings> {
        if folder == FolderId::UNSORTED {
            return Some(&self.unsorted);
        }
        self.folders.get(&folder).map(|folder| &folder.settings)
    }

    /// Sets what the content of a folder inherits.
    pub fn set_folder_settings(
        &mut self,
        folder: FolderId,
        settings: ServerSettings,
    ) -> Result<(), OrganisationError> {
        let mut settings = settings;
        settings.validate()?;
        if folder == FolderId::UNSORTED {
            self.absorb(&IdentityScope::Global, &mut settings);
            self.unsorted = settings;
            return Ok(());
        }
        self.made(folder)?;
        self.absorb(&IdentityScope::Folder(folder), &mut settings);
        if let Some(folder) = self.folders.get_mut(&folder) {
            folder.settings = settings;
        }
        Ok(())
    }

    /// The identities of the whole organisation, by name.
    pub fn identities(&self) -> &[Identity] {
        &self.identities
    }

    /// The identities a folder defines for itself; none if it is gone.
    pub fn folder_identities(&self, folder: FolderId) -> Option<&[Identity]> {
        self.folders
            .get(&folder)
            .map(|folder| folder.identities.as_slice())
    }

    /// Defines an identity for the whole organisation.
    pub fn add_identity(&mut self, identity: Identity) -> Result<(), OrganisationError> {
        let id = self.next_identity();
        add_to(&mut self.identities, Identity { id, ..identity })
    }

    /// The number of every identity, those of the whole organisation, of the
    /// folders and of the servers.
    pub fn identity_ids(&self) -> Vec<u64> {
        self.identities
            .iter()
            .chain(self.folders.values().flat_map(|folder| &folder.identities))
            .chain(self.servers.values().flat_map(|server| &server.identities))
            .chain(self.notes.values().flat_map(|note| &note.identities))
            .map(|identity| identity.id)
            .collect()
    }

    /// The number of the next identity, higher than any given before.
    fn next_identity(&mut self) -> u64 {
        let id = numbered(self.identity_ids().into_iter().chain([self.identity_top]));
        self.identity_top = id;
        id
    }

    /// The identities a server defines for itself; none if it is unknown.
    pub fn server_identities(&self, server: &ServerId) -> Option<&[Identity]> {
        self.identity_list(&IdentityScope::Server(server.clone()))
    }

    /// The list of identities a place defines, if it exists.
    fn identity_list(&self, scope: &IdentityScope) -> Option<&[Identity]> {
        match scope {
            IdentityScope::Global => Some(self.identities.as_slice()),
            IdentityScope::Folder(folder) => self
                .folders
                .get(folder)
                .map(|folder| folder.identities.as_slice()),
            IdentityScope::Server(ServerId::Manual(id)) => self
                .servers
                .get(id)
                .map(|server| server.identities.as_slice()),
            IdentityScope::Server(ServerId::Discovered(name)) => self
                .notes
                .get(&key(name))
                .map(|note| note.identities.as_slice()),
        }
    }

    /// The same, to change; a discovered server is noted to hold one.
    fn identity_list_mut(
        &mut self,
        scope: &IdentityScope,
    ) -> Result<&mut Vec<Identity>, OrganisationError> {
        match scope {
            IdentityScope::Global => Ok(&mut self.identities),
            IdentityScope::Folder(folder) => {
                self.made(*folder)?;
                self.folders
                    .get_mut(folder)
                    .map(|folder| &mut folder.identities)
                    .ok_or(OrganisationError::NoSuchFolder)
            }
            IdentityScope::Server(ServerId::Manual(id)) => self
                .servers
                .get_mut(id)
                .map(|server| &mut server.identities)
                .ok_or(OrganisationError::NoSuchServer),
            IdentityScope::Server(ServerId::Discovered(name)) => {
                Ok(&mut self.noted(name).identities)
            }
        }
    }

    /// The number of the identity of this name, where it is defined.
    pub fn identity_id(&self, scope: Option<FolderId>, name: &str) -> Option<u64> {
        let scope = scope.map_or(IdentityScope::Global, IdentityScope::Folder);
        self.identity_id_in(&scope, name)
    }

    /// The same for any place that defines identities.
    pub fn identity_id_in(&self, scope: &IdentityScope, name: &str) -> Option<u64> {
        let list = self.identity_list(scope)?;
        found(list, name).map(|at| list[at].id)
    }

    /// The folder a place sees identities from, the places above it counting.
    fn context_folder(&self, scope: &IdentityScope) -> Option<FolderId> {
        match scope {
            IdentityScope::Global => None,
            IdentityScope::Folder(folder) => Some(*folder),
            IdentityScope::Server(ServerId::Manual(id)) => {
                self.servers.get(id).map(|server| server.folder)
            }
            IdentityScope::Server(ServerId::Discovered(name)) => {
                self.notes.get(&key(name)).map(|note| note.folder)
            }
        }
    }

    /// Turns the account, key and ways of signing in a settings still holds
    /// into an identity of `scope` that the settings then name by default, as
    /// files and callers written before identities hold them there. An
    /// identity as good that is already visible from there is named instead.
    fn absorb(&mut self, scope: &IdentityScope, settings: &mut ServerSettings) {
        if settings.user.is_none() && settings.key_file.is_none() && settings.methods.is_none() {
            return;
        }
        let scope = if self.identity_list(scope).is_some() {
            scope.clone()
        } else {
            IdentityScope::Global
        };
        let user = settings.user.take();
        let key_file = settings.key_file.take();
        let methods = settings.methods.take();
        let same = |identity: &Identity| {
            identity.user == user && identity.key_file == key_file && identity.methods == methods
        };
        // What is visible, the nearest first.
        let mut lists: Vec<&[Identity]> = Vec::new();
        lists.extend(self.identity_list(&scope));
        let mut next = self.context_folder(&scope);
        while let Some(folder) = next.and_then(|folder| self.folders.get(&folder)) {
            lists.push(folder.identities.as_slice());
            next = Some(folder.parent).filter(|parent| *parent != FolderId::ROOT);
        }
        lists.push(self.identities.as_slice());
        let mut hidden = BTreeSet::new();
        let mut existing = None;
        'lists: for list in &lists {
            for identity in *list {
                if hidden.insert(identity.name.to_lowercase()) && same(identity) {
                    existing = Some(identity.name.clone());
                    break 'lists;
                }
            }
        }
        let name = match existing {
            Some(name) => name,
            None => {
                let base = identity_base(user.as_deref());
                let own = self.identity_list(&scope).unwrap_or_default();
                let mut name = base.clone();
                let mut count = 1;
                while found(own, &name).is_some() {
                    count += 1;
                    name = format!("{base} ({count})");
                }
                let id = self.next_identity();
                let identity = Identity {
                    id,
                    name: name.clone(),
                    user,
                    methods,
                    key_file,
                    ..Identity::default()
                };
                if let Ok(list) = self.identity_list_mut(&scope) {
                    list.push(identity);
                }
                name
            }
        };
        if settings.identity.is_none() {
            settings.identity = Some(name);
        }
    }

    /// Applies [`Self::absorb`] to everything a file written before identities
    /// holds.
    fn absorb_all(&mut self) {
        let mut unsorted = std::mem::take(&mut self.unsorted);
        self.absorb(&IdentityScope::Global, &mut unsorted);
        self.unsorted = unsorted;
        let folders: Vec<FolderId> = self.folders.keys().copied().collect();
        for id in folders {
            let mut settings =
                std::mem::take(&mut self.folders.get_mut(&id).expect("listed").settings);
            self.absorb(&IdentityScope::Folder(id), &mut settings);
            self.folders.get_mut(&id).expect("listed").settings = settings;
        }
        let servers: Vec<u64> = self.servers.keys().copied().collect();
        for id in servers {
            let mut settings =
                std::mem::take(&mut self.servers.get_mut(&id).expect("listed").settings);
            self.absorb(&IdentityScope::Server(ServerId::Manual(id)), &mut settings);
            self.servers.get_mut(&id).expect("listed").settings = settings;
        }
        let notes: Vec<String> = self.notes.keys().cloned().collect();
        for at in notes {
            let name = self.notes[&at].name.clone();
            let mut settings =
                std::mem::take(&mut self.notes.get_mut(&at).expect("listed").settings);
            self.absorb(
                &IdentityScope::Server(ServerId::Discovered(name)),
                &mut settings,
            );
            self.notes.get_mut(&at).expect("listed").settings = settings;
        }
    }

    /// What an identity of the first version set of the delegation of tickets
    /// and of the agent goes to the places that name it, which now say it.
    fn move_lent(&mut self) {
        let mut scopes = vec![IdentityScope::Global];
        scopes.extend(self.folders.keys().map(|&id| IdentityScope::Folder(id)));
        scopes.extend(
            self.servers
                .keys()
                .map(|&id| IdentityScope::Server(ServerId::Manual(id))),
        );
        scopes.extend(
            self.notes
                .values()
                .map(|note| IdentityScope::Server(ServerId::Discovered(note.name.clone()))),
        );
        for scope in scopes {
            let lent: Vec<(String, Option<_>, Option<bool>)> = self
                .identity_list(&scope)
                .unwrap_or_default()
                .iter()
                .filter(|identity| {
                    identity.delegation.is_some() || identity.forward_agent.is_some()
                })
                .map(|identity| {
                    (
                        identity.name.clone(),
                        identity.delegation,
                        identity.forward_agent,
                    )
                })
                .collect();
            for (name, delegation, forward_agent) in lent {
                for place in self.naming(&scope, &name) {
                    if let Some(settings) = self.settings_of(&place) {
                        settings.delegation = settings.delegation.or(delegation);
                        settings.forward_agent = settings.forward_agent.or(forward_agent);
                    }
                }
                if let Ok(list) = self.identity_list_mut(&scope)
                    && let Some(at) = found(list, &name)
                {
                    list[at].delegation = None;
                    list[at].forward_agent = None;
                }
            }
        }
    }

    /// Gives a number to the identities that have none, as when a file written
    /// before they had one is read.
    fn number_identities(&mut self) {
        let mut next = numbered(self.identity_ids().into_iter().chain([self.identity_top]));
        let folders = self
            .folders
            .values_mut()
            .map(|folder| &mut folder.identities);
        let servers = self
            .servers
            .values_mut()
            .map(|server| &mut server.identities);
        let notes = self.notes.values_mut().map(|note| &mut note.identities);
        for list in std::iter::once(&mut self.identities)
            .chain(folders)
            .chain(servers)
            .chain(notes)
        {
            for identity in list.iter_mut().filter(|identity| identity.id == 0) {
                identity.id = next;
                next += 1;
            }
        }
        self.identity_top = self.identity_top.max(next - 1);
    }

    /// Defines an identity for a server alone. It hides those of the same name
    /// defined above it.
    pub fn add_server_identity(
        &mut self,
        server: &ServerId,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        let id = self.next_identity();
        let list = self.identity_list_mut(&IdentityScope::Server(server.clone()))?;
        add_to(list, Identity { id, ..identity })
    }

    /// Changes the identity of this name that a server defines.
    pub fn replace_server_identity(
        &mut self,
        server: &ServerId,
        name: &str,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        self.replace_following(&IdentityScope::Server(server.clone()), name, identity)
    }

    /// Removes the identity of this name that a server defines.
    pub fn remove_server_identity(
        &mut self,
        server: &ServerId,
        name: &str,
    ) -> Result<(), OrganisationError> {
        let list = self.identity_list_mut(&IdentityScope::Server(server.clone()))?;
        remove_from(list, name)
    }

    /// Changes the identity of this name, which may be renamed: what names it
    /// follows.
    pub fn replace_identity(
        &mut self,
        name: &str,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        self.replace_following(&IdentityScope::Global, name, identity)
    }

    /// Changes an identity of a place. Renamed, the settings that named it
    /// name it still: those that reach it, not another of the same name nearer.
    fn replace_following(
        &mut self,
        scope: &IdentityScope,
        name: &str,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        let new = identity.name.trim().to_owned();
        let renamed = new.to_lowercase() != name.trim().to_lowercase();
        let followers = if renamed {
            self.naming(scope, name)
        } else {
            Vec::new()
        };
        let list = self.identity_list_mut(scope)?;
        replace_in(list, name, identity)?;
        for place in followers {
            if let Some(settings) = self.settings_of(&place) {
                settings.identity = Some(new.clone());
            }
        }
        Ok(())
    }

    /// The places whose default identity is the one of this name that `scope`
    /// defines, and not one of the same name nearer to them.
    fn naming(&self, scope: &IdentityScope, name: &str) -> Vec<Holder> {
        let wanted = name.trim().to_lowercase();
        let mut places = vec![Holder::Unsorted];
        places.extend(self.folders.keys().map(|&id| Holder::Folder(id)));
        places.extend(
            self.servers
                .keys()
                .map(|&id| Holder::Server(ServerId::Manual(id))),
        );
        places.extend(
            self.notes
                .values()
                .map(|note| Holder::Server(ServerId::Discovered(note.name.clone()))),
        );
        places
            .into_iter()
            .filter(|place| {
                let named = match place {
                    Holder::Unsorted => &self.unsorted,
                    Holder::Folder(id) => &self.folders[id].settings,
                    Holder::Server(ServerId::Manual(id)) => &self.servers[id].settings,
                    Holder::Server(ServerId::Discovered(at)) => &self.notes[&key(at)].settings,
                };
                named
                    .identity
                    .as_ref()
                    .is_some_and(|named| named.trim().to_lowercase() == wanted)
                    && self.reaches(place, &wanted).as_ref() == Some(scope)
            })
            .collect()
    }

    /// Where the identity of this (lowercase) name that a place sees is defined.
    fn reaches(&self, place: &Holder, wanted: &str) -> Option<IdentityScope> {
        let has = |list: &[Identity]| found(list, wanted).is_some();
        let (own, mut next) = match place {
            Holder::Unsorted => (None, None),
            Holder::Folder(id) => (None, Some(*id)),
            Holder::Server(server) => (
                Some(server).filter(|server| {
                    self.identity_list(&IdentityScope::Server((*server).clone()))
                        .is_some_and(has)
                }),
                self.context_folder(&IdentityScope::Server(server.clone())),
            ),
        };
        if let Some(server) = own {
            return Some(IdentityScope::Server(server.clone()));
        }
        while let Some(folder) = next.and_then(|id| self.folders.get(&id).map(|f| (id, f))) {
            if has(&folder.1.identities) {
                return Some(IdentityScope::Folder(folder.0));
            }
            next = Some(folder.1.parent).filter(|parent| *parent != FolderId::ROOT);
        }
        has(&self.identities).then_some(IdentityScope::Global)
    }

    /// The settings of a place, to change.
    fn settings_of(&mut self, place: &Holder) -> Option<&mut ServerSettings> {
        match place {
            Holder::Unsorted => Some(&mut self.unsorted),
            Holder::Folder(id) => self.folders.get_mut(id).map(|f| &mut f.settings),
            Holder::Server(ServerId::Manual(id)) => {
                self.servers.get_mut(id).map(|s| &mut s.settings)
            }
            Holder::Server(ServerId::Discovered(name)) => {
                self.notes.get_mut(&key(name)).map(|n| &mut n.settings)
            }
        }
    }

    /// Removes the identity of this name.
    pub fn remove_identity(&mut self, name: &str) -> Result<(), OrganisationError> {
        remove_from(&mut self.identities, name)
    }

    /// Defines an identity for a folder and what it holds. It hides the global
    /// one of the same name, and those of the folders above.
    pub fn add_folder_identity(
        &mut self,
        folder: FolderId,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        self.made(folder)?;
        let id = self.next_identity();
        match self.folders.get_mut(&folder) {
            Some(folder) => add_to(&mut folder.identities, Identity { id, ..identity }),
            None => Err(OrganisationError::NoSuchFolder),
        }
    }

    /// Changes the identity of this name that a folder defines.
    pub fn replace_folder_identity(
        &mut self,
        folder: FolderId,
        name: &str,
        identity: Identity,
    ) -> Result<(), OrganisationError> {
        self.made(folder)?;
        self.replace_following(&IdentityScope::Folder(folder), name, identity)
    }

    /// Removes the identity of this name that a folder defines.
    pub fn remove_folder_identity(
        &mut self,
        folder: FolderId,
        name: &str,
    ) -> Result<(), OrganisationError> {
        self.made(folder)?;
        match self.folders.get_mut(&folder) {
            Some(folder) => remove_from(&mut folder.identities, name),
            None => Err(OrganisationError::NoSuchFolder),
        }
    }

    /// A server as it will be kept, once checked.
    fn checked(&self, new: NewServer, id: u64) -> Result<ManualServer, OrganisationError> {
        let name = server_name(&new.name)?;
        let address = match &new.link {
            Some(_) => String::new(),
            None => address(&new.address)?,
        };
        // One waiting to be sorted stays so when saved; none is added there.
        let waiting = new.folder == FolderId::UNSORTED
            && self
                .server(id)
                .is_some_and(|server| server.folder == FolderId::UNSORTED);
        if !waiting {
            self.holds_manual(new.folder)?;
        }
        new.settings.validate()?;
        self.free_server(new.folder, &name, Some(id))?;
        Ok(ManualServer {
            id,
            name,
            address,
            link: new.link,
            folder: new.folder,
            tags: tags(&new.tags)?,
            settings: new.settings,
            identities: Vec::new(),
        })
    }

    /// Adds a server, and gives what designates it.
    pub fn add_server(&mut self, new: NewServer) -> Result<u64, OrganisationError> {
        let id = self.next_id;
        let mut server = self.checked(new, id)?;
        let mut settings = std::mem::take(&mut server.settings);
        self.take_id();
        self.servers.insert(id, server);
        self.absorb(&IdentityScope::Server(ServerId::Manual(id)), &mut settings);
        if let Some(server) = self.servers.get_mut(&id) {
            server.settings = settings;
        }
        Ok(id)
    }

    /// Saves a server anew.
    pub fn update_server(&mut self, id: u64, new: NewServer) -> Result<(), OrganisationError> {
        let Some(old) = self.servers.get(&id) else {
            return Err(OrganisationError::NoSuchServer);
        };
        // What the server defines for itself is not in the form.
        let identities = old.identities.clone();
        let mut server = self.checked(new, id)?;
        let mut settings = std::mem::take(&mut server.settings);
        server.identities = identities;
        self.servers.insert(id, server);
        self.absorb(&IdentityScope::Server(ServerId::Manual(id)), &mut settings);
        if let Some(server) = self.servers.get_mut(&id) {
            server.settings = settings;
        }
        Ok(())
    }

    /// Removes a server. Where it was a jump host, its address is written
    /// instead, so that the way stays.
    pub fn remove_server(&mut self, id: u64) -> Result<(), OrganisationError> {
        let removed = self
            .servers
            .remove(&id)
            .ok_or(OrganisationError::NoSuchServer)?;
        self.refused.retain(|refused| refused.server != id);
        let account = self.default_account(
            &removed.identities,
            removed.folder,
            removed.settings.identity.as_deref(),
        );
        let gone = ServerId::Manual(id);
        self.each_jump(|jump| {
            let Jump::Server { server, user, port } = jump else {
                return;
            };
            if *server != gone {
                return;
            }
            let host = removed.link.as_deref().unwrap_or(&removed.address);
            let port = port.or(removed.settings.port);
            let mut written = match port {
                Some(port) if host.contains(':') => format!("[{host}]:{port}"),
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            };
            if let Some(user) = user.as_ref().or(account.as_ref()) {
                written = format!("{user}@{written}");
            }
            *jump = Jump::Written(written);
        });
        Ok(())
    }

    /// The account of the identity of this name as a folder sees it: the
    /// nearest folder that defines it, then the whole organisation.
    fn default_account(
        &self,
        own: &[Identity],
        folder: FolderId,
        name: Option<&str>,
    ) -> Option<String> {
        let name = name?;
        if let Some(at) = found(own, name) {
            return own[at].user.clone();
        }
        let mut next = folder;
        while let Some(found_in) = self.folders.get(&next) {
            if let Some(at) = found(&found_in.identities, name) {
                return found_in.identities[at].user.clone();
            }
            if found_in.parent == next {
                break;
            }
            next = found_in.parent;
        }
        found(&self.identities, name).and_then(|at| self.identities[at].user.clone())
    }

    /// Visits every jump host written in a setting.
    pub(super) fn each_jump(&mut self, mut visit: impl FnMut(&mut Jump)) {
        let folders = self.folders.values_mut().map(|folder| &mut folder.settings);
        let servers = self.servers.values_mut().map(|server| &mut server.settings);
        let notes = self.notes.values_mut().map(|note| &mut note.settings);
        std::iter::once(&mut self.unsorted)
            .chain(folders)
            .chain(servers)
            .chain(notes)
            .flat_map(|settings| settings.jumps.iter_mut().flatten())
            .for_each(&mut visit);
    }

    /// The note of a discovered server, made if there is none.
    fn noted(&mut self, name: &str) -> &mut Note {
        self.notes.entry(key(name)).or_insert_with(|| Note {
            name: name.to_owned(),
            folder: FolderId::UNSORTED,
            tags: Vec::new(),
            aliases: Vec::new(),
            link: None,
            merged: false,
            settings: ServerSettings::default(),
            identities: Vec::new(),
        })
    }

    /// Applies a change to several servers, all of them or none.
    fn together(
        &mut self,
        servers: &[ServerId],
        mut change: impl FnMut(&mut Self, &ServerId) -> Result<(), OrganisationError>,
    ) -> Result<(), OrganisationError> {
        let mut changed = self.clone();
        for server in servers {
            change(&mut changed, server)?;
        }
        *self = changed;
        Ok(())
    }

    /// Puts servers in a folder.
    pub fn place(
        &mut self,
        servers: &[ServerId],
        folder: FolderId,
    ) -> Result<(), OrganisationError> {
        self.exists(folder)?;
        self.together(servers, |organisation, server| match server {
            ServerId::Manual(id) => {
                organisation.holds_manual(folder)?;
                let name = organisation
                    .server(*id)
                    .ok_or(OrganisationError::NoSuchServer)?
                    .name
                    .clone();
                organisation.free_server(folder, &name, Some(*id))?;
                if let Some(server) = organisation.servers.get_mut(id) {
                    server.folder = folder;
                }
                Ok(())
            }
            ServerId::Discovered(name) => {
                organisation.noted(name).folder = folder;
                Ok(())
            }
        })
    }

    /// The tags the user gave a server.
    fn tags_of(&mut self, server: &ServerId) -> Result<&mut Vec<String>, OrganisationError> {
        match server {
            ServerId::Manual(id) => self
                .servers
                .get_mut(id)
                .map(|server| &mut server.tags)
                .ok_or(OrganisationError::NoSuchServer),
            ServerId::Discovered(name) => Ok(&mut self.noted(name).tags),
        }
    }

    /// Replaces the tags the user gave a server.
    pub fn set_tags(
        &mut self,
        server: &ServerId,
        written: &[String],
    ) -> Result<(), OrganisationError> {
        let tags = tags(written)?;
        *self.tags_of(server)? = tags;
        Ok(())
    }

    /// Puts a tag on servers.
    pub fn add_tag(&mut self, servers: &[ServerId], tag: &str) -> Result<(), OrganisationError> {
        self.together(servers, |organisation, server| {
            let held = organisation.tags_of(server)?;
            let mut all = held.clone();
            all.push(tag.to_owned());
            *held = tags(&all)?;
            Ok(())
        })
    }

    /// Takes a tag off servers.
    pub fn remove_tag(&mut self, servers: &[ServerId], tag: &str) -> Result<(), OrganisationError> {
        self.together(servers, |organisation, server| {
            organisation
                .tags_of(server)?
                .retain(|held| !same(held, tag.trim()));
            Ok(())
        })
    }

    /// Sets the settings of a server.
    pub fn set_settings(
        &mut self,
        server: &ServerId,
        settings: ServerSettings,
    ) -> Result<(), OrganisationError> {
        let mut settings = settings;
        settings.validate()?;
        match server {
            ServerId::Manual(id) => {
                if !self.servers.contains_key(id) {
                    return Err(OrganisationError::NoSuchServer);
                }
                self.absorb(&IdentityScope::Server(server.clone()), &mut settings);
                if let Some(server) = self.servers.get_mut(id) {
                    server.settings = settings;
                }
            }
            ServerId::Discovered(name) => {
                self.noted(name);
                self.absorb(&IdentityScope::Server(server.clone()), &mut settings);
                self.noted(name).settings = settings;
            }
        }
        Ok(())
    }

    /// The filing rules, in the order they are tried.
    pub fn rules(&self) -> &[FilingRule] {
        &self.rules
    }

    /// Adds a rule filing into a folder of the user, tried after the others.
    pub fn add_rule(
        &mut self,
        criterion: Criterion,
        folder: FolderId,
    ) -> Result<u64, OrganisationError> {
        let criterion = criterion.checked()?;
        self.made(folder)?;
        let id = self.take_id();
        self.rules.push(FilingRule {
            id,
            folder,
            criterion,
        });
        Ok(id)
    }

    fn rule_rank(&self, id: u64) -> Result<usize, OrganisationError> {
        self.rules
            .iter()
            .position(|rule| rule.id == id)
            .ok_or(OrganisationError::NoSuchRule)
    }

    /// Changes what a rule says, leaving it where it stands.
    pub fn update_rule(
        &mut self,
        id: u64,
        criterion: Criterion,
        folder: FolderId,
    ) -> Result<(), OrganisationError> {
        let rank = self.rule_rank(id)?;
        let criterion = criterion.checked()?;
        self.made(folder)?;
        if let Some(rule) = self.rules.get_mut(rank) {
            *rule = FilingRule {
                id,
                folder,
                criterion,
            };
        }
        Ok(())
    }

    /// Refuses rules that are gone.
    fn all_rules(&self, ids: &[u64]) -> Result<(), OrganisationError> {
        ids.iter()
            .try_for_each(|&id| self.rule_rank(id).map(|_| ()))
    }

    /// Tries rules before the ones preceding them, their order kept among
    /// themselves.
    pub fn raise_rules(&mut self, ids: &[u64]) -> Result<(), OrganisationError> {
        self.all_rules(ids)?;
        for rank in 1..self.rules.len() {
            if ids.contains(&self.rules[rank].id) && !ids.contains(&self.rules[rank - 1].id) {
                self.rules.swap(rank - 1, rank);
            }
        }
        Ok(())
    }

    /// Tries rules after the ones following them.
    pub fn lower_rules(&mut self, ids: &[u64]) -> Result<(), OrganisationError> {
        self.all_rules(ids)?;
        for rank in (1..self.rules.len()).rev() {
            if ids.contains(&self.rules[rank - 1].id) && !ids.contains(&self.rules[rank].id) {
                self.rules.swap(rank - 1, rank);
            }
        }
        Ok(())
    }

    /// Removes rules; what they filed stays.
    pub fn remove_rules(&mut self, ids: &[u64]) -> Result<(), OrganisationError> {
        self.all_rules(ids)?;
        self.rules.retain(|rule| !ids.contains(&rule.id));
        Ok(())
    }

    /// The rules giving tags.
    pub fn tag_rules(&self) -> &[TagRule] {
        &self.tag_rules
    }

    /// Adds a rule giving tags.
    pub fn add_tag_rule(
        &mut self,
        criterion: Criterion,
        tags: &[String],
    ) -> Result<u64, OrganisationError> {
        let criterion = criterion.checked()?;
        let tags = given(tags)?;
        let id = self.take_id();
        self.tag_rules.push(TagRule {
            id,
            tags,
            criterion,
        });
        Ok(id)
    }

    /// Changes what a rule giving tags says.
    pub fn update_tag_rule(
        &mut self,
        id: u64,
        criterion: Criterion,
        tags: &[String],
    ) -> Result<(), OrganisationError> {
        let criterion = criterion.checked()?;
        let tags = given(tags)?;
        let rule = self
            .tag_rules
            .iter_mut()
            .find(|rule| rule.id == id)
            .ok_or(OrganisationError::NoSuchRule)?;
        *rule = TagRule {
            id,
            tags,
            criterion,
        };
        Ok(())
    }

    /// Removes rules giving tags, and with them what they gave.
    pub fn remove_tag_rules(&mut self, ids: &[u64]) -> Result<(), OrganisationError> {
        if !ids
            .iter()
            .all(|id| self.tag_rules.iter().any(|rule| rule.id == *id))
        {
            return Err(OrganisationError::NoSuchRule);
        }
        self.tag_rules.retain(|rule| !ids.contains(&rule.id));
        Ok(())
    }

    /// Places a discovered server where the first rule fitting it says.
    fn file(&mut self, name: &str, groups: &[String]) -> bool {
        let fitting = self
            .rules
            .iter()
            .find(|rule| rule.criterion.fits(name, groups));
        let Some(folder) = fitting.map(|rule| rule.folder) else {
            return false;
        };
        self.noted(name).folder = folder;
        true
    }

    /// Files the servers a discovery just added. One the user already noted
    /// something of keeps its place.
    pub fn file_arrivals(&mut self, inventory: &Inventory, added: &[String]) {
        let added: BTreeSet<&str> = added.iter().map(String::as_str).collect();
        for server in inventory.servers() {
            if added.contains(server.name.as_str()) && self.note(&server.name).is_none() {
                self.file(&server.name, &server.groups);
            }
        }
    }

    /// Files at once the servers still waiting that a rule just saved fits,
    /// each where the first rule fitting it says, and says how many moved.
    pub(crate) fn file_matching<'a>(
        &mut self,
        rule: u64,
        waiting: impl Iterator<Item = (&'a str, &'a [String])>,
    ) -> usize {
        let Some(criterion) = self
            .rules
            .iter()
            .find(|held| held.id == rule)
            .map(|held| held.criterion.clone())
        else {
            return 0;
        };
        waiting
            .filter(|(name, groups)| criterion.fits(name, groups) && self.file(name, groups))
            .count()
    }

    /// Files every discovered server still waiting, and says how many moved.
    pub fn file_unsorted(&mut self, inventory: &Inventory) -> usize {
        inventory
            .servers()
            .iter()
            .filter(|server| {
                self.note(&server.name)
                    .is_none_or(|note| note.folder == FolderId::UNSORTED)
                    && self.file(&server.name, &server.groups)
            })
            .count()
    }

    /// The manual servers naming a discovered one, by its full name or by its
    /// short name when it alone bears it; `host` says where the SSH
    /// configuration places a linked server. A discovered server is merged once.
    pub fn duplicates(
        &self,
        inventory: &Inventory,
        host: impl Fn(&str) -> Option<String>,
    ) -> Vec<Duplicate> {
        let mut full = BTreeMap::new();
        // The full name of a short one, unless several bear it.
        let mut short: BTreeMap<String, Option<&str>> = BTreeMap::new();
        for server in inventory.servers() {
            let name = key(&server.name);
            if let Some((first, _)) = name.split_once('.') {
                short
                    .entry(first.to_owned())
                    .and_modify(|only| *only = None)
                    .or_insert(Some(&server.name));
            }
            full.insert(name, server.name.as_str());
        }
        self.servers
            .values()
            .filter_map(|server| {
                let address = match &server.link {
                    Some(link) => host(link)?,
                    None => server.address.clone(),
                };
                let address = key(address.trim_end_matches('.'));
                let found = full
                    .get(&address)
                    .copied()
                    .or_else(|| short.get(&address).copied().flatten())?;
                let merged = self.note(found).is_some_and(|note| note.merged);
                let refused = self
                    .refused
                    .iter()
                    .any(|refused| refused.server == server.id && same(&refused.discovered, found));
                (!merged && !refused).then(|| Duplicate {
                    manual: server.id,
                    discovered: found.to_owned(),
                })
            })
            .collect()
    }

    /// Keeps two servers apart: they are not proposed again.
    pub fn refuse_merge(&mut self, manual: u64, discovered: &str) -> Result<(), OrganisationError> {
        if !self.servers.contains_key(&manual) {
            return Err(OrganisationError::NoSuchServer);
        }
        self.refused.push(Refused {
            server: manual,
            discovered: discovered.to_owned(),
        });
        Ok(())
    }

    /// Merges a manual server into a discovered one: it takes the folder, the
    /// tags, the settings and the SSH link of the manual server, and answers to
    /// its name too. Where the manual server was a jump host, the discovered
    /// one now is.
    pub fn merge(&mut self, manual: u64, discovered: &str) -> Result<(), OrganisationError> {
        let server = self
            .servers
            .remove(&manual)
            .ok_or(OrganisationError::NoSuchServer)?;
        self.refused.retain(|refused| refused.server != manual);
        let note = self.noted(discovered);
        note.folder = server.folder;
        note.tags.extend(server.tags);
        let mut seen = BTreeSet::new();
        note.tags.retain(|tag| seen.insert(tag.to_lowercase()));
        note.tags.sort_by_key(|tag| tag.to_lowercase());
        note.settings = server.settings.over(&note.settings);
        // What the server defined for itself goes with it; a name already
        // taken is told apart, and what names it follows.
        for mut identity in server.identities {
            let taken = |list: &[Identity], name: &str| found(list, name).is_some();
            if taken(&note.identities, &identity.name) {
                let old = identity.name.clone();
                let mut count = 1;
                while taken(&note.identities, &identity.name) {
                    count += 1;
                    identity.name = format!("{old} ({count})");
                }
                if note.settings.identity.as_deref() == Some(old.as_str()) {
                    note.settings.identity = Some(identity.name.clone());
                }
            }
            note.identities.push(identity);
        }
        if !same(&server.name, discovered) {
            note.aliases.push(server.name);
        }
        note.link = server.link.or(note.link.take());
        note.merged = true;
        let gone = ServerId::Manual(manual);
        let now = ServerId::Discovered(discovered.to_owned());
        self.each_jump(|jump| {
            if let Jump::Server { server, .. } = jump
                && *server == gone
            {
                *server = now.clone();
            }
        });
        Ok(())
    }

    /// Drops what was noted of discovered servers the inventory forgot.
    pub fn forget(&mut self, names: &[String]) {
        for name in names {
            self.notes.remove(&key(name));
        }
    }
}
