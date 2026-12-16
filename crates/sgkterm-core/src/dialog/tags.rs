// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tags typed one at a time: each becomes a chip that can be taken off, and
//! those already used are proposed.

use std::collections::BTreeMap;

use super::{Dialog, Target, TextField};
use crate::{
    i18n::{Language, Text},
    inventory::{OrganisationError, ServerId, is_tag},
};

/// Most tags proposed at once.
const PROPOSED: usize = 8;

/// A tag of what a form changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    /// The tag.
    pub name: String,
    /// When only some of the servers carry it, how many of how many.
    pub partial: Option<(usize, usize)>,
}

/// Where a tag comes from, which its colour says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagOrigin {
    /// Written on the server.
    Server,
    /// Given by a folder.
    Folder,
    /// Given by a tag rule.
    Rule,
    /// A host group of the directory.
    Group,
}

impl TagOrigin {
    /// What says it.
    pub fn text(self) -> Text {
        match self {
            Self::Server => Text::TagOfServer,
            Self::Folder => Text::TagOfFolder,
            Self::Rule => Text::TagOfRule,
            Self::Group => Text::TagOfGroup,
        }
    }
}

/// Tags shown that cannot be taken off here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Where they come from.
    pub origin: TagOrigin,
    /// What they are.
    pub label: String,
    /// The tags.
    pub tags: Vec<String>,
}

/// The tags of a form.
#[derive(Debug, Clone)]
pub struct TagInput {
    /// What they are.
    pub label: String,
    /// Said where nothing is typed yet.
    pub placeholder: String,
    /// Where what is written here will come from; `None` for what is not the
    /// inventory's, which no colour says.
    pub origin: Option<TagOrigin>,
    /// The tags, in the order they are shown.
    pub chips: Vec<Chip>,
    /// Those that cannot be taken off here: the host groups of the directory,
    /// then the tags of folders.
    pub kept: Vec<Kept>,
    /// The host groups.
    groups: Kept,
    /// The tags rules give.
    ruled: Kept,
    /// The tags folders give to some of what the form changes.
    passed: Kept,
    /// Those folders give to all of it, which need not be given again.
    given: Vec<String>,
    /// The tag being typed.
    pub input: TextField,
    /// The tags already used, by name.
    known: Vec<String>,
    /// Whether only those can be chosen.
    pub(super) only_known: bool,
    /// Servers that can be chosen too, as `@` and what designates them.
    pub(super) servers: Vec<(String, ServerId)>,
    /// Rank, among the proposals, of the highlighted one.
    highlighted: Option<usize>,
    language: Language,
}

/// Tags each once whatever their case, by name.
pub(super) fn distinct<'a>(tags: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut distinct: BTreeMap<String, &String> = BTreeMap::new();
    for tag in tags {
        distinct.entry(tag.to_lowercase()).or_insert(tag);
    }
    distinct.into_values().cloned().collect()
}

impl TagInput {
    pub(super) fn new(
        language: Language,
        label: &str,
        chips: Vec<Chip>,
        groups: Kept,
        known: Vec<String>,
    ) -> Self {
        let none = Kept {
            origin: TagOrigin::Group,
            label: String::new(),
            tags: Vec::new(),
        };
        let mut input = Self {
            label: label.to_owned(),
            origin: None,
            placeholder: String::new(),
            chips,
            kept: Vec::new(),
            groups,
            ruled: none.clone(),
            passed: none,
            given: Vec::new(),
            input: TextField::default(),
            known,
            only_known: false,
            servers: Vec::new(),
            highlighted: None,
            language,
        };
        input.keep();
        input
    }

    /// Shows the tags folders give: `passed` to some of what the form changes,
    /// `given` to all of it.
    /// Whether any tag is in use.
    pub(super) fn has_known(&self) -> bool {
        !self.known.is_empty() || !self.servers.is_empty()
    }

    /// The server a chip stands for, if it is not a tag.
    pub(super) fn server_of(&self, chip: &str) -> Option<&ServerId> {
        if self.known.iter().any(|tag| tag == chip) {
            return None;
        }
        self.servers
            .iter()
            .find(|(name, _)| name == chip)
            .map(|(_, id)| id)
    }

    pub(super) fn receive(&mut self, passed: Kept, given: Vec<String>) {
        self.passed = passed;
        self.given = given;
        self.keep();
    }

    /// Shows the tags rules give.
    pub(super) fn ruled(&mut self, ruled: Kept) {
        self.ruled = ruled;
        self.keep();
    }

    /// Says what folders give anew, the label kept.
    pub(super) fn receive_all(&mut self, tags: Vec<String>) {
        self.given.clone_from(&tags);
        self.passed.tags = tags;
        self.keep();
    }

    fn keep(&mut self) {
        self.kept = [&self.groups, &self.passed, &self.ruled]
            .into_iter()
            .filter(|kept| !kept.tags.is_empty())
            .cloned()
            .collect();
    }

    /// The tags in use that could be added, those starting with what is typed
    /// first.
    fn proposals(&self) -> Vec<&str> {
        let typed = self.input.text().trim().to_lowercase();
        // What every server already carries is not proposed.
        let whole = |tag: &str| {
            let lowered = tag.to_lowercase();
            let same = |held: &str| held.to_lowercase() == lowered;
            let mut chips = self.chips.iter().filter(|chip| chip.partial.is_none());
            chips.any(|chip| same(&chip.name)) || self.given.iter().any(|tag| same(tag))
        };
        let mut proposals: Vec<&str> = self
            .known
            .iter()
            .chain(self.servers.iter().map(|(name, _)| name))
            .map(String::as_str)
            .filter(|tag| !whole(tag) && tag.to_lowercase().contains(&typed))
            .collect();
        proposals.sort_by_key(|tag| !tag.to_lowercase().starts_with(&typed));
        proposals.truncate(PROPOSED);
        proposals
    }

