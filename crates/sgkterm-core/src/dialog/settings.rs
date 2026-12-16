// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows of the settings: the settings themselves, then the words
//! highlighted in terminals. What is chosen stays a draft until saved.

use std::path::PathBuf;

use crate::inventory::OrganisationError;

use super::{Dialog, Kind, Role, Table, Target, Toggle, forms::Key};
use crate::{
    i18n::{Language, Text},
    patterns::{self, Colour, Pattern},
    settings::{Settings, TicketDelegation},
    ssh::printable,
};

/// The languages offered, after that of the system.
const LANGUAGES: [(Language, &str); 3] = [
    (Language::English, "English"),
    (Language::French, "Français"),
    (Language::Spanish, "Español"),
];

/// The delegations offered, as listed.
const DELEGATIONS: [TicketDelegation; 2] =
    [TicketDelegation::Never, TicketDelegation::TrustedServers];

fn colour_text(colour: Colour) -> Text {
    match colour {
        Colour::Red => Text::ColourRed,
        Colour::Green => Text::ColourGreen,
        Colour::Yellow => Text::ColourYellow,
        Colour::Blue => Text::ColourBlue,
        Colour::Magenta => Text::ColourMagenta,
        Colour::Cyan => Text::ColourCyan,
    }
}

impl Dialog {
    /// The settings, as `settings` has them.
    pub fn settings_window(language: Language, settings: &Settings) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::Settings, language.text(Text::SettingsTitle))
            .field(label(Text::HistoryField), false)
            .field(label(Text::NotifyField), false)
            .field(label(Text::AuthorityField), false)
            .field(label(Text::LockField), false)
            .field(label(Text::AgentField), false)
            .buttons(
                language,
                &[
                    (Text::Save, Role::Accept),
                    (Text::HighlightedWords, Role::Highlights),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.write_field(0, &settings.history_lines.to_string());
        let after = settings.notify_after.map(|seconds| seconds.to_string());
        dialog.write_field(1, after.as_deref().unwrap_or_default());
        dialog.fields[1].hint = Some(label(Text::NotifyHint));
        let authority = settings.kerberos_ca_file.as_ref();
        let authority = authority.map(|file| file.display().to_string());
        dialog.write_field(2, authority.as_deref().unwrap_or_default());
        dialog.fields[2].picks_file = true;
        let lock = settings.lock_after.map(|minutes| minutes.to_string());
        dialog.write_field(3, lock.as_deref().unwrap_or_default());
        dialog.fields[3].hint = Some(label(Text::LockHint));
        dialog.write_field(4, settings.ssh_agent.as_deref().unwrap_or_default());
        dialog.fields[4].hint = Some(label(Text::AgentHint));

        let mut languages = vec![label(Text::SystemLanguage)];
        languages.extend(LANGUAGES.map(|(_, name)| name.to_owned()));
        let chosen = LANGUAGES
            .iter()
            .position(|(known, _)| Some(*known) == settings.language)
            .map_or(0, |rank| rank + 1);
        dialog = dialog.choosing(
            &label(Text::LanguageChoice),
            Key::Setting,
            languages,
            chosen,
        );
        let delegations = vec![label(Text::DelegationNever), label(Text::DelegationTrusted)];
        let chosen = DELEGATIONS
            .iter()
            .position(|known| *known == settings.ticket_delegation)
            .unwrap_or_default();
        dialog = dialog.choosing(
            &label(Text::DelegationChoice),
            Key::Setting,
            delegations,
            chosen,
        );
        if cfg!(target_os = "macos") {
            dialog.toggles = vec![Toggle {
                indent: 0,
                heading: None,
                detail: None,
                hint: None,
                label: label(Text::OptionMetaToggle),
                on: settings.option_as_meta,
            }];
        }
        dialog.body.push(label(Text::SettingsExplanation));
        dialog.language = Some(language);
        dialog
    }

    /// `base` with what the window of the settings holds. What cannot be
    /// understood is said in the window, and nothing is given.
    pub fn settings_form(&mut self, base: &Settings) -> Option<Settings> {
        let language = self.language?;
        let typed = |rank: usize| {
            self.fields
                .get(rank)
                .map_or_else(String::new, |field| field.input.text().trim().to_owned())
        };
        let (history, after, authority, lock) = (typed(0), typed(1), typed(2), typed(3));
        let agent = typed(4);
        if !crate::inventory::is_agent(&agent) {
            self.error = Some(language.organisation_error(&OrganisationError::BadAgent(agent)));
            return None;
        }
        let after = match after.as_str() {
            "" => Some(None),
            text => text.parse().ok().filter(|&seconds| seconds > 0).map(Some),
        };
        // Empty is never.
        let lock = match lock.as_str() {
            "" => Some(None),
            text => text.parse().ok().filter(|&minutes| minutes > 0).map(Some),
        };
        let (Ok(history_lines), Some(notify_after), Some(lock_after)) =
            (history.parse(), after, lock)
        else {
            self.error = Some(language.text(Text::NotANumber).to_owned());
            return None;
        };
        let chosen = |rank: usize| self.choices.get(rank).map_or(0, |choice| choice.chosen);
        Some(Settings {
            history_lines,
            language: chosen(0)
                .checked_sub(1)
                .and_then(|rank| LANGUAGES.get(rank))
                .map(|(language, _)| *language),
            // Elsewhere the window does not ask: what the file says is kept.
            option_as_meta: if self.toggles.is_empty() {
                base.option_as_meta
            } else {
                self.ticked(0)
            },
            ticket_delegation: DELEGATIONS
                .get(chosen(1))
                .copied()
                .unwrap_or(TicketDelegation::Never),
            kerberos_ca_file: Some(authority)
                .filter(|text| !text.is_empty())
                .map(PathBuf::from),
            notify_after,
            shell_marks: base.shell_marks,
            lock_after,
            highlight: base.highlight.clone(),
            ssh_agent: Some(agent).filter(|agent| !agent.is_empty()),
            // The list of fonts says it, not a field.
            font: base.font.clone(),
            font_size: base.font_size,
        })
    }

    /// The words highlighted in terminals, the one of rank `current` under the
    /// keyboard.
    pub fn highlights(language: Language, patterns: &[Pattern], current: usize) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::Highlights, language.text(Text::HighlightsTitle)).buttons(
            language,
            &[
                (Text::AddWord, Role::AddRule),
                (Text::EditWord, Role::EditRule),
                (Text::RemoveWord, Role::RemoveRule),
                (Text::Done, Role::Cancel),
            ],
        );
        let rows = patterns
            .iter()
            .enumerate()
            .map(|(rank, pattern)| {
                let colour = label(colour_text(pattern.colour));
                (rank as u64, vec![printable(&pattern.text), colour])
            })
            .collect();
        let headings = vec![label(Text::WordHeading), label(Text::ColourHeading)];
        let mut table = Table::new(language, headings, rows);
        table.select(current);
        dialog.table = Some(table);
        dialog.body.push(label(Text::HighlightsExplanation));
        dialog.language = Some(language);
        dialog.focus(Target::Table);
        dialog
    }

    /// The ranks of the words acted on.
    pub fn chosen_words(&self) -> Vec<usize> {
        self.table.as_ref().map_or_else(Vec::new, |table| {
            table.acted_on().into_iter().map(|id| id as usize).collect()
        })
    }

    /// A highlighted word being written, or `edited` anew.
    pub fn highlight_form(language: Language, edited: Option<&Pattern>) -> Self {
        let label = |text| language.text(text).to_owned();
        let title = match edited {
            Some(_) => Text::EditWordTitle,
            None => Text::AddWordTitle,
        };
        let mut dialog = Self::new(Kind::HighlightForm, language.text(title))
            .field(label(Text::WordHeading), false)
            .buttons(
                language,
                &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.fields[0].hint = Some(label(Text::WordHint));
        dialog.write_field(0, edited.map_or("", |pattern| &pattern.text));
        let colours = Colour::ALL.map(|colour| label(colour_text(colour)));
        let chosen = edited
            .and_then(|pattern| Colour::ALL.iter().position(|&c| c == pattern.colour))
            .unwrap_or_default();
        dialog = dialog.choosing(
            &label(Text::ColourHeading),
            Key::Setting,
            colours.to_vec(),
            chosen,
        );
        dialog.language = Some(language);
        dialog
    }

    /// The word written, when it can be highlighted.
    pub fn highlight_word(&mut self) -> Option<Pattern> {
        let language = self.language?;
        let text = self.fields.first()?.input.text().to_owned();
        let colour = *Colour::ALL.get(self.choices.first()?.chosen)?;
        let pattern = Pattern { text, colour };
        if patterns::check(std::slice::from_ref(&pattern)).is_err() {
            self.error = Some(language.text(Text::WordRefused).to_owned());
            return None;
        }
        Some(pattern)
    }
}
