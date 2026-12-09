// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pages of the forms of a server and of a folder, which ask too much to
//! show it all at once.

use super::{Dialog, RowList, Target, forms::Key};
use crate::i18n::Text;

/// A page of a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// What names and marks it.
    General,
    /// Where to connect: the port, the jump hosts, the proxy.
    Connection,
    /// As whom and how to sign in: the identity, the account, the methods, the
    /// key and the password, and what is lent.
    Access,
    /// What happens once connected.
    Session,
}

impl Page {
    /// Every page, from the left.
    pub const ALL: [Self; 4] = [Self::General, Self::Connection, Self::Access, Self::Session];

    /// What it is called.
    pub fn text(self) -> Text {
        match self {
            Self::General => Text::PageGeneral,
            Self::Connection => Text::PageConnection,
            Self::Access => Text::PageAccess,
            Self::Session => Text::PageSession,
        }
    }

    /// What it asks, from the top; `None` standing for the tags.
    fn keys(self) -> &'static [Option<Key>] {
        match self {
            Self::General => &[
                Some(Key::Folder),
                Some(Key::Name),
                Some(Key::Address),
                None,
                Some(Key::Colour),
                Some(Key::Sensitive),
            ],
            Self::Connection => &[Some(Key::Port), Some(Key::Jumps), Some(Key::Proxy)],
            Self::Access => &[
                Some(Key::Identity),
                Some(Key::Delegation),
                Some(Key::ForwardAgent),
                Some(Key::Agent),
                Some(Key::Fill),
            ],
            Self::Session => &[
                Some(Key::EnvName),
                Some(Key::Script),
                Some(Key::Record),
                Some(Key::Resume),
                Some(Key::Summary),
            ],
        }
    }
}

/// Whether a key is a setting that can be inherited.
fn inheritable(key: Key) -> bool {
    !matches!(
        key,
        Key::Name
            | Key::Address
            | Key::Folder
            | Key::Secret
            | Key::EnvName
            | Key::EnvValue
            | Key::Script
    )
}

impl Dialog {
    /// Shows the form in pages, the keyboard on the first thing asked.
    pub(super) fn paged(mut self) -> Self {
        self.page = Some(Page::General);
        self.focus = 1;
        self
    }

    /// The pages of the form, from the left.
    pub fn pages(&self) -> &'static [Page] {
        &Page::ALL
    }

    /// The page shown, in a form that has pages.
    pub fn page(&self) -> Option<Page> {
        self.page
    }

    /// Shows a page, the keyboard on the names of the pages.
    pub fn show_page(&mut self, page: Page) {
        if self.page.is_some() {
            self.page = Some(page);
            self.focus = 0;
            self.list = None;
        }
    }

    /// Shows the following page, or the preceding one, round to the start.
    pub fn turn_page(&mut self, forward: bool) {
        let Some(page) = self.page else {
            return;
        };
        let pages = self.pages();
        let count = pages.len();
        let rank = pages.iter().position(|&held| held == page).unwrap_or(0);
        let step = if forward { 1 } else { count - 1 };
        self.show_page(pages[(rank + step) % count]);
    }

    /// What a page asks, from the top.
    pub(super) fn page_widgets(&self, page: Page) -> impl Iterator<Item = Target> {
        let mut widgets = Vec::new();
        for key in page.keys() {
            match key {
                None => widgets.extend(self.tags.as_ref().map(|_| Target::Tags)),
                Some(Key::EnvName) => self.list_widgets(RowList::Variables, &mut widgets),
                Some(Key::Script) => self.list_widgets(RowList::Commands, &mut widgets),
                Some(key) => {
                    let field = self.fields.iter().position(|f| f.key == Some(*key));
                    widgets.extend(field.map(Target::Field).or_else(|| {
                        let choice = self.choices.iter().position(|c| c.key == *key);
                        choice.map(Target::Choice)
                    }));
                }
            }
        }
        widgets.into_iter()
    }

    /// The lines of a list, what adds one, and the box that takes none.
    fn list_widgets(&self, list: RowList, widgets: &mut Vec<Target>) {
        if !self.takes_none(list) {
            for row in self.rows(list) {
                widgets.push(Target::Field(row));
                if list == RowList::Variables {
                    widgets.push(Target::Field(row + 1));
                }
            }
            widgets.push(Target::AddRow(list));
        }
        widgets.push(Target::Toggle(list.toggle()));
    }

    /// The page that asks something.
    pub(super) fn page_of(&self, target: Target) -> Option<Page> {
        self.pages()
            .iter()
            .copied()
            .find(|&page| self.page_widgets(page).any(|held| held == target))
    }

    /// Whether what is asked there is set here rather than inherited.
    pub fn is_own(&self, target: Target) -> bool {
        if self.page.is_none() {
            return false;
        }
        match target {
            Target::Field(rank) => self.fields.get(rank).is_some_and(|field| {
                field.key.is_some_and(inheritable) && !field.input.text().trim().is_empty()
            }),
            Target::Choice(rank) => self
                .choices
                .get(rank)
                .is_some_and(|choice| inheritable(choice.key) && choice.chosen != 0),
            _ => false,
        }
    }

    /// How many settings of a page are set here.
    pub fn own_settings(&self, page: Page) -> usize {
        let lists = [RowList::Variables, RowList::Commands];
        let said = lists
            .into_iter()
            .filter(|_| page == Page::Session)
            .filter(|&list| self.list_is_own(list))
            .count();
        let password = page == Page::Access && self.has_password();
        said + usize::from(password)
            + self
                .page_widgets(page)
                .filter(|&target| self.is_own(target))
                .count()
    }

    /// Lets a setting be inherited again.
    pub fn inherit_again(&mut self, target: Target) {
        if !self.is_own(target) {
            return;
        }
        match target {
            Target::Field(rank) => {
                if let Some(field) = self.fields.get_mut(rank) {
                    field.input.preset("");
                }
            }
            Target::Choice(rank) => {
                if let Some(choice) = self.choices.get_mut(rank) {
                    choice.chosen = 0;
                }
            }
            _ => {}
        }
        self.error = None;
        self.focus(target);
    }
}
