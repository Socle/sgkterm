// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ssh_config` file of the user, read and never written.
//!
//! Only a defined set of options is applied; the others are named to the user.
//! `Match` blocks are skipped whole, since their conditions are not evaluated.

use std::{
    collections::BTreeSet,
    fmt, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use super::{Forward, Method, known_hosts::matches_pattern};

mod forwarding;
mod imported;

pub(crate) use imported::HostRefusal;

/// Deepest chain of files including one another.
const DEPTH: usize = 16;

/// Servers hosting repositories: they give no shell.
const FORGES: [&str; 9] = [
    "github.com",
    "ssh.github.com",
    "gitlab.com",
    "altssh.gitlab.com",
    "bitbucket.org",
    "altssh.bitbucket.org",
    "codeberg.org",
    "ssh.dev.azure.com",
    "vs-ssh.visualstudio.com",
];

/// The options SGKterm applies.
const APPLIED: [&str; 20] = [
    "hostname",
    "user",
    "port",
    "identityfile",
    "identitiesonly",
    "identityagent",
    "proxyjump",
    "proxycommand",
    "userknownhostsfile",
    "globalknownhostsfile",
    "hostkeyalias",
    "connecttimeout",
    "serveraliveinterval",
    "serveralivecountmax",
    "preferredauthentications",
    "pubkeyauthentication",
    "passwordauthentication",
    "gssapiauthentication",
    "gssapidelegatecredentials",
    "forwardagent",
];

/// A configuration that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    file: PathBuf,
    reason: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.file.display(), self.reason)
    }
}

impl std::error::Error for ConfigError {}

/// Where a value was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Origin {
    pub file: PathBuf,
    pub line: usize,
    /// The option, as spelled there.
    pub option: String,
}

/// A text of the file, still holding its tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Raw {
    pub text: String,
    pub origin: Origin,
}

/// What stands between this computer and a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Proxy {
    /// Nothing, said explicitly.
    Direct,
    /// Jump hosts.
    Jump(Raw),
    /// A command, which SGKterm does not run.
    Command,
}

/// The options that apply to one server.
#[derive(Debug, Default)]
pub(super) struct Settings {
    pub host_name: Option<Raw>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_files: Option<Vec<Raw>>,
    pub identities_only: Option<bool>,
    pub identity_agent: Option<Raw>,
    pub proxy: Option<Proxy>,
    pub user_known_hosts: Option<Vec<Raw>>,
    pub global_known_hosts: Option<Vec<Raw>>,
    pub host_key_alias: Option<String>,
    pub connect_timeout: Option<Duration>,
    pub alive_interval: Option<Duration>,
    pub alive_count: Option<usize>,
    pub preferred: Option<Vec<Method>>,
    pub public_key: Option<bool>,
    pub password: Option<bool>,
    pub kerberos: Option<bool>,
    pub delegate: Option<bool>,
    pub forward_agent: Option<bool>,
    /// The forwardings written, which sessions do not open.
    pub forwards: Vec<Forward>,
    /// Names of the options that apply but are not honoured.
    pub ignored: Vec<String>,
    /// The first applied option whose value cannot be read.
    pub invalid: Option<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Host {
        patterns: Vec<String>,
        /// The line the block starts at, in its file.
        line: usize,
    },
    Match,
    Option {
        origin: Origin,
        /// Everything after the keyword.
        rest: String,
    },
    Include(Vec<Item>),
}

/// A configuration, with the files it includes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SshConfig {
    items: Vec<Item>,
    /// Every file read, in order.
    files: Vec<PathBuf>,
}

impl SshConfig {
    /// Reads a configuration file; its absence gives an empty configuration.
    /// Relative inclusions are looked for in the `.ssh` folder of `home`.
    pub fn load(file: &Path, home: &Path) -> Result<Self, ConfigError> {
        let mut files = Vec::new();
        let items = read(file, home, 0, &mut files)?;
        Ok(Self { items, files })
    }

