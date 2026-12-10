// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Following a connection step by step: what is shown of it, and the report that
//! may be copied.
//!
//! The report hides the names of the servers and accounts, the addresses, the
//! fingerprints of keys and the home of the user, so that it can be given to
//! someone outside.

use std::{
    net::IpAddr,
    path::Path,
    time::{Duration, SystemTime},
};

use crate::{
    i18n::{Language, Text},
    inventory::{FolderId, ServerId},
    recent::Destination,
    session::{Progress, SessionEnd, SessionEvent},
    ssh::{Defaults, Delegation, KeyPlace, Method, SettingOrigin, Step, applied},
    ticket::TicketStatus,
};

/// Where a diagnosis stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Steps may still come.
    Running,
    /// The account of the destination opened.
    Succeeded,
    /// The connection stopped before.
    Failed,
}

/// Where a setting of the destination comes from.
#[derive(Debug, Clone)]
enum Origin {
    Typed,
    Applied(SettingOrigin),
    /// A folder, by its path.
    Folder(String),
}

/// What a setting is worth, when that tells nothing of whom it is about.
#[derive(Debug, Clone)]
enum Worth {
    Untold,
    Methods(Vec<Method>),
    Delegation(Delegation),
    Yes(bool),
}

/// A setting applied to the destination.
#[derive(Debug, Clone)]
struct AppliedSetting {
    label: Text,
    worth: Worth,
    origin: Origin,
}

impl AppliedSetting {
    fn line(&self, language: Language) -> String {
        let origin = match &self.origin {
            Origin::Typed => language.text(Text::TypedOrigin).to_owned(),
            // It needs no folder: those were taken apart.
            Origin::Applied(origin) => language.origin(*origin, &Default::default()),
            Origin::Folder(path) => language.folder_origin(path),
        };
        let value = match &self.worth {
            Worth::Untold => {
                return format!("{} ({origin})", language.text(self.label));
            }
            Worth::Methods(methods) => language.methods(methods),
            Worth::Delegation(delegation) => language.delegation(*delegation).to_owned(),
            Worth::Yes(yes) => language.yes_or_no(*yes).to_owned(),
        };
        format!("{} ({origin})", language.labelled(self.label, &value))
    }
}

#[derive(Debug, Clone)]
enum Told {
    Step(Step),
    Said(Progress),
    End(SessionEnd),
}

impl Told {
    /// Whether it answers what was asked of the network, and so took a time. The
    /// others announce what comes.
    fn answers(&self) -> bool {
        match self {
            Self::Step(step) => matches!(
                step,
                Step::Resolved { .. }
                    | Step::HostKey { .. }
                    | Step::Offered { .. }
                    | Step::Refused { .. }
                    | Step::Partial { .. }
                    | Step::Opened { .. }
            ),
            Self::Said(_) | Self::End(_) => true,
        }
    }
}

/// A connection being diagnosed.
#[derive(Debug, Clone)]
pub struct Diagnosis {
    destination: String,
    home: String,
    /// The Kerberos ticket held as it started.
    ticket: Option<(TicketStatus, SystemTime)>,
    /// The settings of a destination of the inventory.
    settings: Vec<AppliedSetting>,
    /// What was told, and how long each answer took.
    told: Vec<(Told, Option<Duration>)>,
    /// When the time of the next answer starts; none while a question waits.
    since: Option<Duration>,
}

impl Diagnosis {
    /// Of the connection to `destination`, as typed, by a user of home `home`.
    pub fn new(destination: &str, home: &Path) -> Self {
        Self {
            destination: destination.to_owned(),
            home: home.display().to_string(),
            ticket: None,
            settings: Vec::new(),
            told: Vec::new(),
            since: None,
        }
    }

    /// Tells first where the user stands with their realm, as of `now`.
    pub fn with_ticket(mut self, status: TicketStatus, now: SystemTime) -> Self {
        self.ticket = Some((status, now));
        self
    }

    /// Tells where each setting of a server of the inventory comes from, what
    /// is `typed` coming before what applies to it.
    pub fn with_settings(
        mut self,
        server: &ServerId,
        typed: &Destination,
        defaults: &Defaults,
    ) -> Self {
        let Some(entry) = defaults.catalog.entry(server) else {
            return self;
        };
        let applied = applied(entry, defaults);
        let (user, address) = match typed.server.rsplit_once('@') {
            Some((_, address)) => (true, address),
            None => (false, typed.server.as_str()),
        };
        let port = host_of(address) != address.trim_matches(['[', ']']);
        let setting = |label, worth, given: bool, origin| AppliedSetting {
            label,
            worth,
            origin: match origin {
                _ if given => Origin::Typed,
                SettingOrigin::Folder(folder) if folder != FolderId::UNSORTED => {
                    Origin::Folder(defaults.catalog.path(folder))
                }
                origin => Origin::Applied(origin),
            },
        };
        let untold = || Worth::Untold;
        self.settings = vec![
            setting(Text::AccountLabel, untold(), user, applied.user.origin),
            setting(Text::PortLabel, untold(), port, applied.port.origin),
            setting(
                Text::JumpHostsLabel,
                untold(),
                !typed.jumps.is_empty(),
                applied.jumps.origin,
            ),
            setting(
                Text::KeyFileLabel,
                untold(),
                !typed.key.is_empty(),
                applied.key_file.origin,
            ),
            setting(
                Text::SignInOrder,
                Worth::Methods(applied.methods.value),
                false,
                applied.methods.origin,
            ),
            setting(
                Text::DelegationLabel,
                Worth::Delegation(applied.delegation.value),
                false,
                applied.delegation.origin,
            ),
            setting(
                Text::AgentForwardingLabel,
                Worth::Yes(applied.forward_agent.value),
                false,
                applied.forward_agent.origin,
            ),
        ];
        self
    }

