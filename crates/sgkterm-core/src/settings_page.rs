// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page of the settings: every setting of the application, by category,
//! and the search that finds the category of one.

use crate::{
    i18n::{Language, Text},
    menu::Command,
};

/// What the page of the settings is divided in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// The language and the updates.
    General,
    /// The theme, the font, its size and the highlighted words.
    Appearance,
    /// The history, the notices and the Option key.
    Terminal,
    /// The shortcuts.
    Keyboard,
    /// The vault, its lock and the delegation of the ticket.
    Security,
    /// The authority of the realm, the configuration and the ticket.
    Kerberos,
    /// What agents may do, and which are connected.
    Agents,
    /// What few need to change.
    Advanced,
}

impl Category {
    /// Every category, in the order of the page.
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Appearance,
        Self::Terminal,
        Self::Keyboard,
        Self::Security,
        Self::Kerberos,
        Self::Agents,
        Self::Advanced,
    ];

    /// Its name.
    pub fn text(self) -> Text {
        match self {
            Self::General => Text::CategoryGeneral,
            Self::Appearance => Text::CategoryAppearance,
            Self::Terminal => Text::CategoryTerminal,
            Self::Keyboard => Text::CategoryKeyboard,
            Self::Security => Text::CategorySecurity,
            Self::Kerberos => Text::CategoryKerberos,
            Self::Agents => Text::CategoryAgents,
            Self::Advanced => Text::CategoryAdvanced,
        }
    }

    /// The commands the page offers as buttons: what it leads to, which has
    /// its own window.
    pub fn commands(self) -> &'static [Command] {
        match self {
            Self::General => &[Command::CheckForUpdates, Command::AutomaticUpdates],
            Self::Security => &[
                Command::ShowVault,
                Command::LockVault,
                Command::ShowKeys,
                Command::ChangeMasterPassword,
                Command::ReplaceVault,
            ],
            Self::Kerberos => &[Command::ShowTicket, Command::KerberosConfiguration],
            _ => &[],
        }
    }

    /// The names of the settings of the category, which the search reads.
    fn settings(self) -> &'static [Text] {
        match self {
            Self::General => &[Text::LanguageChoice],
            Self::Appearance => &[
                Text::ThemesTitle,
                Text::FontsTitle,
                Text::TextSizeSetting,
                Text::HighlightedWords,
            ],
            Self::Terminal => &[
                Text::HistoryField,
                Text::NotifyField,
                Text::NotifySshField,
                Text::ShellMarksToggle,
                Text::OptionMetaToggle,
            ],
            Self::Keyboard => &[Text::ShortcutsTitle],
            Self::Agents => &[Text::AgentsAllowed, Text::NeverShared, Text::AgentConnect],
            Self::Security => &[Text::LockField, Text::DelegationChoice],
            Self::Kerberos => &[Text::AuthorityField],
            Self::Advanced => &[Text::AgentField],
        }
    }
}

/// The categories that have every word of `query`, in their name or in the name
/// of one of their settings; all of them when nothing is searched.
pub fn matching(language: Language, query: &str) -> Vec<Category> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    Category::ALL
        .into_iter()
        .filter(|category| {
            let mut said = language.text(category.text()).to_lowercase();
            for setting in category.settings() {
                said.push(' ');
                said.push_str(&language.text(*setting).to_lowercase());
            }
            if *category == Category::Appearance {
                // What is looked for by another name.
                said.push_str(" zoom");
            }
            for command in category.commands() {
                said.push(' ');
                said.push_str(&language.text(command.label()).to_lowercase());
            }
            words.iter().all(|word| said.contains(word))
        })
        .collect()
}
