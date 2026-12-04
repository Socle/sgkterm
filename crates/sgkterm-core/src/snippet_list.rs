// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the snippets, without its drawing: the search, the list, what
//! can be done with each, and the one chosen.

use crate::{
    dialog::TextField,
    highlight::{Span, highlight},
    i18n::{Language, Text},
    snippets::{Snippet, Snippets, fill, variables},
    ssh::printable,
};

/// The lines shown of a snippet that is not the chosen one.
const LINES: usize = 3;

/// What can be done with a snippet from the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetAction {
    /// Writes it in the terminal and types Return.
    Execute,
    /// Writes it in the terminal.
    Insert,
    /// Puts it in the clipboard.
    Copy,
    /// Changes it.
    Edit,
    /// Removes it, once asked twice.
    Remove,
}

/// A button of a snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetButton {
    /// What it does.
    pub action: SnippetAction,
    /// Said when pointed at.
    pub tooltip: String,
    /// Whether pressing it again does what cannot be undone.
    pub armed: bool,
}

/// A snippet as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetEntry {
    /// What designates it.
    pub id: u64,
    /// The folders holding it; empty for none.
    pub folder: String,
    /// Its name.
    pub name: String,
    /// Its tags.
    pub tags: Vec<String>,
    /// The lines shown of its command, in parts to be coloured.
    pub lines: Vec<Vec<Span>>,
    /// How many lines are not shown, said.
    pub more: Option<String>,
    /// Whether it is the chosen one.
    pub chosen: bool,
    /// What can be done with it.
    pub buttons: Vec<SnippetButton>,
}

fn buttons(language: Language, armed: bool) -> Vec<SnippetButton> {
    use SnippetAction as Action;
    let removal = if armed {
        Text::ConfirmRemove
    } else {
        Text::DeleteButton
    };
    [
        (Action::Execute, Text::ExecuteButton),
        (Action::Insert, Text::InsertButton),
        (Action::Copy, Text::Copy),
        (Action::Edit, Text::EditButton),
        (Action::Remove, removal),
    ]
    .into_iter()
    .map(|(action, said)| SnippetButton {
        action,
        tooltip: language.text(said).to_owned(),
        armed: armed && action == Action::Remove,
    })
    .collect()
}

/// The snippets as searched and chosen.
#[derive(Debug, Clone)]
pub struct SnippetList {
    /// What is searched: words, `tag:name` and `folder:a/b`.
    pub search: TextField,
    snippets: Snippets,
    /// The snippets answering the search, by identifier.
    matching: Vec<u64>,
    selected: usize,
    /// Whether the removal of the chosen snippet waits to be confirmed.
    armed: bool,
}

/// Whether a snippet answers every term of a search.
fn answers(snippet: &Snippet, terms: &[String]) -> bool {
    let folder = snippet.folder.to_lowercase();
    let text = format!(
        "{folder}/{} {} {}",
        snippet.name,
        snippet.tags.join(" "),
        snippet.text
    )
    .to_lowercase();
    terms.iter().all(|term| {
        if let Some(wanted) = term.strip_prefix("tag:") {
            snippet.tags.iter().any(|tag| tag.to_lowercase() == wanted)
        } else if let Some(wanted) = term.strip_prefix("folder:") {
            folder
                .strip_prefix(wanted)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        } else {
            text.contains(term.as_str())
        }
    })
}

impl SnippetList {
    /// Every snippet, the first one chosen.
    pub fn new(snippets: Snippets) -> Self {
        let mut list = Self {
            search: TextField::default(),
            snippets,
            matching: Vec::new(),
            selected: 0,
            armed: false,
        };
        list.filter();
        list
    }

    fn filter(&mut self) {
        let terms: Vec<String> = self
            .search
            .text()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.matching = self
            .snippets
            .all()
            .iter()
            .filter(|snippet| answers(snippet, &terms))
            .map(|snippet| snippet.id)
            .collect();
    }

    /// Takes account of what was just searched, from the top of the list.
    pub fn searched(&mut self) {
        self.filter();
        self.selected = 0;
        self.armed = false;
    }

    /// Shows the snippets as they now are, staying as close as possible.
    pub fn show(&mut self, snippets: Snippets) {
        self.snippets = snippets;
        self.filter();
        self.selected = self.selected.min(self.matching.len().saturating_sub(1));
        self.armed = false;
    }

    /// Puts the choice on a snippet, when listed.
    pub fn choose_id(&mut self, id: u64) {
        if let Some(rank) = self.matching.iter().position(|&listed| listed == id) {
            self.choose(rank);
        }
    }

    /// What the panel lists: each snippet with its command coloured and what
    /// can be done with it. The chosen one shows all its lines.
    pub fn entries(&self, language: Language) -> Vec<SnippetEntry> {
        self.matching
            .iter()
            .enumerate()
            .filter_map(|(rank, &id)| {
                let snippet = self.snippets.get(id)?;
                let chosen = rank == self.selected;
                let written: Vec<String> = snippet
                    .text
                    .lines()
                    .map(|line| printable(&line.replace('\t', "    ")))
                    .collect();
                let mut lines = highlight(&written.join("\n"));
                let kept = if chosen { lines.len() } else { LINES };
                let hidden = lines.len().saturating_sub(kept);
                lines.truncate(kept);
                Some(SnippetEntry {
                    id,
                    folder: printable(&snippet.folder),
                    name: printable(&snippet.name),
                    tags: snippet.tags.iter().map(|tag| printable(tag)).collect(),
                    lines,
                    more: (hidden > 0).then(|| language.more_lines(hidden)),
                    chosen,
                    buttons: buttons(language, chosen && self.armed),
                })
            })
            .collect()
    }

    /// What copying a snippet puts in the clipboard: its command as it would
    /// be sent, or as written when it has variables to ask for.
    pub fn text_to_copy(&self, id: u64) -> Option<String> {
        let text = &self.snippets.get(id)?.text;
        Some(if variables(text).is_empty() {
            fill(text, &[])
        } else {
            text.clone()
        })
    }

    /// Rank of the chosen row, if there is any.
    pub fn selected(&self) -> Option<usize> {
        (!self.matching.is_empty()).then_some(self.selected)
    }

    /// The chosen snippet.
    pub fn chosen(&self) -> Option<&Snippet> {
        self.snippets.get(*self.matching.get(self.selected)?)
    }

    /// Chooses a row; a rank without a row changes nothing.
    pub fn choose(&mut self, rank: usize) {
        if rank < self.matching.len() {
            self.selected = rank;
            self.armed = false;
        }
    }

    /// Chooses the following row, the first after the last.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Chooses the preceding row, the last before the first.
    pub fn previous(&mut self) {
        self.step(self.matching.len().saturating_sub(1));
    }

    fn step(&mut self, forward: usize) {
        if !self.matching.is_empty() {
            self.choose((self.selected + forward) % self.matching.len());
        }
    }

    /// Whether the next request removes the chosen snippet.
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Asks to remove the chosen snippet: the first request arms, the second
    /// gives it.
    pub fn request_removal(&mut self) -> Option<u64> {
        let chosen = self.chosen()?.id;
        self.armed = !self.armed;
        (!self.armed).then_some(chosen)
    }

    /// The same for a snippet listed, which is then the chosen one.
    pub fn request_removal_of(&mut self, id: u64) -> Option<u64> {
        let rank = self.matching.iter().position(|&listed| listed == id)?;
        if rank != self.selected {
            self.choose(rank);
        }
        self.request_removal()
    }

    /// Gives up a removal.
    pub fn withdraw(&mut self) {
        self.armed = false;
    }
}