    /// The servers that can be chosen by name, in the order of the file. Names
    /// made for Git, which open no shell, are left out.
    pub fn hosts(&self) -> Vec<String> {
        let mut names = self.written();
        names.retain(|name| !self.is_for_git(name));
        names
    }

    /// Whether the file has a block for exactly this name.
    pub(super) fn names(&self, name: &str) -> bool {
        self.written().iter().any(|written| written == name)
    }

    /// Every name a block of the file is written for, patterns left aside.
    fn written(&self) -> Vec<String> {
        self.blocks().into_iter().map(|(name, _)| name).collect()
    }

    /// The same, each with the line its first block starts at, in its file.
    fn blocks(&self) -> Vec<(String, usize)> {
        fn collect(items: &[Item], seen: &mut BTreeSet<String>, blocks: &mut Vec<(String, usize)>) {
            for item in items {
                match item {
                    Item::Host { patterns, line } => {
                        for pattern in patterns {
                            let named = !pattern.starts_with('!') && !pattern.contains(['*', '?']);
                            if named && seen.insert(pattern.clone()) {
                                blocks.push((pattern.clone(), *line));
                            }
                        }
                    }
                    Item::Include(items) => collect(items, seen, blocks),
                    Item::Match | Item::Option { .. } => {}
                }
            }
        }
        let mut blocks = Vec::new();
        collect(&self.items, &mut BTreeSet::new(), &mut blocks);
        blocks
    }

    /// Whether a name serves Git: it logs in as `git`, or leads to a forge.
    fn is_for_git(&self, name: &str) -> bool {
        let settings = self.resolve(name);
        let host = settings
            .host_name
            .map_or_else(|| name.to_owned(), |raw| raw.text.replace("%h", name));
        settings.user.as_deref() == Some("git")
            || FORGES.iter().any(|forge| host.eq_ignore_ascii_case(forge))
    }

    /// The forwardings written for a server, those SGKterm can open, in order.
    pub fn forwards(&self, name: &str) -> Vec<Forward> {
        self.resolve(name).forwards
    }

    /// The options of a server. The first value found for an option wins.
    pub(super) fn resolve(&self, name: &str) -> Settings {
        let mut settings = Settings::default();
        walk(&self.items, name, true, &mut settings);
        settings
    }
}

/// Applies the items of a file. `enclosing` says whether the block that included
/// the file speaks of the server.
fn walk(items: &[Item], name: &str, enclosing: bool, settings: &mut Settings) {
    let mut active = enclosing;
    for item in items {
        match item {
            Item::Host { patterns, .. } => active = enclosing && matches(patterns, name),
            Item::Match => {
                active = false;
                if enclosing {
                    ignore(settings, "Match");
                }
            }
            Item::Option { origin, rest } if active => apply(settings, origin, rest),
            Item::Option { .. } => {}
            Item::Include(items) => walk(items, name, active, settings),
        }
    }
}

fn matches(patterns: &[String], name: &str) -> bool {
    let mut matched = false;
    for pattern in patterns {
        if let Some(excluded) = pattern.strip_prefix('!') {
            if matches_pattern(excluded, name) {
                return false;
            }
        } else {
            matched |= matches_pattern(pattern, name);
        }
    }
    matched
}

fn ignore(settings: &mut Settings, option: &str) {
    if !settings
        .ignored
        .iter()
        .any(|known| known.eq_ignore_ascii_case(option))
    {
        settings.ignored.push(option.to_owned());
    }
}

/// Keeps a value unless an earlier one was found.
fn first<T>(slot: &mut Option<T>, value: Option<T>) -> bool {
    let readable = value.is_some();
    if slot.is_none() {
        *slot = value;
    }
    readable
}

