// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the forms of a server and of a folder ask one entry a line, and the
//! password they keep.

use super::{
    Dialog, Inheritance, Target,
    forms::{Form, Key},
};
use crate::{
    i18n::{Language, Text},
    inventory::variables,
    vault::SecretId,
};

/// A list asked one entry a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowList {
    /// The variables of the sessions: a name and a value a line.
    Variables,
    /// The commands typed on opening.
    Commands,
}

impl RowList {
    /// The rank of the box that takes nothing, not even from above.
    pub(super) fn toggle(self) -> usize {
        match self {
            Self::Variables => 0,
            Self::Commands => 1,
        }
    }

    fn first_key(self) -> Key {
        match self {
            Self::Variables => Key::EnvName,
            Self::Commands => Key::Script,
        }
    }

    /// What it is called.
    pub fn text(self) -> Text {
        match self {
            Self::Variables => Text::EnvLabel,
            Self::Commands => Text::ScriptLabel,
        }
    }

    /// What its button that adds a line says.
    pub fn add_text(self) -> Text {
        match self {
            Self::Variables => Text::AddVariable,
            Self::Commands => Text::AddCommand,
        }
    }
}

impl Dialog {
    /// The list whose line starts at this field.
    pub fn row_list(&self, field: usize) -> Option<RowList> {
        match self.fields.get(field)?.key? {
            Key::EnvName => Some(RowList::Variables),
            Key::Script => Some(RowList::Commands),
            _ => None,
        }
    }

    /// Whether the field is the value that goes with the name before it.
    pub fn row_value(&self, field: usize) -> bool {
        self.fields.get(field).and_then(|f| f.key) == Some(Key::EnvValue)
    }

    /// The fields that start the lines of a list, from the top.
    pub fn rows(&self, list: RowList) -> Vec<usize> {
        (0..self.fields.len())
            .filter(|&field| self.row_list(field) == Some(list))
            .collect()
    }

    /// Whether nothing is to be taken, not even from above.
    pub fn takes_none(&self, list: RowList) -> bool {
        self.toggles.get(list.toggle()).is_some_and(|t| t.on)
    }

    /// What the folders above give a list, when it is taken.
    pub fn given_above(&self, list: RowList) -> Option<&Inheritance> {
        let given = self.above[list.toggle()].as_ref();
        given.filter(|_| !self.takes_none(list))
    }

    /// Whether the list says something here.
    pub(super) fn list_is_own(&self, list: RowList) -> bool {
        self.takes_none(list)
            || self.rows(list).into_iter().any(|row| {
                let held = |rank: usize| {
                    let field = self.fields.get(rank);
                    field.is_some_and(|f| !f.input.text().trim().is_empty())
                };
                held(row) || (list == RowList::Variables && held(row + 1))
            })
    }

    /// Adds a line to a list, holding what is given.
    pub(super) fn push_row(&mut self, list: RowList, first: &str, second: &str) {
        let language = self.language.unwrap_or(Language::English);
        let mut push = |key, label: Text, text: &str| {
            let mut field = super::Field::plain(language.text(label).to_owned());
            field.key = Some(key);
            field.input.preset(text);
            self.fields.push(field);
        };
        match list {
            RowList::Variables => {
                push(Key::EnvName, Text::VariableName, first);
                push(Key::EnvValue, Text::VariableValue, second);
            }
            RowList::Commands => push(list.first_key(), Text::ScriptLabel, first),
        }
    }

    /// Adds an empty line, which takes the keyboard.
    pub fn add_row(&mut self, list: RowList) {
        let at = self.fields.len();
        self.push_row(list, "", "");
        self.error = None;
        self.focus(Target::Field(at));
    }

    /// Takes off the line that starts at this field.
    pub fn remove_row(&mut self, field: usize) {
        let Some(list) = self.row_list(field) else {
            return;
        };
        let count = match list {
            RowList::Variables => 2,
            RowList::Commands => 1,
        };
        self.fields
            .drain(field..(field + count).min(self.fields.len()));
        self.error = None;
        self.focus(Target::AddRow(list));
    }

