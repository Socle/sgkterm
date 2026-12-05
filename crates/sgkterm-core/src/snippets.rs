// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snippets: commands kept to be used again, with variables, inserted or
//! executed in a terminal.

use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    files,
    input::{Key, KeyPress, Modifiers},
    inventory::{LoadError, is_tag},
    ssh::printable,
    sync::Typed,
    text_area::{accepted, unbroken},
};

/// The version of the file.
const VERSION: u32 = 1;
/// A larger file is something else.
const LARGEST: u64 = 4 * 1024 * 1024;
/// A longer text is not a command.
const LONGEST: usize = 64 * 1024;

/// A command kept to be used again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snippet {
    /// What designates it, whatever its name.
    pub id: u64,
    /// Its name, unique in its folder.
    pub name: String,
    /// The folders holding it, separated by `/`; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Its tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Its text, whose lines are broken by line feeds.
    pub text: String,
}

/// A snippet to be added or saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewSnippet {
    /// Its name.
    pub name: String,
    /// The folders holding it.
    pub folder: String,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its text.
    pub text: String,
}

/// Why a snippet was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetError {
    /// This name cannot be used.
    BadName,
    /// Another snippet of the folder bears it.
    NameTaken,
    /// The folder is not written `a/b`.
    BadFolder,
    /// A tag cannot be used.
    BadTag,
    /// There is nothing to send.
    NoText,
    /// The text holds characters that may not be sent, or is too long.
    BadText,
    /// The snippet is gone.
    Gone,
}

/// The snippets of the user, by folder then by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippets {
    next_id: u64,
    list: Vec<Snippet>,
}

impl Default for Snippets {
    fn default() -> Self {
        Self {
            next_id: 1,
            list: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default)]
    next_id: u64,
    #[serde(default, rename = "snippet")]
    snippets: Vec<Snippet>,
}

fn visible(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    (!trimmed.is_empty() && !trimmed.contains('/') && printable(trimmed) == trimmed)
        .then_some(trimmed)
}

/// A snippet as it is kept, once checked.
fn checked(new: &NewSnippet, id: u64) -> Result<Snippet, SnippetError> {
    let name = visible(&new.name).ok_or(SnippetError::BadName)?.to_owned();
    let folder = match new.folder.trim() {
        "" => String::new(),
        folder => folder
            .split('/')
            .map(visible)
            .collect::<Option<Vec<_>>>()
            .ok_or(SnippetError::BadFolder)?
            .join("/"),
    };
    let mut tags: Vec<String> = Vec::new();
    for tag in &new.tags {
        let tag = tag.trim();
        if !is_tag(tag) {
            return Err(SnippetError::BadTag);
        }
        if !tags
            .iter()
            .any(|kept| kept.to_lowercase() == tag.to_lowercase())
        {
            tags.push(tag.to_owned());
        }
    }
    tags.sort_by_key(|tag| tag.to_lowercase());
    let text = unbroken(&new.text);
    if text.trim().is_empty() {
        return Err(SnippetError::NoText);
    }
    if text.len() > LONGEST || !text.chars().all(accepted) {
        return Err(SnippetError::BadText);
    }
    Ok(Snippet {
        id,
        name,
        folder,
        tags,
        text,
    })
}

/// Where a snippet comes in the list.
fn order(snippet: &Snippet) -> (String, String) {
    (snippet.folder.to_lowercase(), snippet.name.to_lowercase())
}