fn apply(settings: &mut Settings, origin: &Origin, rest: &str) {
    let keyword = origin.option.to_ascii_lowercase();
    // Kept to be offered as tunnels; a session still says it opens none.
    if let Some(forward) = forwarding::read(&keyword, rest) {
        settings.forwards.push(forward);
    }
    if !APPLIED.contains(&keyword.as_str()) {
        ignore(settings, &origin.option);
        return;
    }
    // A command is the rest of the line, quotes and all.
    if keyword == "proxycommand" {
        let proxy = if rest.trim().eq_ignore_ascii_case("none") {
            Proxy::Direct
        } else {
            Proxy::Command
        };
        first(&mut settings.proxy, Some(proxy));
        return;
    }
    let words = words(rest).unwrap_or_default();
    let one = match words.as_slice() {
        [word] => Some(word.as_str()),
        _ => None,
    };
    let raw = |text: &str| Raw {
        text: text.to_owned(),
        origin: origin.clone(),
    };
    let raws = || (!words.is_empty()).then(|| words.iter().map(|word| raw(word)).collect());
    let text = one.map(str::to_owned);
    let readable = match keyword.as_str() {
        "hostname" => first(&mut settings.host_name, one.map(raw)),
        "user" => first(&mut settings.user, text),
        "port" => {
            let port = one
                .and_then(|word| word.parse().ok())
                .filter(|port| *port > 0);
            first(&mut settings.port, port)
        }
        // Key files add up.
        "identityfile" => one.is_some_and(|word| {
            let files = settings.identity_files.get_or_insert_default();
            if word != "none" {
                files.push(raw(word));
            }
            true
        }),
        "identitiesonly" => first(&mut settings.identities_only, one.and_then(boolean)),
        "identityagent" => first(&mut settings.identity_agent, one.map(raw)),
        "proxyjump" => {
            let proxy = one.map(|word| match word {
                "none" => Proxy::Direct,
                word => Proxy::Jump(raw(word)),
            });
            first(&mut settings.proxy, proxy)
        }
        "userknownhostsfile" => first(&mut settings.user_known_hosts, raws()),
        "globalknownhostsfile" => first(&mut settings.global_known_hosts, raws()),
        "hostkeyalias" => first(&mut settings.host_key_alias, text),
        "connecttimeout" if one == Some("none") => true,
        "connecttimeout" => first(&mut settings.connect_timeout, one.and_then(delay)),
        "serveraliveinterval" => first(&mut settings.alive_interval, one.and_then(delay)),
        "serveralivecountmax" => {
            let count = one.and_then(|word| word.parse().ok());
            first(&mut settings.alive_count, count)
        }
        "preferredauthentications" => {
            let methods = one.map(|word| word.split(',').filter_map(method).collect());
            first(&mut settings.preferred, methods)
        }
        "pubkeyauthentication" => first(&mut settings.public_key, one.and_then(boolean)),
        "passwordauthentication" => first(&mut settings.password, one.and_then(boolean)),
        "gssapiauthentication" => first(&mut settings.kerberos, one.and_then(boolean)),
        "gssapidelegatecredentials" => first(&mut settings.delegate, one.and_then(boolean)),
        "forwardagent" => match one.and_then(boolean) {
            Some(lent) => first(&mut settings.forward_agent, Some(lent)),
            // A socket or a variable naming another agent than the one in use.
            // The first value written holds: a later `yes` must not lend the
            // agent in use where the file names another.
            None => {
                if settings.forward_agent.is_none() {
                    settings.forward_agent = Some(false);
                    ignore(settings, "ForwardAgent");
                }
                true
            }
        },
        _ => true,
    };
    if !readable && settings.invalid.is_none() {
        settings.invalid = Some(origin.clone());
    }
}

fn boolean(word: &str) -> Option<bool> {
    match word.to_ascii_lowercase().as_str() {
        "yes" | "true" => Some(true),
        "no" | "false" => Some(false),
        _ => None,
    }
}

