// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Looking for a text in a terminal.

use std::ops::Range;

use crate::{
    dialog::TextField,
    i18n::{Language, Text},
    terminal::{Found, Step, Terminal},
};

/// A text looked for, made ready once for the many lines it is looked for in.
pub(crate) struct Needle {
    /// Its characters, folded unless the case counts.
    query: Vec<char>,
    exact: bool,
}

impl Needle {
    /// The case counts once an upper-case letter is typed.
    pub(crate) fn new(query: &str) -> Self {
        let exact = query.chars().any(char::is_uppercase);
        let mut needle = Self {
            query: Vec::new(),
            exact,
        };
        needle.query = query.chars().map(|c| needle.fold(c)).collect();
        needle
    }

    fn fold(&self, character: char) -> char {
        if self.exact {
            character
        } else if character.is_ascii() {
            // Nearly every character, and far quicker than the whole table.
            character.to_ascii_lowercase()
        } else {
            character.to_lowercase().next().unwrap_or(character)
        }
    }

    /// Where it is in a text, in characters, without overlaps.
    pub(crate) fn occurrences(&self, text: &[char]) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let Some((&first, rest)) = self.query.split_first() else {
            return found;
        };
        let mut start = 0;
        while start + rest.len() < text.len() {
            let matches = self.fold(text[start]) == first
                && text[start + 1..]
                    .iter()
                    .zip(rest)
                    .all(|(&character, &wanted)| self.fold(character) == wanted);
            if matches {
                found.push(start..start + self.query.len());
                start += self.query.len();
            } else {
                start += 1;
            }
        }
        found
    }
}

/// What is typed to search a terminal, and what came of it.
#[derive(Debug, Clone, Default)]
pub struct FindBar {
    /// The text looked for.
    pub field: TextField,
    /// The outcome of the last search, unless nothing was looked for.
    result: Option<Option<Found>>,
}

impl FindBar {
    /// Searches the terminal for what is typed.
    pub fn run(&mut self, terminal: &mut Terminal, step: Step) {
        let query = self.field.text();
        let found = terminal.search(query, step);
        self.result = (!query.is_empty()).then_some(found);
    }

    /// The rank of the occurrence shown among all of them, or that there is none.
    pub fn outcome(&self, language: Language) -> Option<String> {
        Some(match self.result? {
            Some(Found { rank, total }) => format!("{rank}/{total}"),
            None => language.text(Text::NoResult).to_owned(),
        })
    }
}