impl Snippets {
    /// Reads the file; its absence gives no snippet. A file that cannot be read,
    /// or comes from a newer version, is an error: it must not be written over.
    pub fn load(file: &Path) -> Result<Self, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let damaged = |reason: &str| LoadError::Damaged(reason.to_owned());
        let mut content = String::new();
        match fs::File::open(file) {
            Ok(opened) => {
                let length = opened
                    .take(LARGEST + 1)
                    .read_to_string(&mut content)
                    .map_err(unreadable)?;
                if length as u64 > LARGEST {
                    return Err(damaged("the file is too large"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(unreadable(error)),
        }
        Self::parse(&content)
    }

    /// Reads snippets written in TOML.
    pub(crate) fn parse(content: &str) -> Result<Self, LoadError> {
        let damaged = |reason: &str| LoadError::Damaged(reason.to_owned());
        let wrong = |error: toml::de::Error| LoadError::Damaged(error.message().to_owned());
        // A newer file may hold what this version cannot even read.
        let table: toml::Table = toml::from_str(content).map_err(wrong)?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        if version.is_some_and(|version| version > i64::from(VERSION)) {
            return Err(LoadError::Newer);
        }
        let stored: Stored = toml::from_str(content).map_err(wrong)?;
        if stored.version != VERSION {
            return Err(damaged("unknown version"));
        }
        let mut snippets = Self {
            next_id: stored.next_id.max(1),
            list: Vec::new(),
        };
        for written in stored.snippets {
            let new = NewSnippet {
                name: written.name,
                folder: written.folder,
                tags: written.tags,
                text: written.text,
            };
            let snippet =
                checked(&new, written.id).map_err(|_| damaged("a snippet cannot be used"))?;
            if snippets.get(snippet.id).is_some() || snippets.taken(&snippet) {
                return Err(damaged("a snippet is given twice"));
            }
            snippets.next_id = snippets.next_id.max(snippet.id.saturating_add(1));
            snippets.insert(snippet);
        }
        Ok(snippets)
    }

    /// Writes the file, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        files::replace(file, self.written()?.as_bytes())
    }

    /// The snippets as their file holds them.
    pub(crate) fn written(&self) -> io::Result<String> {
        let stored = Stored {
            version: VERSION,
            next_id: self.next_id,
            snippets: self.list.clone(),
        };
        toml::to_string(&stored).map_err(io::Error::other)
    }

    /// The snippets, by folder then by name.
    pub fn all(&self) -> &[Snippet] {
        &self.list
    }

    /// The snippet an identifier designates.
    pub fn get(&self, id: u64) -> Option<&Snippet> {
        self.list.iter().find(|snippet| snippet.id == id)
    }

    /// Whether another snippet bears this name in this folder.
    fn taken(&self, snippet: &Snippet) -> bool {
        self.list
            .iter()
            .any(|other| other.id != snippet.id && order(other) == order(snippet))
    }

    fn insert(&mut self, snippet: Snippet) {
        let key = order(&snippet);
        let rank = self.list.partition_point(|other| order(other) < key);
        self.list.insert(rank, snippet);
    }

    /// Keeps a new snippet, and says what designates it.
    pub fn add(&mut self, new: NewSnippet) -> Result<u64, SnippetError> {
        let id = self.next_id;
        let snippet = checked(&new, id)?;
        if self.taken(&snippet) {
            return Err(SnippetError::NameTaken);
        }
        self.next_id = id.saturating_add(1);
        self.insert(snippet);
        Ok(id)
    }

    /// Saves a snippet anew.
    pub fn update(&mut self, id: u64, new: NewSnippet) -> Result<(), SnippetError> {
        let snippet = checked(&new, id)?;
        if self.get(id).is_none() {
            return Err(SnippetError::Gone);
        }
        if self.taken(&snippet) {
            return Err(SnippetError::NameTaken);
        }
        self.remove(id);
        self.insert(snippet);
        Ok(())
    }

    /// Removes a snippet.
    pub fn remove(&mut self, id: u64) -> Option<Snippet> {
        let rank = self.list.iter().position(|snippet| snippet.id == id)?;
        Some(self.list.remove(rank))
    }
}

/// A variable of a text: `{{name}}`, `{{name:default}}` or `{{name|secret}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// Its name: a letter or `_`, then letters, digits, `_` and `-`.
    pub name: String,
    /// What is proposed for it.
    pub default: Option<String>,
    /// Whether its value is typed hidden.
    pub secret: bool,
}

enum Piece<'a> {
    Text(&'a str),
    Variable(Variable),
}

/// What stands between two braces, when it names a variable. Anything else, such
/// as the templates of other tools, stays as written.
fn named(inner: &str) -> Option<Variable> {
    if inner.contains('\n') {
        return None;
    }
    let inner = inner.trim();
    let (name, default, secret) = match inner.strip_suffix("|secret") {
        Some(name) => (name, None, true),
        None => match inner.split_once(':') {
            Some((name, default)) => (name, Some(default.to_owned()), false),
            None => (inner, None, false),
        },
    };
    let name = name.trim();
    let mut characters = name.chars();
    let first = characters.next()?;
    let sound = (first.is_alphabetic() || first == '_')
        && characters.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
    sound.then(|| Variable {
        name: name.to_owned(),
        default,
        secret,
    })
}

/// The length of the variable a text starts with.
pub(crate) fn placeholder_length(text: &str) -> Option<usize> {
    let inner = text.strip_prefix("{{")?;
    let end = inner.find("}}")?;
    named(&inner[..end])?;
    Some(end + 4)
}

/// A text cut into what is written and its variables. `\{{` writes braces that
/// would otherwise be read.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    // Where the text not yet kept starts, and how far it was read.
    let (mut kept, mut read) = (0, 0);
    while let Some(found) = text[read..].find("{{") {
        let at = read + found;
        if text[..at].ends_with('\\') {
            pieces.push(Piece::Text(&text[kept..at - 1]));
            kept = at;
            read = at + 2;
            continue;
        }
        let variable = text[at + 2..]
            .find("}}")
            .and_then(|end| Some((named(&text[at + 2..at + 2 + end])?, at + end + 4)));
        match variable {
            Some((variable, after)) => {
                pieces.push(Piece::Text(&text[kept..at]));
                pieces.push(Piece::Variable(variable));
                (kept, read) = (after, after);
            }
            None => read = at + 1,
        }
    }
    pieces.push(Piece::Text(&text[kept..]));
    pieces
}