/// A duration in seconds, or in the unit its last letter names.
fn delay(word: &str) -> Option<Duration> {
    let (number, unit) = match word.char_indices().last()? {
        (end, 's' | 'S') => (&word[..end], 1),
        (end, 'm' | 'M') => (&word[..end], 60),
        (end, 'h' | 'H') => (&word[..end], 3600),
        _ => (word, 1),
    };
    let number: u64 = number.parse().ok()?;
    number.checked_mul(unit).map(Duration::from_secs)
}

/// A method SGKterm knows; the others are passed over.
fn method(name: &str) -> Option<Method> {
    match name {
        "gssapi-with-mic" => Some(Method::Kerberos),
        "publickey" => Some(Method::PublicKey),
        "keyboard-interactive" => Some(Method::KeyboardInteractive),
        "password" => Some(Method::Password),
        _ => None,
    }
}

/// The words of a line, quotes grouping them and `#` ending it. `None` when a
/// quote is left open.
fn words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut characters = text.chars().peekable();
    loop {
        while characters.next_if(|c| c.is_whitespace()).is_some() {}
        match characters.peek() {
            None | Some('#') => return Some(words),
            Some(_) => {}
        }
        let mut word = String::new();
        let mut quoted = false;
        while let Some(c) = characters.next_if(|c| quoted || !c.is_whitespace()) {
            if c == '"' {
                quoted = !quoted;
            } else {
                word.push(c);
            }
        }
        if quoted {
            return None;
        }
        words.push(word);
    }
}

/// Splits `Keyword value` or `Keyword=value`.
fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let (keyword, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    Some((keyword, rest))
}

fn read(
    file: &Path,
    home: &Path,
    depth: usize,
    files: &mut Vec<PathBuf>,
) -> Result<Vec<Item>, ConfigError> {
    let failed = |reason: String| ConfigError {
        file: file.to_path_buf(),
        reason,
    };
    if depth > DEPTH {
        return Err(failed("too many files include one another".to_owned()));
    }
    let content = match fs::read(file) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error.to_string())),
    };
    if !files.iter().any(|read| read == file) {
        files.push(file.to_path_buf());
    }
    let mut items = Vec::new();
    for (index, line) in String::from_utf8_lossy(&content).lines().enumerate() {
        let Some((keyword, rest)) = split(line) else {
            continue;
        };
        items.push(match keyword.to_ascii_lowercase().as_str() {
            // A block whose names cannot be read speaks of no server.
            "host" => Item::Host {
                patterns: words(rest).unwrap_or_default(),
                line: index + 1,
            },
            "match" => Item::Match,
            "include" => {
                // Each file starts in the enclosing block, so each is an item.
                for pattern in words(rest).unwrap_or_default() {
                    for path in expand(&pattern, home) {
                        items.push(Item::Include(read(&path, home, depth + 1, files)?));
                    }
                }
                continue;
            }
            _ => Item::Option {
                origin: Origin {
                    file: file.to_path_buf(),
                    line: index + 1,
                    option: keyword.to_owned(),
                },
                rest: rest.to_owned(),
            },
        });
    }
    Ok(items)
}

/// The files an inclusion names, in order. Its parts may hold `*` and `?`.
fn expand(pattern: &str, home: &Path) -> Vec<PathBuf> {
    let path = match pattern.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => home.join(".ssh").join(pattern),
    };
    let mut found = vec![PathBuf::new()];
    for part in path.components() {
        let name = part.as_os_str().to_string_lossy();
        if !name.contains(['*', '?']) {
            for path in &mut found {
                path.push(part);
            }
            continue;
        }
        found = found
            .iter()
            .flat_map(|folder| {
                let mut matching: Vec<PathBuf> = fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|entry| {
                        let file = entry.file_name();
                        let file = file.to_string_lossy();
                        // As in a shell, hidden files must be asked for.
                        (name.starts_with('.') || !file.starts_with('.'))
                            && matches_pattern(&name, &file)
                    })
                    .map(|entry| entry.path())
                    .collect();
                matching.sort();
                matching
            })
            .collect();
    }
    found.retain(|path| path.is_file());
    found
}