    /// What is diagnosed, as typed.
    pub fn destination(&self) -> &str {
        &self.destination
    }

    /// Takes note of what the connection says, `at` this time since it started.
    pub fn follow(&mut self, event: &SessionEvent, at: Duration) {
        let told = match event {
            SessionEvent::Progress(Progress::Step(step)) => Told::Step(step.clone()),
            // Why a method could not be used is part of the story.
            SessionEvent::Progress(said @ Progress::KerberosFailed { .. }) => {
                Told::Said(said.clone())
            }
            SessionEvent::Closed(end) => Told::End(end.clone()),
            // The time the user takes is not that of the connection.
            SessionEvent::Question { .. } => {
                self.since = None;
                return;
            }
            _ => return,
        };
        let took = self
            .since
            .filter(|_| told.answers())
            .and_then(|since| at.checked_sub(since));
        self.since = Some(at);
        self.told.push((told, took));
    }

    /// Takes note that the user answered a question, `at` this time.
    pub fn answered(&mut self, at: Duration) {
        self.since = Some(at);
    }

    /// Where it stands.
    pub fn outcome(&self) -> Outcome {
        match self.told.last() {
            Some((Told::End(SessionEnd::Exited(Some(0))), _)) => Outcome::Succeeded,
            Some((Told::End(_), _)) => Outcome::Failed,
            _ => Outcome::Running,
        }
    }

    /// The ticket held and the settings applied, then a line for each step, in
    /// order.
    pub fn lines(&self, language: Language) -> Vec<String> {
        let ticket = self
            .ticket
            .as_ref()
            .map(|(status, now)| language.ticket_status(status, *now));
        let steps = self.told.iter().filter_map(|(told, took)| {
            let line = match told {
                Told::Step(step) => language.diagnosis_step(step),
                Told::Said(progress) => language.progress(progress)?,
                Told::End(SessionEnd::Exited(Some(0))) => language.diagnosis_succeeded(),
                Told::End(end) => language.session_ended(end),
            };
            Some(match took {
                Some(took) => format!("{line} (+{} ms)", took.as_millis()),
                None => line,
            })
        });
        let settings = self.settings.iter().map(|one| one.line(language));
        ticket.into_iter().chain(settings).chain(steps).collect()
    }

    /// The text to copy, `masked` hiding what tells whom it is about.
    pub fn report(&self, language: Language, version: &str, masked: bool) -> String {
        let mut report = format!(
            "{}\n{}\n",
            language.diagnosis_title(version),
            self.destination
        );
        for line in self.lines(language) {
            report.push_str(&line);
            report.push('\n');
        }
        if !masked {
            return report;
        }
        let (title, rest) = report.split_once('\n').unwrap_or((&report, ""));
        // The first line names the application and its version alone.
        format!("{title}\n{}", self.masking().apply(rest))
    }

    /// What is known to tell whom the diagnosis is about.
    fn masking(&self) -> Masking {
        let mut masking = Masking {
            home: self.home.clone(),
            files: Vec::new(),
            known: Vec::new(),
        };
        let (mut servers, mut accounts) = (0, 0);
        let mut server = |masking: &mut Masking, name: &str| {
            let host = host_of(name);
            if masking.add(host, format!("<server {}>", servers + 1)) {
                servers += 1;
            }
        };
        let mut account = |masking: &mut Masking, name: &str| {
            if masking.add(name, format!("<account {}>", accounts + 1)) {
                accounts += 1;
            }
        };
        for (told, _) in &self.told {
            match told {
                Told::Step(Step::Target {
                    server: name, user, ..
                }) => {
                    server(&mut masking, name);
                    account(&mut masking, user);
                }
                // The path of a socket may name the account of the computer.
                Told::Step(Step::Agent {
                    socket: Some(socket),
                    ..
                }) => masking.add_file(&socket.display().to_string()),
                // The name of a key file may tell what it opens.
                Told::Step(Step::Key {
                    place: KeyPlace::File(file),
                    ..
                }) => masking.add_file(&file.display().to_string()),
                _ => {}
            }
        }
        let (user, host) = match self.destination.rsplit_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, self.destination.as_str()),
        };
        if let Some(user) = user {
            account(&mut masking, user);
        }
        server(&mut masking, host);
        if let Some((TicketStatus::Valid(held) | TicketStatus::Expired(held), _)) = &self.ticket {
            match held.principal.rsplit_once('@') {
                Some((name, realm)) => {
                    account(&mut masking, name);
                    masking.add(realm, "<realm>".to_owned());
                }
                None => account(&mut masking, &held.principal),
            }
        }
        let folders = self.settings.iter().filter_map(|one| match &one.origin {
            Origin::Folder(path) => Some(path),
            _ => None,
        });
        let mut count = 0;
        for path in folders {
            if masking.add(path, format!("<folder {}>", count + 1)) {
                count += 1;
            }
        }
        // The longest first: a short name may be part of a longer one.
        masking
            .files
            .sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        masking
            .known
            .sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        masking
    }
}