    /// Makes a chip of a tag, or says why it cannot be one.
    fn add(&mut self, written: &str) -> Result<(), String> {
        let written = written.trim();
        if written.is_empty() {
            return Ok(());
        }
        if !is_tag(written) {
            let wrong = OrganisationError::BadTag(written.to_owned());
            return Err(self.language.organisation_error(&wrong));
        }
        let lowered = written.to_lowercase();
        let same = |tag: &str| tag.to_lowercase() == lowered;
        if let Some(chip) = self.chips.iter_mut().find(|chip| same(&chip.name)) {
            // Given again, it goes to every server.
            chip.partial = None;
            return Ok(());
        }
        if self.given.iter().any(|tag| same(tag)) {
            return Err(self.language.tag_given(written));
        }
        // The spelling already used is kept.
        let used = self
            .known
            .iter()
            .chain(self.servers.iter().map(|(name, _)| name))
            .find(|tag| same(tag));
        if self.only_known && used.is_none() {
            return Err(self.language.tag_unknown(written));
        }
        let name = used.map_or_else(|| written.to_owned(), Clone::clone);
        self.chips.push(Chip {
            name,
            partial: None,
        });
        Ok(())
    }

    fn write(&mut self, text: &str) {
        self.input.preset(text);
    }

    /// The chips once what is still typed is one of them.
    pub(super) fn finished(&self) -> Result<Vec<Chip>, String> {
        let mut whole = self.clone();
        whole.add(self.input.text())?;
        Ok(whole.chips)
    }
}

impl Dialog {
    /// The tags of the form, when they have the keyboard.
    fn typing_tags(&mut self) -> Option<&mut TagInput> {
        if self.target() != Target::Tags {
            return None;
        }
        self.tags.as_mut()
    }

    /// The tags proposed while they are typed.
    pub fn tag_suggestions(&self) -> Vec<&str> {
        match &self.tags {
            Some(tags) if self.target() == Target::Tags => tags.proposals(),
            _ => Vec::new(),
        }
    }

    /// The highlighted proposal, by its rank.
    pub fn suggested_tag(&self) -> Option<usize> {
        self.tags.as_ref()?.highlighted
    }

    /// Highlights the following proposal, or the preceding one.
    pub(super) fn walk_tags(&mut self, forward: bool) {
        let count = self.tag_suggestions().len();
        if let Some(tags) = self.typing_tags() {
            tags.highlighted = (count > 0).then(|| match (tags.highlighted, forward) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(rank), true) => (rank + 1) % count,
                (Some(rank), false) => (rank + count - 1) % count,
            });
        }
    }

    /// Adds a proposed tag.
    pub fn take_tag(&mut self, rank: usize) {
        let Some(tag) = self
            .tag_suggestions()
            .get(rank)
            .map(|tag| (*tag).to_owned())
        else {
            return;
        };
        if let Some(tags) = self.typing_tags() {
            tags.highlighted = None;
            let added = tags.add(&tag);
            if added.is_ok() {
                tags.write("");
            }
            self.error = added.err();
        }
    }

    /// Makes chips of what is typed before each comma.
    pub(super) fn split_tags(&mut self) {
        let Some(tags) = self.typing_tags() else {
            return;
        };
        tags.highlighted = None;
        let typed = tags.input.text().to_owned();
        let Some((whole, rest)) = typed.rsplit_once(',') else {
            return;
        };
        let mut refused = Vec::new();
        let mut wrong = None;
        for part in whole.split(',') {
            if let Err(error) = tags.add(part) {
                refused.push(part);
                wrong = Some(error);
            }
        }
        // What cannot be a tag stays typed.
        refused.push(rest);
        tags.write(&refused.join(","));
        self.error = wrong;
    }

    /// What Return does while tags are typed: takes the highlighted proposal or
    /// what is typed. `false` when there is neither.
    pub(super) fn enter_tag(&mut self) -> bool {
        if let Some(rank) = self.suggested_tag()
            && self.target() == Target::Tags
        {
            self.take_tag(rank);
            return true;
        }
        let Some(tags) = self.typing_tags() else {
            return false;
        };
        let typed = tags.input.text().to_owned();
        if typed.trim().is_empty() {
            return false;
        }
        let added = tags.add(&typed);
        if added.is_ok() {
            tags.write("");
        }
        self.error = added.err();
        true
    }

    /// Takes off a chip.
    pub fn remove_chip(&mut self, rank: usize) {
        if let Some(tags) = &mut self.tags
            && rank < tags.chips.len()
        {
            tags.chips.remove(rank);
            tags.highlighted = None;
            self.error = None;
        }
    }

    /// Takes off the last chip when Backspace has nothing typed to erase, and
    /// says whether it did.
    pub fn delete_backward(&mut self) -> bool {
        match self.typing_tags() {
            Some(tags) if tags.input.text().is_empty() => tags.chips.pop().is_some(),
            _ => false,
        }
    }

    /// Lets go of what is typed or highlighted among the tags, and says whether
    /// there was anything: Escape does that before giving up.
    pub fn dismiss_typing(&mut self) -> bool {
        let Some(tags) = self.typing_tags() else {
            return false;
        };
        let any = !tags.input.text().is_empty() || tags.highlighted.is_some();
        tags.highlighted = None;
        tags.write("");
        if any {
            self.error = None;
        }
        any
    }
}
