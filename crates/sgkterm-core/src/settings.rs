// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Settings the user may change, read from `settings.toml`.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::{
    i18n::Language,
    patterns::{self, Pattern},
    ssh::Delegation,
};

const MAXIMUM_HISTORY: usize = 100_000;
/// The size of the text of the terminals, in points, when none is chosen.
pub const USUAL_FONT_SIZE: u16 = 14;
/// The smallest size that can be chosen.
pub const SMALLEST_FONT_SIZE: u16 = 8;
/// The largest size that can be chosen.
pub const LARGEST_FONT_SIZE: u16 = 40;

/// The size one step larger (`step` positive) or smaller than `size`, within the
/// sizes that can be chosen.
pub fn zoomed(size: u16, step: i16) -> u16 {
    size.saturating_add_signed(step)
        .clamp(SMALLEST_FONT_SIZE, LARGEST_FONT_SIZE)
}
/// The longest wait before a command is told of, in seconds: a day.
const LONGEST_NOTICE: u64 = 86_400;
/// The wait after which a command of a local terminal is told of, as usual.
const USUAL_NOTICE: u64 = 30;
/// The longest time without activity before the vault locks, in minutes: a day.
const LONGEST_LOCK: u64 = 1_440;
/// The usual time without activity before the vault locks, in minutes.
const USUAL_LOCK: u64 = 15;

/// The settings of the application.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Lines kept above the screen of each terminal.
    pub history_lines: usize,
    /// Language of the interface; that of the system when absent.
    pub language: Option<Language>,
    /// Whether Option sends Meta instead of typing the character of the layout.
    pub option_as_meta: bool,
    /// Which servers receive the Kerberos ticket, when the SSH configuration
    /// does not say.
    pub ticket_delegation: TicketDelegation,
    /// File of the authority of the Kerberos realm, for a computer that is not
    /// configured with it; only one-time codes need it.
    pub kerberos_ca_file: Option<PathBuf>,
    /// The seconds a command of a local terminal must run to be told of when
    /// it ends and the application is not in front; never when absent (`0` in
    /// the file). Only shells that signal their commands can be followed.
    pub notify_after: Option<u64>,
    /// The same on servers. Absent, as usual, nothing is typed in their shells.
    pub notify_after_ssh: Option<u64>,
    /// Whether the commands of servers are followed. Never said, they are when
    /// their end is to be told of.
    pub follow_server_commands: Option<bool>,
    /// Whether SGKterm makes the bash and zsh shells signal their commands:
    /// local ones, and those of servers when they are to be told of. Only the
    /// file can say no, for shells that already do.
    pub shell_marks: bool,
    /// The minutes without activity after which the vault locks by itself;
    /// never when absent (`0` in the file). It locks before the computer sleeps
    /// whatever this says.
    pub lock_after: Option<u64>,
    /// Words coloured in the output of terminals.
    pub highlight: Vec<Pattern>,
    /// The SSH agent used before the one the application inherited, which from
    /// the Dock is that of the system: the path of its socket, absolute or
    /// under `~/`, or `none`. Absent, `SSH_AUTH_SOCK` says.
    pub ssh_agent: Option<String>,
    /// The family of the font of the terminals; the one shipped when absent.
    pub font: Option<String>,
    /// The size of the text of the terminals, in points; the usual one when
    /// absent.
    pub font_size: Option<u16>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            history_lines: 3000,
            language: None,
            option_as_meta: false,
            ticket_delegation: TicketDelegation::Never,
            kerberos_ca_file: None,
            notify_after: Some(USUAL_NOTICE),
            notify_after_ssh: None,
            follow_server_commands: None,
            shell_marks: true,
            lock_after: Some(USUAL_LOCK),
            highlight: Vec::new(),
            ssh_agent: None,
            font: None,
            font_size: None,
        }
    }
}

/// The delegation of the Kerberos ticket the settings can ask for. Giving it to
/// any server is only for the SSH configuration to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TicketDelegation {
    /// No server.
    Never,
    /// The servers the realm marks as safe for it.
    TrustedServers,
}

impl From<TicketDelegation> for Delegation {
    fn from(setting: TicketDelegation) -> Self {
        match setting {
            TicketDelegation::Never => Self::Never,
            TicketDelegation::TrustedServers => Self::IfTrusted,
        }
    }
}

