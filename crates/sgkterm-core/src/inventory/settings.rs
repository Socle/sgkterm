// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a server, or a folder for its content, says of how to open it.

use serde::{Deserialize, Serialize};

use super::{OrganisationError, organisation};
use crate::{recording::Record, settings::TicketDelegation};

/// A folder of the inventory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FolderId(pub u64);

impl FolderId {
    /// What holds the folders and servers that are in no folder. It carries no
    /// settings.
    pub const ROOT: Self = Self(0);
    /// Where discovered servers arrive: always there, never renamed.
    pub const UNSORTED: Self = Self(1);
}

/// A server of the inventory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServerId {
    /// A server the user added.
    Manual(u64),
    /// A discovered server, by its full name.
    Discovered(String),
}

/// A way of signing in, as the user orders them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MethodGroup {
    /// The Kerberos ticket.
    Kerberos,
    /// The keys of the agent and of files.
    Keys,
    /// A password, or the questions of the server.
    Password,
}

/// The colour warning of what a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlertColour {
    /// No colour, even where a folder above gives one.
    Off,
    /// Red.
    Red,
    /// Orange.
    Orange,
    /// Yellow.
    Yellow,
    /// Green.
    Green,
    /// Blue.
    Blue,
    /// Violet.
    Violet,
}

/// A server crossed to reach another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Jump {
    /// Written `[account@]name[:port]`, as typed.
    Written(String),
    /// A server of the inventory, which is followed when it is renamed or moved.
    Server {
        /// The server.
        server: ServerId,
        /// The account to cross it with, instead of its own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
        /// The port, instead of its own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
    },
}

/// Settings of a server or of a folder. What is absent is inherited from the
/// folders above.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSettings {
    /// The account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The jump hosts, in the order they are crossed; empty to go directly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jumps: Option<Vec<Jump>>,
    /// A private key file offered first; empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
    /// The ways of signing in, in order; those left out are not tried.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub methods: Option<Vec<MethodGroup>>,
    /// Whether the server receives the Kerberos ticket.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<TicketDelegation>,
    /// The alert colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<AlertColour>,
    /// Whether the server asks for a confirmation before it takes part in a
    /// synchronized input.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    /// Whether the server may use the keys of the SSH agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward_agent: Option<bool>,
    /// Whether a session reads the summary of the machine once connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<bool>,
    /// Lines typed in the shell once it is open, one command each. The lines of a server and of
    /// the folders above it follow one another, the top one first; an empty
    /// line cuts those above.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Variables a session asks the server to set, written
    /// `NAME=value; OTHER=value`; empty to take none from above.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// Whether the kept password is offered at the prompts of `sudo` and `su`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_passwords: Option<bool>,
    /// Whether a session joins a `tmux` session of the server, kept there when
    /// the connection is lost.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume: Option<bool>,
    /// What a session of the server records of its output, in a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
    /// The proxy a session reaches the server through, written
    /// `socks5://[account@]host[:port]` or `http://[account@]host[:port]`; empty
    /// cuts the one of a folder above. Its password is in the vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// The name of the identity opened by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// The SSH agent a session uses, and lends when it may: the path of its
    /// socket, absolute or under `~/`, or `none` for no agent; empty to take
    /// none from above and leave it to the SSH configuration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The list of identities a place once offered; any identity may be chosen
    /// now.
    #[doc(hidden)]
    #[serde(rename = "identities", skip_serializing)]
    pub offered: super::identity::Dropped,
}

