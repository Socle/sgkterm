// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a configuration file says of each server it names, for the inventory to
//! take a copy of.

use std::path::{Path, PathBuf};

use super::{Settings, SshConfig};
use crate::{
    inventory::MethodGroup,
    settings::TicketDelegation,
    ssh::{
        Method,
        config::Proxy,
        route::{local_path, ordered_groups, substitute},
    },
};

/// A server a configuration file names.
pub(crate) struct ImportedHost {
    pub name: String,
    /// The line its first block starts at.
    pub line: usize,
    /// What can be taken of it, or why nothing can.
    pub outcome: Result<Copied, HostRefusal>,
}

/// Why a server of a file is not taken.
pub(crate) enum HostRefusal {
    /// It is reached through a command.
    ProxyCommand,
    /// Its name serves Git and opens no shell.
    ForGit,
    /// An option cannot be read.
    Unreadable {
        file: PathBuf,
        line: usize,
        option: String,
    },
}

/// The options of a server the inventory can hold; only what the file says.
pub(crate) struct Copied {
    pub address: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub key_file: Option<String>,
    /// Empty to go directly.
    pub jumps: Option<Vec<String>>,
    pub methods: Option<Vec<MethodGroup>>,
    pub delegation: Option<TicketDelegation>,
    pub forward_agent: Option<bool>,
    /// The options that apply to it and are not taken, as the file spells them.
    pub ignored: Vec<String>,
}

impl SshConfig {
    /// The files the configuration was read from, in the order they were.
    pub(crate) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Whether the file has conditional blocks, which are not read.
    pub(crate) fn has_match_blocks(&self) -> bool {
        fn within(items: &[super::Item]) -> bool {
            items.iter().any(|item| match item {
                super::Item::Match => true,
                super::Item::Include(items) => within(items),
                super::Item::Host { .. } | super::Item::Option { .. } => false,
            })
        }
        within(&self.items)
    }

    /// Every server the file names, with what can be taken of it. `home` is the
    /// folder `~` stands for.
    pub(crate) fn imported(&self, home: &Path) -> Vec<ImportedHost> {
        self.blocks()
            .into_iter()
            .map(|(name, line)| {
                let outcome = self.copied(&name, home);
                ImportedHost {
                    name,
                    line,
                    outcome,
                }
            })
            .collect()
    }

    fn copied(&self, name: &str, home: &Path) -> Result<Copied, HostRefusal> {
        if self.is_for_git(name) {
            return Err(HostRefusal::ForGit);
        }
        let settings = self.resolve(name);
        let unreadable = |origin: super::Origin| HostRefusal::Unreadable {
            file: origin.file,
            line: origin.line,
            option: origin.option,
        };
        if let Some(origin) = settings.invalid.clone() {
            return Err(unreadable(origin));
        }
        let address = match &settings.host_name {
            Some(raw) => substitute(raw, |token| (token == 'h').then(|| name.to_owned()))
                .map_err(|_| unreadable(raw.origin.clone()))?,
            None => name.to_owned(),
        };
        let jumps = match &settings.proxy {
            None => None,
            Some(Proxy::Direct) => Some(Vec::new()),
            Some(Proxy::Command) => return Err(HostRefusal::ProxyCommand),
            Some(Proxy::Jump(raw)) => Some(
                raw.text
                    .split(',')
                    .map(|jump| jump.trim().to_owned())
                    .collect(),
            ),
        };
        let mut ignored: Vec<String> = settings
            .ignored
            .iter()
            .filter(|option| *option != "Match")
            .cloned()
            .collect();
        ignored.extend(not_taken(&settings).map(str::to_owned));

        let files = settings.identity_files.as_deref().unwrap_or_default();
        let key_file = files.first().and_then(|raw| {
            let port = settings.port.unwrap_or(22).to_string();
            let expanded = substitute(raw, |token| match token {
                'h' => Some(address.clone()),
                'n' => Some(name.to_owned()),
                'p' => Some(port.clone()),
                // Without an account in the file, it is not known yet.
                'r' => settings.user.clone(),
                'd' => Some(home.display().to_string()),
                _ => None,
            });
            expanded
                .ok()
                .map(|path| local_path(&path, home).display().to_string())
        });
        if files.len() > 1 || (key_file.is_none() && !files.is_empty()) {
            ignored.push("IdentityFile".to_owned());
        }

        let cut =
            [settings.kerberos, settings.public_key, settings.password].contains(&Some(false));
        let methods = (settings.preferred.is_some() || cut)
            .then(|| {
                let usual = || Method::USUAL.to_vec();
                let mut methods = settings.preferred.clone().unwrap_or_else(usual);
                crate::ssh::route::allowed(&mut methods, &settings);
                ordered_groups(&methods)
            })
            .filter(|groups| !groups.is_empty());
        if methods.is_none() && settings.preferred.is_some() {
            ignored.push("PreferredAuthentications".to_owned());
        }
        let delegation = match settings.delegate {
            Some(false) => Some(TicketDelegation::Never),
            // The inventory never gives the ticket to any server.
            Some(true) => {
                ignored.push("GSSAPIDelegateCredentials".to_owned());
                None
            }
            None => None,
        };
        Ok(Copied {
            address,
            user: settings.user,
            port: settings.port,
            key_file,
            jumps,
            methods,
            delegation,
            forward_agent: settings.forward_agent,
            ignored,
        })
    }
}

/// The options a session applies that the inventory does not hold.
fn not_taken(settings: &Settings) -> impl Iterator<Item = &'static str> {
    [
        (settings.identity_agent.is_some(), "IdentityAgent"),
        (settings.identities_only.is_some(), "IdentitiesOnly"),
        (settings.user_known_hosts.is_some(), "UserKnownHostsFile"),
        (
            settings.global_known_hosts.is_some(),
            "GlobalKnownHostsFile",
        ),
        (settings.host_key_alias.is_some(), "HostKeyAlias"),
        (settings.connect_timeout.is_some(), "ConnectTimeout"),
        (settings.alive_interval.is_some(), "ServerAliveInterval"),
        (settings.alive_count.is_some(), "ServerAliveCountMax"),
    ]
    .into_iter()
    .filter_map(|(set, name)| set.then_some(name))
}