/// Why the settings file cannot be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// The file exists but cannot be read.
    Unreadable(String),
    /// The file does not describe settings.
    Invalid(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(reason) | Self::Invalid(reason) => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// The size of the text of the terminals, in points.
    pub fn text_size(&self) -> u16 {
        self.font_size.unwrap_or(USUAL_FONT_SIZE)
    }

    /// The seconds after which a command is told of, on a server or here.
    pub fn notify_after(&self, server: bool) -> Option<u64> {
        if server {
            self.notify_after_ssh
        } else {
            self.notify_after
        }
    }

    /// Whether any command may be told of.
    pub fn notifies(&self) -> bool {
        self.notify_after.is_some() || self.notify_after_ssh.is_some()
    }

    /// Whether local shells are made to signal their commands.
    pub fn signals_local_commands(&self) -> bool {
        self.shell_marks
    }

    /// Whether SGKterm types in the shells of servers what makes them signal
    /// their commands.
    pub fn signals_server_commands(&self) -> bool {
        self.shell_marks && self.follows_servers()
    }

    /// Whether the user wants the commands of servers followed.
    pub fn follows_servers(&self) -> bool {
        self.follow_server_commands
            .unwrap_or(self.notify_after_ssh.is_some())
    }

    /// Whether Alt with a character sends Meta. Only the Option key of macOS
    /// types characters of its own, so only there is it a choice.
    pub fn alt_is_meta(&self) -> bool {
        !cfg!(target_os = "macos") || self.option_as_meta
    }

    /// Reads a settings file; its absence gives the default settings.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(SettingsError::Unreadable(error.to_string())),
        }
    }

    /// Reads settings written in TOML.
    pub fn parse(text: &str) -> Result<Self, SettingsError> {
        let mut settings: Self = toml::from_str(text)
            .map_err(|error| SettingsError::Invalid(error.message().to_owned()))?;
        patterns::check(&settings.highlight).map_err(SettingsError::Invalid)?;
        if let Some(agent) = &settings.ssh_agent
            && !crate::inventory::is_agent(agent)
        {
            return Err(SettingsError::Invalid(format!(
                "ssh_agent: {agent:?} is neither none nor the absolute path of a socket"
            )));
        }
        if let Some(font) = &settings.font
            && !crate::fonts::is_font_name(font)
        {
            return Err(SettingsError::Invalid(format!(
                "font: {font:?} is not the name of a font"
            )));
        }
        settings.font = settings.font.map(|font| font.trim().to_owned());
        settings.font_size = settings
            .font_size
            .map(|size| size.clamp(SMALLEST_FONT_SIZE, LARGEST_FONT_SIZE));
        settings.history_lines = settings.history_lines.min(MAXIMUM_HISTORY);
        // Zero says never.
        let wait = |seconds: Option<u64>| {
            seconds
                .filter(|&seconds| seconds > 0)
                .map(|seconds| seconds.min(LONGEST_NOTICE))
        };
        settings.notify_after = wait(settings.notify_after);
        settings.notify_after_ssh = wait(settings.notify_after_ssh);
        // Zero says never.
        settings.lock_after = settings
            .lock_after
            .filter(|&minutes| minutes > 0)
            .map(|minutes| minutes.min(LONGEST_LOCK));
        Ok(settings)
    }

    /// The settings file saying these settings, made from what it holds now:
    /// only what changed is written, the rest stays as the user wrote it. A
    /// file that cannot be applied is not rewritten.
    pub fn rewritten(&self, text: &str) -> Result<String, SettingsError> {
        let before = Self::parse(text)?;
        patterns::check(&self.highlight).map_err(SettingsError::Invalid)?;
        let mut file: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
            SettingsError::Invalid(error.message().to_owned())
        })?;
        if self.history_lines != before.history_lines {
            let lines = self.history_lines.min(MAXIMUM_HISTORY);
            set(&mut file, "history_lines", Some(lines as i64));
        }
        if self.language != before.language {
            let code = self.language.map(Language::code);
            set(&mut file, "language", code);
        }
        if self.option_as_meta != before.option_as_meta {
            set(&mut file, "option_as_meta", Some(self.option_as_meta));
        }
        if self.ticket_delegation != before.ticket_delegation {
            let delegation = match self.ticket_delegation {
                TicketDelegation::Never => "never",
                TicketDelegation::TrustedServers => "trusted-servers",
            };
            set(&mut file, "ticket_delegation", Some(delegation));
        }
        if self.kerberos_ca_file != before.kerberos_ca_file {
            let path =
                match &self.kerberos_ca_file {
                    Some(path) => Some(path.to_str().ok_or_else(|| {
                        SettingsError::Invalid("a path that is not text".to_owned())
                    })?),
                    None => None,
                };
            set(&mut file, "kerberos_ca_file", path);
        }
        let written = |seconds: u64| seconds.clamp(1, LONGEST_NOTICE) as i64;
        if self.notify_after != before.notify_after {
            // Never is written, as an absent key says the usual wait.
            let seconds = self.notify_after.map_or(0, written);
            set(&mut file, "notify_after", Some(seconds));
        }
        if self.notify_after_ssh != before.notify_after_ssh {
            let seconds = self.notify_after_ssh.map(written);
            set(&mut file, "notify_after_ssh", seconds);
        }
        if self.follow_server_commands != before.follow_server_commands {
            set(
                &mut file,
                "follow_server_commands",
                self.follow_server_commands,
            );
        }
        if self.lock_after != before.lock_after {
            // Never is written, as an absent key says the usual time.
            let minutes = self
                .lock_after
                .map_or(0, |minutes| minutes.clamp(1, LONGEST_LOCK));
            set(&mut file, "lock_after", Some(minutes as i64));
        }
        if self.shell_marks != before.shell_marks {
            set(&mut file, "shell_marks", Some(self.shell_marks));
        }
        if self.ssh_agent != before.ssh_agent {
            if let Some(agent) = &self.ssh_agent
                && !crate::inventory::is_agent(agent)
            {
                return Err(SettingsError::Invalid(format!(
                    "ssh_agent: {agent:?} is neither none nor the absolute path of a socket"
                )));
            }
            // Empty says no setting: the key leaves the file.
            let agent = self.ssh_agent.as_deref().filter(|agent| !agent.is_empty());
            set(&mut file, "ssh_agent", agent);
        }
        if self.font != before.font {
            if let Some(font) = &self.font
                && !crate::fonts::is_font_name(font)
            {
                return Err(SettingsError::Invalid(format!(
                    "font: {font:?} is not the name of a font"
                )));
            }
            set(&mut file, "font", self.font.as_deref().map(str::trim));
        }
        if self.font_size != before.font_size {
            let size = self
                .font_size
                .map(|size| i64::from(size.clamp(SMALLEST_FONT_SIZE, LARGEST_FONT_SIZE)));
            set(&mut file, "font_size", size);
        }
        if self.highlight != before.highlight {
            set_highlight(&mut file, &self.highlight);
        }
        Ok(file.to_string())
    }

    /// Writes these settings in the file at `path`, keeping its comments.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let unreadable = |error: io::Error| SettingsError::Unreadable(error.to_string());
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(unreadable(error)),
        };
        let new = self.rewritten(&text)?;
        crate::files::rewrite(path, new.as_bytes()).map_err(unreadable)
    }
}

