// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Synchronized input: what is typed in one pane of a tab, repeated in the
//! others taking part.
//!
//! Which panes receive is decided here; the interface only applies the list.

use std::collections::BTreeSet;

use crate::input::{InputMode, KeyPress, encode_key, encode_paste};

/// What the user does that is repeated. What a terminal answers its program, the
/// focus it reports and the mouse are not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    /// A key.
    Key(KeyPress),
    /// A text composed by the input method.
    Text(String),
    /// A pasted text.
    Paste(String),
}

impl Typed {
    /// What a terminal in this mode receives: each pane has its own.
    pub fn bytes(&self, mode: &InputMode, option_as_meta: bool) -> Option<Vec<u8>> {
        match self {
            Self::Key(press) => encode_key(*press, mode, option_as_meta),
            Self::Text(text) => Some(text.as_bytes().to_vec()),
            Self::Paste(text) => Some(encode_paste(text, mode.bracketed_paste)),
        }
    }

    /// The text sent as such, if it is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Key(_) => None,
            Self::Text(text) | Self::Paste(text) => Some(text),
        }
    }

    /// The lines of a paste that would run before the user reads it: it holds
    /// a line break, and the program did not ask for pastes to be announced.
    pub fn runs_unread(&self, mode: &InputMode) -> Option<usize> {
        match self {
            Self::Paste(_) if !mode.bracketed_paste => self.lines(),
            _ => None,
        }
    }

    /// The lines of a text holding a line break, even a last one, which would
    /// run it: it is confirmed before it goes to several panes.
    pub fn lines(&self) -> Option<usize> {
        let text = self.text()?;
        text.contains(['\n', '\r']).then(|| split_lines(text).len())
    }
}

/// The lines of a text, however they are broken.
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    text.split('\n').map(str::to_owned).collect()
}

/// A pane as synchronized input sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pane<K> {
    /// What designates it.
    pub id: K,
    /// Whether its session is open and asks nothing.
    pub ready: bool,
    /// Whether its server is sensitive.
    pub sensitive: bool,
}

/// Whether some of the participants wait at the password prompt of `sudo` or
/// `su` and others do not, given which of them does: what is typed by hand then
/// means a password to ones and something else to the others.
pub fn mixed_prompts(at_prompt: impl IntoIterator<Item = bool>) -> bool {
    let (mut waiting, mut not) = (false, false);
    for waits in at_prompt {
        waiting |= waits;
        not |= !waits;
    }
    waiting && not
}

/// The panes that can take part when synchronized input starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal<K> {
    /// Those taking part without a question.
    pub safe: Vec<K>,
    /// Sensitive ones, each to be confirmed.
    pub sensitive: Vec<K>,
}

/// The panes that can take part; none when fewer than two can.
pub fn propose<K: Copy>(panes: &[Pane<K>]) -> Option<Proposal<K>> {
    let of = |sensitive: bool| -> Vec<K> {
        panes
            .iter()
            .filter(|pane| pane.ready && pane.sensitive == sensitive)
            .map(|pane| pane.id)
            .collect()
    };
    let proposal = Proposal {
        safe: of(false),
        sensitive: of(true),
    };
    (proposal.safe.len() + proposal.sensitive.len() >= 2).then_some(proposal)
}

/// Whether the mark telling the part a pane takes goes in its top right corner:
/// unless what is being typed is on the first line, at `cursor_row` of the
/// screen, or the search bar holds the corner. It goes to the bottom then.
pub fn mark_on_top(cursor_row: Option<usize>, searching: bool) -> bool {
    !searching && cursor_row != Some(0)
}

/// What asking a pane to take part leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inclusion {
    /// It takes part.
    Done,
    /// Its server is sensitive: confirm, then [`Synchronized::confirm`].
    Confirm,
    /// Its session cannot receive anything now.
    NotReady,
}

/// The synchronized input of one tab, `T`, between panes `K`. It is never kept
/// beyond the application, and ends when another tab is shown.
#[derive(Debug, Clone)]
pub struct Synchronized<T, K> {
    tab: T,
    participants: BTreeSet<K>,
    /// The sensitive ones the user confirmed.
    confirmed: BTreeSet<K>,
}

impl<T: PartialEq, K: Copy + Ord> Synchronized<T, K> {
    /// Starts with the panes proposed, of the sensitive ones only those
    /// confirmed. `None` when no pane takes part.
    pub fn start(tab: T, proposal: Proposal<K>, confirmed: &[K]) -> Option<Self> {
        let confirmed: BTreeSet<K> = proposal
            .sensitive
            .into_iter()
            .filter(|id| confirmed.contains(id))
            .collect();
        let participants: BTreeSet<K> = proposal
            .safe
            .into_iter()
            .chain(confirmed.iter().copied())
            .collect();
        (!participants.is_empty()).then_some(Self {
            tab,
            participants,
            confirmed,
        })
    }

    /// Whether it is that of this tab.
    pub fn is_on(&self, tab: &T) -> bool {
        self.tab == *tab
    }

    /// Whether a pane takes part.
    pub fn participates(&self, pane: K) -> bool {
        self.participants.contains(&pane)
    }

    /// The number of participants.
    pub fn len(&self) -> usize {
        self.participants.len()
    }

    /// Whether every pane left.
    pub fn is_empty(&self) -> bool {
        self.participants.is_empty()
    }

    /// Lets go of the participants that cannot receive any more: gone, asking
    /// something, over, or marked sensitive without a confirmation. None comes
    /// back by itself.
    pub fn follow(&mut self, panes: &[Pane<K>]) {
        let confirmed = &self.confirmed;
        self.participants.retain(|id| {
            panes.iter().any(|pane| {
                pane.id == *id && pane.ready && (!pane.sensitive || confirmed.contains(id))
            })
        });
        let participants = &self.participants;
        self.confirmed.retain(|id| participants.contains(id));
    }

    /// Where what is typed in the focused pane goes, in the order of the panes:
    /// to every participant when it is one, to itself otherwise.
    pub fn recipients(&mut self, focused: K, panes: &[Pane<K>]) -> Vec<K> {
        self.follow(panes);
        if !self.participates(focused) {
            return vec![focused];
        }
        panes
            .iter()
            .map(|pane| pane.id)
            .filter(|&id| self.participates(id))
            .collect()
    }

    /// Leaves a pane out.
    pub fn exclude(&mut self, pane: K) {
        self.participants.remove(&pane);
        self.confirmed.remove(&pane);
    }

    /// Asks a pane to take part.
    pub fn include(&mut self, pane: Pane<K>) -> Inclusion {
        if !pane.ready {
            Inclusion::NotReady
        } else if pane.sensitive && !self.confirmed.contains(&pane.id) {
            Inclusion::Confirm
        } else {
            self.participants.insert(pane.id);
            Inclusion::Done
        }
    }

    /// Takes in a sensitive pane the user confirmed.
    pub fn confirm(&mut self, pane: Pane<K>) {
        if pane.ready {
            self.confirmed.insert(pane.id);
            self.participants.insert(pane.id);
        }
    }
}