impl ServerSettings {
    /// Whether nothing is set.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// These settings, completed with those of `under` where they set nothing.
    pub(super) fn over(self, under: &Self) -> Self {
        Self {
            user: self.user.or_else(|| under.user.clone()),
            port: self.port.or(under.port),
            jumps: self.jumps.or_else(|| under.jumps.clone()),
            key_file: self.key_file.or_else(|| under.key_file.clone()),
            methods: self.methods.or_else(|| under.methods.clone()),
            delegation: self.delegation.or(under.delegation),
            colour: self.colour.or(under.colour),
            sensitive: self.sensitive.or(under.sensitive),
            forward_agent: self.forward_agent.or(under.forward_agent),
            summary: self.summary.or(under.summary),
            script: self.script.or_else(|| under.script.clone()),
            env: self.env.or_else(|| under.env.clone()),
            fill_passwords: self.fill_passwords.or(under.fill_passwords),
            resume: self.resume.or(under.resume),
            record: self.record.or(under.record),
            proxy: self.proxy.or_else(|| under.proxy.clone()),
            identity: self.identity.or_else(|| under.identity.clone()),
            agent: self.agent.or_else(|| under.agent.clone()),
            offered: super::identity::Dropped,
        }
    }

    /// Refuses what a connection could not apply.
    pub(super) fn validate(&self) -> Result<(), OrganisationError> {
        if let Some(user) = &self.user
            && !organisation::is_account(user)
        {
            return Err(OrganisationError::BadAccount(user.clone()));
        }
        if self.port == Some(0) {
            return Err(OrganisationError::BadPort);
        }
        for jump in self.jumps.iter().flatten() {
            match jump {
                Jump::Written(text) if !organisation::is_destination(text) => {
                    return Err(OrganisationError::BadJump(text.clone()));
                }
                Jump::Written(_) => {}
                Jump::Server { user, port, .. } => {
                    if let Some(user) = user
                        && !organisation::is_account(user)
                    {
                        return Err(OrganisationError::BadAccount(user.clone()));
                    }
                    if *port == Some(0) {
                        return Err(OrganisationError::BadPort);
                    }
                }
            }
        }
        if let Some(name) = &self.identity
            && !organisation::is_identity_name(name)
        {
            return Err(OrganisationError::BadName(name.clone()));
        }
        if let Some(agent) = &self.agent
            && !is_agent(agent)
        {
            return Err(OrganisationError::BadAgent(agent.clone()));
        }
        if let Some(file) = &self.key_file
            && file.chars().any(char::is_control)
        {
            return Err(OrganisationError::BadKeyFile);
        }
        if let Some(script) = &self.script
            && script.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(OrganisationError::BadScript);
        }
        if let Some(line) = &self.env
            && variables(line).is_none()
        {
            return Err(OrganisationError::BadVariables);
        }
        if let Some(proxy) = &self.proxy
            && !proxy.is_empty()
            && let Err(why) = proxy.parse::<crate::ssh::ProxySpec>()
        {
            return Err(OrganisationError::BadProxy(why.to_string()));
        }
        if let Some(methods) = &self.methods {
            let twice = |(rank, method)| methods[..rank].contains(method);
            if methods.is_empty() || methods.iter().enumerate().any(twice) {
                return Err(OrganisationError::NoMethod);
            }
        }
        Ok(())
    }
}

/// Whether `text` says an agent: nothing, `none`, or the absolute path of a
/// socket, written from the home folder if it starts with `~/`.
pub(crate) fn is_agent(text: &str) -> bool {
    if text.is_empty() || text == "none" {
        return true;
    }
    let path = text.strip_prefix("~/").unwrap_or(text);
    !path.is_empty()
        && !path.chars().any(char::is_control)
        && (text.starts_with('/') || text.starts_with("~/"))
}

/// The variables of a line `NAME=value; OTHER=value`, none for an empty line;
/// nothing when it cannot be read.
pub(crate) fn variables(line: &str) -> Option<Vec<(String, String)>> {
    if line.chars().any(char::is_control) {
        return None;
    }
    line.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part.split_once('=')?;
            let name = name.trim_end();
            let mut letters = name.chars();
            let first = letters.next()?;
            let right = (first.is_ascii_alphabetic() || first == '_')
                && letters.all(|c| c.is_ascii_alphanumeric() || c == '_');
            right.then(|| (name.to_owned(), value.trim_start().to_owned()))
        })
        .collect()
}