/// The variables of a text, in the order they first appear, each once: with the
/// first value proposed, and secret when one of its places says so.
pub fn variables(text: &str) -> Vec<Variable> {
    let mut found: Vec<Variable> = Vec::new();
    for piece in pieces(text) {
        let Piece::Variable(variable) = piece else {
            continue;
        };
        match found.iter_mut().find(|one| one.name == variable.name) {
            Some(one) => {
                one.secret |= variable.secret;
                if one.default.is_none() {
                    one.default = variable.default;
                }
            }
            None => found.push(variable),
        }
    }
    for variable in &mut found {
        if variable.secret {
            variable.default = None;
        }
    }
    found
}

/// A text with its variables replaced by their values, as they are: nothing is
/// protected for a shell. A variable without a value takes the one proposed.
pub fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let variables = variables(text);
    pieces(text)
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.to_owned(),
            Piece::Variable(variable) => values
                .iter()
                .find(|(name, _)| *name == variable.name)
                .map(|(_, value)| (*value).to_owned())
                .or_else(|| {
                    let one = variables.iter().find(|one| one.name == variable.name)?;
                    one.default.clone()
                })
                .unwrap_or_default(),
        })
        .collect()
}

/// What to do with a snippet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sending {
    /// Writes it without a last Return.
    Insert,
    /// Writes it, then types Return.
    Execute,
}

/// The text without the breaks ending it.
fn body(text: &str) -> &str {
    text.trim_end_matches('\n')
}

/// What a terminal receives of a text: it goes the way of a paste, and Return,
/// when executed, the way of a key.
pub fn sent(text: &str, sending: Sending) -> Vec<Typed> {
    let body = body(text);
    if body.is_empty() {
        return Vec::new();
    }
    let mut typed = vec![Typed::Paste(body.to_owned())];
    if sending == Sending::Execute {
        typed.push(Typed::Key(KeyPress {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        }));
    }
    typed
}

/// Why sending a text is confirmed first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// Inserted, its lines would run: a terminal does not tell its program
    /// that they are pasted.
    WouldRun,
    /// It breaks a line in several synchronized panes.
    SeveralPanes,
}

/// What to confirm before sending a text to one terminal, `bracketed` saying
/// whether its program asked to be told of pastes.
pub fn asks_first(text: &str, sending: Sending, bracketed: &[bool]) -> Option<Warning> {
    let would_run =
        sending == Sending::Insert && body(text).contains('\n') && bracketed.contains(&false);
    would_run.then_some(Warning::WouldRun)
}

/// What to confirm before sending a text to synchronized panes: any line break,
/// even a last one, and the Return that executing adds.
pub fn asks_first_together(text: &str, sending: Sending, bracketed: &[bool]) -> Option<Warning> {
    asks_first(text, sending, bracketed).or_else(|| {
        (sending == Sending::Execute || text.contains('\n')).then_some(Warning::SeveralPanes)
    })
}