    /// The commands as they are recorded: one a line, an empty text to take
    /// none, nothing to add none.
    pub(super) fn typed_commands(&self) -> Option<String> {
        if self.takes_none(RowList::Commands) {
            return Some(String::new());
        }
        let lines: Vec<&str> = self
            .rows(RowList::Commands)
            .into_iter()
            .map(|row| self.fields[row].input.text().trim())
            .filter(|line| !line.is_empty())
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The variables as they are recorded, or `Err` when a line cannot be.
    pub(super) fn typed_variables(&self) -> Result<Option<String>, ()> {
        if self.takes_none(RowList::Variables) {
            return Ok(Some(String::new()));
        }
        let mut written = Vec::new();
        for row in self.rows(RowList::Variables) {
            let name = self.fields[row].input.text().trim();
            let value = self
                .fields
                .get(row + 1)
                .map_or("", |f| f.input.text().trim());
            if name.is_empty() && value.is_empty() {
                continue;
            }
            let one = format!("{name}={value}");
            let read = variables(&one).filter(|read| read.len() == 1);
            if name.contains('=') || read.is_none_or(|read| read[0].0 != name) {
                return Err(());
            }
            written.push(one);
        }
        Ok((!written.is_empty()).then(|| written.join("; ")))
    }

    /// Whether the form can keep a password.
    pub fn keeps_passwords(&self) -> bool {
        self.fields.iter().any(|f| f.key == Some(Key::Secret))
    }

    /// The account a password typed would be for: the one the form connects
    /// with, set here or inherited.
    pub fn account_here(&self) -> Option<String> {
        let field = self.fields.iter().find(|f| f.key == Some(Key::User))?;
        let typed = Some(field.input.text().trim()).filter(|text| !text.is_empty());
        typed
            .or_else(|| field.inherited.as_ref().map(|held| held.value.as_str()))
            .filter(|user| {
                !user.contains(|c: char| c == '@' || c.is_whitespace() || c.is_control())
            })
            .map(str::to_owned)
    }

    /// Tells the form what the open vault holds.
    pub fn set_kept(&mut self, entries: Vec<SecretId>) {
        self.kept = Some(entries);
        self.vault_closed = false;
    }

    /// Tells the form the vault is closed, with what was last noted of it, if
    /// anything can be said.
    pub fn set_noted(&mut self, noted: Option<Vec<SecretId>>) {
        self.kept = noted;
        self.vault_closed = true;
    }

    /// The accounts that have a password for what the form edits.
    fn kept_accounts(&self) -> Vec<&str> {
        let (Some(place), Some(kept)) = (&self.kept_place, &self.kept) else {
            return Vec::new();
        };
        let accounts = kept.iter().filter_map(|id| match id {
            SecretId::Inventory {
                place: held,
                account,
            } if held == place => Some(account.as_str()),
            _ => None,
        });
        accounts.collect()
    }

    /// Whether opening the vault would say more of the password kept.
    pub fn offers_vault(&self) -> bool {
        self.kept_place.is_some() && self.vault_closed
    }

    /// The password the vault holds for what the form edits and the account
    /// named.
    pub fn kept_here(&self) -> Option<SecretId> {
        // An identity keeps its password under no account.
        let account = match self.form {
            Some(super::forms::Form::Identity { .. }) => Some(String::new()),
            _ => self.account_here(),
        };
        let id = SecretId::Inventory {
            place: self.kept_place.clone()?,
            account: account?,
        };
        self.kept.as_ref()?.contains(&id).then_some(id)
    }

    /// The passwords kept for what the form edits, whatever the account: each
    /// can be erased, once the vault is open.
    pub fn erasable(&self) -> Vec<SecretId> {
        let place = self.kept_place.clone().unwrap_or_default();
        self.kept_accounts()
            .into_iter()
            .map(|account| SecretId::Inventory {
                place: place.clone(),
                account: account.to_owned(),
            })
            .collect()
    }

    /// Asks for a kept password to be erased on saving, or takes that back.
    pub fn toggle_erase(&mut self, id: &SecretId) {
        match self.erasing.iter().position(|held| held == id) {
            Some(at) => {
                self.erasing.remove(at);
            }
            None => self.erasing.push(id.clone()),
        }
        self.error = None;
    }

    /// Whether this password is to be erased on saving.
    pub fn will_erase(&self, id: &SecretId) -> bool {
        self.erasing.contains(id)
    }

    /// Whether saving writes into the vault, which must then be open.
    pub fn writes_vault(&self) -> bool {
        self.holds_password() || self.holds_pending_password() || !self.erasing.is_empty()
    }

    /// Whether the form has a password: typed here, or kept and staying.
    pub(super) fn has_password(&self) -> bool {
        self.holds_password() || self.erasable().iter().any(|id| !self.will_erase(id))
    }

    /// What there is to say of the password already kept.
    pub fn kept_note(&self, language: Language) -> Option<String> {
        self.kept_place.as_ref()?;
        // An identity says it in its own field, once the vault is open.
        if matches!(self.form, Some(super::forms::Form::Identity { .. })) {
            return (self.kept.is_none() || self.vault_closed)
                .then(|| language.text(Text::KeptUnknown).to_owned());
        }
        if self.kept.is_none() {
            return Some(language.text(Text::KeptUnknown).to_owned());
        }
        let accounts = self.kept_accounts().join(", ");
        let said = match self.account_here() {
            Some(account) if self.kept_here().is_some() => language.kept_for(&account),
            _ if !accounts.is_empty() => language.kept_for(&accounts),
            Some(account) => language.none_kept_for(&account),
            None => return None,
        };
        let said = if self.vault_closed {
            format!("{said} {}", language.text(Text::AsLastOpened))
        } else {
            said
        };
        let said = match self.never_sent() {
            Some(user) => format!("{said} {}", language.connects_as(&user)),
            None => said,
        };
        Some(if self.erasing.is_empty() {
            said
        } else {
            format!("{said} {}", language.text(Text::ErasedOnSave))
        })
    }

    /// The account a server connects with, when the password named is for
    /// another and would never be sent to it. A folder says nothing of it: its
    /// servers may each connect as someone else.
    fn never_sent(&self) -> Option<String> {
        if !matches!(self.form, Some(Form::Server { .. })) {
            return None;
        }
        let user = self.account_here()?;
        let other = !self.kept_accounts().is_empty() && self.kept_here().is_none();
        other.then_some(user)
    }
}
