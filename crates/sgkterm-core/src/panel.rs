// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lists the user walks through: what the vault keeps, and their keys.

use crate::inventory::Catalog;
use crate::{
    arrangement::Shape,
    i18n::{Language, Text},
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

/// The rows of what the vault keeps.
pub fn vault_rows(language: Language, entries: &[SecretId]) -> Vec<Row> {
    entries
        .iter()
        .map(|entry| {
            let (title, kind) = match entry {
                SecretId::Password(account) => (printable(account), Text::PasswordKind),
                SecretId::Passphrase(file) => {
                    (printable(&file.display().to_string()), Text::PassphraseKind)
                }
                SecretId::Kerberos(principal) => (printable(principal), Text::KerberosKind),
                SecretId::Sudo(user) => (printable(user), Text::SudoKind),
                SecretId::Inventory { account, .. } => (printable(account), Text::SharedKind),
            };
            Row {
                title,
                detail: language.text(kind).to_owned(),
            }
        })
        .collect()
}

/// Says which folder or server each password of the inventory is for.
pub fn name_places(rows: &mut [Row], entries: &[SecretId], catalog: &Catalog) {
    for (row, entry) in rows.iter_mut().zip(entries) {
        if let SecretId::Inventory { place, .. } = entry {
            let name = catalog.place_name(place);
            let name = name.as_deref().unwrap_or(place);
            row.detail = format!("{}: {}", row.detail, printable(name));
        }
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
            }
        })
        .collect()
}
