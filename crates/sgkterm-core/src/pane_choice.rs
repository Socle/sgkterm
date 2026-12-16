// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a pane opened by a division offers to hold: nothing connects before the
//! user chose.

use crate::{
    i18n::{Language, Text},
    panel::{Panel, Row},
};

/// What may be put in a new pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneChoice {
    /// Another session of what the divided pane holds, a server.
    Again,
    /// A terminal of this computer.
    Local,
    /// A server, a command or anything else the palette finds.
    Palette,
    /// A destination typed.
    QuickConnect,
    /// The panes of another tab, by what designates it.
    Tab(u64),
}

/// The list of those choices.
#[derive(Debug, Clone)]
pub struct PaneChooser {
    /// The choices as shown, one of them selected.
    pub list: Panel,
    choices: Vec<PaneChoice>,
    language: Language,
    /// The name of the server of the divided pane.
    again: Option<String>,
}

impl PaneChooser {
    /// The choices after dividing a pane; `again` names its server, when it is
    /// one, and `tabs` are the other tabs, each with what designates it.
    pub fn new(language: Language, again: Option<&str>, tabs: &[(u64, String)]) -> Self {
        let mut chooser = Self {
            list: Panel::default(),
            choices: Vec::new(),
            language,
            again: again.map(str::to_owned),
        };
        chooser.offer(tabs);
        chooser
    }

    /// Follows the tabs open; the selection stays on its choice while it lasts.
    pub fn offer(&mut self, tabs: &[(u64, String)]) {
        let language = self.language;
        let chosen = self.chosen();
        let again = self
            .again
            .as_ref()
            .map(|name| (PaneChoice::Again, language.same_server(name)));
        let fixed = [
            (PaneChoice::Local, Text::LocalChoice),
            (PaneChoice::Palette, Text::PaneFind),
            (PaneChoice::QuickConnect, Text::QuickConnect),
        ]
        .map(|(choice, text)| (choice, language.text(text).to_owned()));
        let moved = tabs
            .iter()
            .map(|(id, name)| (PaneChoice::Tab(*id), language.move_tab(name)));
        let (choices, rows): (Vec<_>, Vec<_>) = again
            .into_iter()
            .chain(fixed)
            .chain(moved)
            .map(|(choice, title)| {
                let detail = String::new();
                (
                    choice,
                    Row {
                        title,
                        detail,
                        group: None,
                    },
                )
            })
            .unzip();
        self.choices = choices;
        self.list.replace(rows);
        let rank = chosen
            .and_then(|chosen| self.choices.iter().position(|&own| own == chosen))
            .unwrap_or(0);
        self.list.select(rank);
    }

    /// The choice selected.
    pub fn chosen(&self) -> Option<PaneChoice> {
        self.choices.get(self.list.selected()?).copied()
    }
}