/// Gives a key its value, or takes it out; the comments around it stay.
fn set<V: Into<toml_edit::Value>>(file: &mut DocumentMut, key: &str, new: Option<V>) {
    let Some(new) = new else {
        remove(file, key);
        return;
    };
    let mut item = value(new);
    if let (Some(old), Some(new)) = (file.get(key).and_then(Item::as_value), item.as_value_mut()) {
        *new.decor_mut() = old.decor().clone();
    }
    file[key] = item;
}

/// Takes a key out; what was written above it goes to what follows.
fn remove(file: &mut DocumentMut, key: &str) {
    let above = file
        .key(key)
        .and_then(|key| key.leaf_decor().prefix())
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default()
        .to_owned();
    let following = file
        .iter()
        .skip_while(|(name, _)| *name != key)
        .skip(1)
        .find(|(_, item)| item.is_value())
        .map(|(name, _)| name.to_owned());
    file.remove(key);
    if !above.contains('#') {
        return;
    }
    let text = |raw: Option<&toml_edit::RawString>| {
        raw.and_then(|raw| raw.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    match following {
        Some(next) => {
            if let Some(mut next) = file.key_mut(&next) {
                let own = text(next.leaf_decor().prefix());
                next.leaf_decor_mut().set_prefix(above + &own);
            }
        }
        None => {
            let own = text(Some(file.trailing()));
            file.set_trailing(above + &own);
        }
    }
}

/// Writes the highlighted words, keeping the entry of each word already there.
fn set_highlight(file: &mut DocumentMut, patterns: &[Pattern]) {
    if patterns.is_empty() {
        remove(file, "highlight");
        return;
    }
    let mut old: Vec<Table> = file
        .get("highlight")
        .and_then(Item::as_array_of_tables)
        .map(|tables| tables.iter().cloned().collect())
        .unwrap_or_default();
    let mut tables = ArrayOfTables::new();
    for pattern in patterns {
        let known = old.iter().position(|table| {
            table.get("text").and_then(Item::as_str) == Some(pattern.text.as_str())
        });
        let mut table = known.map(|rank| old.remove(rank)).unwrap_or_default();
        if table.get("text").is_none() {
            table["text"] = value(pattern.text.as_str());
        }
        if table.get("colour").and_then(Item::as_str) != Some(pattern.colour.name()) {
            table["colour"] = value(pattern.colour.name());
        }
        tables.push(table);
    }
    file.insert("highlight", Item::ArrayOfTables(tables));
}
