// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lists the user walks through: what the vault keeps, and their keys.

use std::collections::BTreeMap;

use crate::{
    arrangement::Shape,
    i18n::{Language, Text},
    inventory::SudoScope,
    key_files::KeyInfo,
    origin::Origin,
    ssh::printable,
    vault::SecretId,
    workspaces::Workspace,
};

/// One line of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What it is.
    pub title: String,
    /// What is known of it.
    pub detail: String,
    /// The kind it is listed under, in the vault.
    pub group: Option<VaultGroup>,
}

/// The kinds the vault lists its secrets by, from the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VaultGroup {
    /// Identities of folders.
    Folders,
    /// Identities of servers.
    Servers,
    /// Identities of their own.
    Identities,
    /// Passwords of `sudo`.
    Sudo,
    /// Passphrases of private keys.
    Keys,
    /// Passwords of Kerberos accounts.
    Kerberos,
}

impl VaultGroup {
    /// Where its heading stands: identities of every kind share one.
    fn order(self) -> u8 {
        match self {
            Self::Folders | Self::Servers | Self::Identities => 0,
            Self::Sudo => 1,
            Self::Keys => 2,
            Self::Kerberos => 3,
        }
    }

    /// Its heading.
    pub fn text(self) -> Text {
        match self {
            // Folders, servers and named identities are all identities.
            Self::Folders | Self::Servers | Self::Identities => Text::IdentitiesButton,
            Self::Sudo => Text::SudoKind,
            Self::Keys => Text::PassphraseKind,
            Self::Kerberos => Text::KerberosKind,
        }
    }
}

/// A list with one row selected.
#[derive(Debug, Clone, Default)]
pub struct Panel {
    /// The rows, from the top.
    pub rows: Vec<Row>,
    selected: usize,
    /// Whether the removal of the selected row waits to be confirmed.
    armed: bool,
}

impl Panel {
    /// A list on its first row.
    pub fn new(rows: Vec<Row>) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }

    /// Rank of the selected row, if there is any row.
    pub fn selected(&self) -> Option<usize> {
        (!self.rows.is_empty()).then_some(self.selected)
    }

    /// Selects a row; a rank without a row changes nothing.
    pub fn select(&mut self, rank: usize) {
        if rank < self.rows.len() {
            self.selected = rank;
            self.armed = false;
        }
    }

    /// Selects the following row, the first after the last.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Selects the preceding row, the last before the first.
    pub fn previous(&mut self) {
        self.step(self.rows.len().saturating_sub(1));
    }

    fn step(&mut self, forward: usize) {
        if !self.rows.is_empty() {
            self.select((self.selected + forward) % self.rows.len());
        }
    }

    /// Whether the next request removes the selected row.
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Asks to remove the selected row: the first request arms, the second gives
    /// its rank.
    pub fn request_removal(&mut self) -> Option<usize> {
        let selected = self.selected()?;
        self.armed = !self.armed;
        (!self.armed).then_some(selected)
    }

    /// Gives up a removal.
    pub fn withdraw(&mut self) {
        self.armed = false;
    }

    /// Shows other rows, keeping the selection as close as possible.
    pub fn replace(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        self.armed = false;
    }
}

/// What the vault keeps, by kind then by name, only what has every word of
/// `query`: each secret with its row. `named` says which folder or server a
/// place of the inventory is.
pub fn vault_list(
    language: Language,
    entries: &[SecretId],
    named: impl Fn(&str) -> Option<String>,
    scopes: &BTreeMap<String, SudoScope>,
    query: &str,
) -> (Vec<SecretId>, Vec<Row>) {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut listed: Vec<(SecretId, Row)> = entries
        .iter()
        .map(|entry| {
            let mut row = vault_row(entry, &named);
            if let SecretId::Sudo(user) = entry {
                let server = |id: &crate::inventory::ServerId| {
                    named(&crate::inventory::server_place(id)).unwrap_or_default()
                };
                row.detail = printable(&language.sudo_scope(scopes.get(user), &server));
            }
            (entry.clone(), row)
        })
        .filter(|(_, row)| {
            let heading = row.group.map_or("", |group| language.text(group.text()));
            let said = format!("{} {} {heading}", row.title, row.detail).to_lowercase();
            words.iter().all(|word| said.contains(word))
        })
        .collect();
    // Identities of every kind stand together, by name.
    listed.sort_by_cached_key(|(_, row)| {
        (row.group.map(VaultGroup::order), row.title.to_lowercase())
    });
    listed.into_iter().unzip()
}

/// What a secret is for, and under it the account.
pub(crate) fn vault_row(entry: &SecretId, named: &impl Fn(&str) -> Option<String>) -> Row {
    let (group, title, detail) = match entry {
        SecretId::Inventory { place, account } => {
            let group = if place.starts_with("folder:") {
                VaultGroup::Folders
            } else if place.starts_with("identity:") {
                VaultGroup::Identities
            } else {
                VaultGroup::Servers
            };
            let name = named(place).unwrap_or_else(|| place.clone());
            (group, name, account.clone())
        }
        // An account name may hold an @, a server cannot.
        SecretId::Password(login) => {
            let (account, server) = login.rsplit_once('@').unwrap_or(("", login));
            (VaultGroup::Servers, server.to_owned(), account.to_owned())
        }
        SecretId::Sudo(user) => (VaultGroup::Sudo, user.clone(), String::new()),
        SecretId::Passphrase(file) => {
            let name = file.file_name().unwrap_or(file.as_os_str());
            let name = name.to_string_lossy().into_owned();
            (VaultGroup::Keys, name, file.display().to_string())
        }
        SecretId::Kerberos(principal) => (VaultGroup::Kerberos, principal.clone(), String::new()),
    };
    Row {
        title: printable(&title),
        detail: printable(&detail),
        group: Some(group),
    }
}

/// The rows of the workspaces: their names, and what each opens.
pub fn workspace_rows(language: Language, workspaces: &[Workspace]) -> Vec<Row> {
    workspaces
        .iter()
        .map(|workspace| {
            let mut opened = Vec::new();
            for tab in &workspace.tabs {
                names(language, tab, &mut opened);
            }
            Row {
                title: printable(&workspace.name),
                detail: printable(&language.opens_panes(&opened)),
                group: None,
            }
        })
        .collect()
}

/// What the panes of a shape open, in order.
fn names(language: Language, shape: &Shape<Origin>, found: &mut Vec<String>) {
    match shape {
        Shape::Pane(Origin::Local) => found.push(language.text(Text::LocalTerminal).to_owned()),
        Shape::Pane(Origin::Remote { typed, .. }) => found.push(typed.server.clone()),
        Shape::Division(_, parts) => {
            for (_, part) in parts {
                names(language, part, found);
            }
        }
    }
}

/// The rows of the keys of the user.
pub fn key_rows(language: Language, keys: &[KeyInfo]) -> Vec<Row> {
    keys.iter()
        .map(|key| {
            let name = key.file.file_name().unwrap_or_default().to_string_lossy();
            let protection = language.text(if key.encrypted {
                Text::Protected
            } else {
                Text::Unprotected
            });
            let traits: Vec<&str> = [key.algorithm.as_str(), &key.comment, protection]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect();
            Row {
                title: printable(&name),
                detail: format!("{}\n{}", traits.join(" · "), key.fingerprint),
                group: None,
            }
        })
        .collect()
}