/// The name or address of a server written `host[:port]`.
fn host_of(server: &str) -> &str {
    if let Some(bracketed) = server.strip_prefix('[') {
        return bracketed.split(']').next().unwrap_or(bracketed);
    }
    match server.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => host,
        _ => server,
    }
}

struct Masking {
    home: String,
    /// Key files, hidden before the home their paths may start with.
    files: Vec<(String, String)>,
    /// Names, each with what stands for it.
    known: Vec<(String, String)>,
}

/// Whether a character continues a name.
fn names(character: char) -> bool {
    character.is_alphanumeric() || "-_".contains(character)
}

impl Masking {
    /// Hides a name, unless it already is. Addresses are hidden on their own.
    fn add(&mut self, name: &str, stand: String) -> bool {
        let known = self
            .known
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name));
        if name.is_empty() || known || name.parse::<IpAddr>().is_ok() {
            return false;
        }
        self.known.push((name.to_owned(), stand));
        true
    }

    /// Hides the path of a file, unless it already is.
    fn add_file(&mut self, path: &str) {
        if !self.files.iter().any(|(known, _)| known == path) {
            let stand = format!("<key file {}>", self.files.len() + 1);
            self.files.push((path.to_owned(), stand));
        }
    }

    fn apply(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (path, stand) in &self.files {
            text = text.replace(path, stand);
        }
        if self.home.len() > 1 {
            text = text.replace(&self.home, "~");
        }
        for (name, stand) in &self.known {
            text = replace_word(&text, name, stand);
        }
        hide_the_rest(&text)
    }
}

/// Replaces `name`, whatever its case, where it is not part of a longer word.
fn replace_word(text: &str, name: &str, stand: &str) -> String {
    let (lower, wanted) = (text.to_ascii_lowercase(), name.to_ascii_lowercase());
    let mut replaced = String::with_capacity(text.len());
    let mut done = 0;
    for (start, found) in lower.match_indices(&wanted) {
        let end = start + found.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if start >= done && !before.is_some_and(names) && !after.is_some_and(names) {
            replaced.push_str(&text[done..start]);
            replaced.push_str(stand);
            done = end;
        }
    }
    replaced.push_str(&text[done..]);
    replaced
}

/// Hides what tells whom it is about without being known in advance: addresses,
/// fingerprints of keys, and anything written like the name of a domain.
fn hide_the_rest(text: &str) -> String {
    let part = |character: char| names(character) || ".:+/".contains(character);
    let mut hidden = String::with_capacity(text.len());
    let mut addresses: Vec<IpAddr> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let length = rest.find(|c| !part(c)).unwrap_or(rest.len());
        if length == 0 {
            let character = rest.chars().next().map_or(1, char::len_utf8);
            hidden.push_str(&rest[..character]);
            rest = &rest[character..];
            continue;
        }
        let (word, after) = rest.split_at(length);
        rest = after;
        // A sentence ends with a full stop, a label with a colon.
        let core = word.trim_end_matches(['.', ':']);
        let tail = &word[core.len()..];
        if core.starts_with("SHA256:") {
            hidden.push_str("<key>");
        } else if let Ok(address) = core.parse::<IpAddr>() {
            let rank = addresses
                .iter()
                .position(|&known| known == address)
                .unwrap_or_else(|| {
                    addresses.push(address);
                    addresses.len() - 1
                });
            hidden.push_str(&format!("<address {}>", rank + 1));
        } else if let Some((before, port)) = core.rsplit_once(':')
            && port.parse::<u16>().is_ok()
            && is_domain(before)
        {
            hidden.push_str(&format!("<name>:{port}"));
        } else if is_domain(core) {
            hidden.push_str("<name>");
        } else {
            hidden.push_str(core);
        }
        hidden.push_str(tail);
    }
    hidden
}

/// Whether a word is written like the name of a domain, its last part being of
/// letters.
fn is_domain(word: &str) -> bool {
    let mut labels = word.split('.');
    let last = labels.next_back().unwrap_or_default();
    let sound = |label: &str| !label.is_empty() && label.chars().all(names);
    last.len() > 1
        && last.chars().all(|c| c.is_ascii_alphabetic())
        && word.contains('.')
        && labels.all(sound)
}
