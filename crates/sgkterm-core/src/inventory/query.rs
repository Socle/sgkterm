// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a search asks of the servers: words, and criteria written
//! `name:value`, all of which must hold; `-` before one excludes what it
//! finds. Quotes keep spaces in one piece.

use std::collections::BTreeSet;

use super::{Catalog, Entry, FolderId, ServerId};
use crate::discovery::Access;

/// How the folder discovered servers arrive in is named, in every language.
const UNSORTED: [&str; 3] = ["unsorted", "à classer", "por clasificar"];

/// A part of a query, between spaces.
struct Token {
    /// Where it is written, in bytes.
    start: usize,
    end: usize,
    /// Its text, without the quotes.
    text: String,
}

fn tokens(query: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut token: Option<Token> = None;
    let mut quoted = false;
    for (at, c) in query.char_indices() {
        if c.is_whitespace() && !quoted {
            tokens.extend(token.take());
            continue;
        }
        let token = token.get_or_insert_with(|| Token {
            start: at,
            end: at,
            text: String::new(),
        });
        token.end = at + c.len_utf8();
        if c == '"' {
            quoted = !quoted;
        } else {
            token.text.push(c);
        }
    }
    tokens.extend(token);
    tokens
}

/// Whether a term excludes, and what is left of it.
fn excluded(text: &str) -> (bool, &str) {
    match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    }
}

/// The value of a term naming `criterion`, whatever its case.
fn value<'a>(term: &'a str, criterion: &str) -> Option<&'a str> {
    let (name, value) = term.split_once(':')?;
    name.eq_ignore_ascii_case(criterion).then_some(value)
}

#[derive(Debug, Clone)]
enum Criterion {
    /// A text found in the name, the address, a tag or a group.
    Word(String),
    /// A whole tag or group.
    Tag(String),
    /// A folder, with those it holds.
    Folders(BTreeSet<FolderId>),
    Manual,
    Discovered,
    Unverified,
    /// A value no server has.
    Nothing,
}

/// A search, ready to be asked of each server.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Each criterion, and whether it excludes.
    terms: Vec<(bool, Criterion)>,
}

/// What words are looked for in.
pub(crate) fn searched(entry: &Entry) -> String {
    let mut text = entry.name.to_lowercase();
    let others = [&entry.address]
        .into_iter()
        .chain(&entry.link)
        .chain(&entry.aliases)
        .chain(&entry.tags)
        .chain(&entry.inherited)
        .chain(&entry.ruled)
        .chain(&entry.groups);
    for other in others {
        text.push('\n');
        text.push_str(&other.to_lowercase());
    }
    text
}

impl Query {
    /// Reads a query; folders are those of the catalog. What is not yet typed in
    /// full asks nothing.
    pub fn new(text: &str, catalog: &Catalog) -> Self {
        let mut terms = Vec::new();
        for token in tokens(text) {
            let (excludes, term) = excluded(&token.text);
            let term = term.to_lowercase();
            let criterion = if let Some(tag) = value(&term, "tag") {
                (!tag.is_empty()).then(|| Criterion::Tag(tag.to_owned()))
            } else if let Some(path) = value(&term, "folder") {
                (!path.is_empty()).then(|| Criterion::Folders(catalog.within(path)))
            } else if let Some(source) = value(&term, "source") {
                (!source.is_empty()).then_some(match source {
                    "manual" => Criterion::Manual,
                    "discovered" => Criterion::Discovered,
                    _ => Criterion::Nothing,
                })
            } else if let Some(access) = value(&term, "access") {
                (!access.is_empty()).then_some(match access {
                    "unverified" => Criterion::Unverified,
                    _ => Criterion::Nothing,
                })
            } else {
                (!term.is_empty()).then(|| Criterion::Word(term.clone()))
            };
            terms.extend(criterion.map(|criterion| (excludes, criterion)));
        }
        Self { terms }
    }

    /// Whether a server answers every criterion.
    pub fn matches(&self, entry: &Entry) -> bool {
        self.matches_text(entry, &searched(entry))
    }

    /// The same, the text words are looked for in being at hand.
    pub(crate) fn matches_text(&self, entry: &Entry, text: &str) -> bool {
        self.terms.iter().all(|(excludes, criterion)| {
            let holds = match criterion {
                Criterion::Word(word) => text.contains(word),
                Criterion::Tag(tag) => entry
                    .tags
                    .iter()
                    .chain(&entry.inherited)
                    .chain(&entry.ruled)
                    .chain(&entry.groups)
                    .any(|held| held.to_lowercase() == *tag),
                Criterion::Folders(folders) => folders.contains(&entry.folder),
                Criterion::Manual => matches!(entry.id, ServerId::Manual(_)),
                Criterion::Discovered => matches!(entry.id, ServerId::Discovered(_)),
                Criterion::Unverified => entry.access == Some(Access::Unverified),
                Criterion::Nothing => false,
            };
            holds != *excludes
        })
    }
}

impl Catalog {
    /// A folder named by its path, with the folders it holds.
    fn within(&self, path: &str) -> BTreeSet<FolderId> {
        let Some(folder) = self.find_folder(path) else {
            let unsorted = UNSORTED.contains(&path);
            return unsorted.then_some(FolderId::UNSORTED).into_iter().collect();
        };
        let mut within = BTreeSet::from([folder]);
        within.extend(
            self.folders()
                .map(|below| below.id)
                .filter(|&below| self.is_within(below, folder)),
        );
        within
    }
}

/// A criterion naming a folder, quoted when its path holds spaces.
pub(crate) fn folder_term(path: &str) -> String {
    if path.chars().any(char::is_whitespace) {
        format!("folder:\"{path}\"")
    } else {
        format!("folder:{path}")
    }
}

/// A query with its folder criteria rewritten: `moved` gives the new path of
/// the folder a path led to, when it changed.
pub(super) fn retarget(query: &str, moved: impl Fn(&str) -> Option<String>) -> String {
    let mut rewritten = String::new();
    let mut copied = 0;
    for token in tokens(query) {
        let (excludes, term) = excluded(&token.text);
        let Some(path) = value(term, "folder").and_then(&moved) else {
            continue;
        };
        rewritten.push_str(&query[copied..token.start]);
        if excludes {
            rewritten.push('-');
        }
        rewritten.push_str(&folder_term(&path));
        copied = token.end;
    }
    rewritten.push_str(&query[copied..]);
    rewritten
}
