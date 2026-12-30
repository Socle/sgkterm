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
    settings_page::Category,
    ssh::printable,
};

/// A box of the page, ticked or not.
fn toggle(label: String, on: bool) -> Toggle {
    Toggle {
        indent: 0,
        heading: None,
        detail: None,
        hint: None,
        label,
        on,
    }
}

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
    /// The page of the settings of `category`, as `settings` has them. Pages that
    /// hold no field (the appearance and the keyboard have their own lists) are
    /// empty forms.
    pub fn settings_page(language: Language, category: Category, settings: &Settings) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::SettingsPage(category), language.text(category.text()));
        match category {
            Category::General => {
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
                dialog.body.push(label(Text::LanguageExplanation));
            }
            Category::Terminal => {
                dialog = dialog
                    .field(label(Text::HistoryField), false)
                    .field(label(Text::NotifyField), false)
                    .field(label(Text::NotifySshField), false);
                dialog.write_field(0, &settings.history_lines.to_string());
                let after = settings.notify_after.map(|seconds| seconds.to_string());
                dialog.write_field(1, after.as_deref().unwrap_or_default());
                dialog.fields[1].hint = Some(label(Text::NotifyHint));
                let ssh = settings.notify_after_ssh.map(|seconds| seconds.to_string());
                dialog.write_field(2, ssh.as_deref().unwrap_or_default());
                dialog.fields[2].hint = Some(label(Text::NotifySshHint));
                dialog
                    .toggles
                    .push(toggle(label(Text::ShellMarksToggle), settings.shell_marks));
                let mut follow =
                    toggle(label(Text::FollowServersToggle), settings.follows_servers());
                follow.hint = Some(label(Text::FollowServersHint));
                dialog.toggles.push(follow);
                if cfg!(target_os = "macos") {
                    dialog.toggles.push(toggle(
                        label(Text::OptionMetaToggle),
                        settings.option_as_meta,
                    ));
                }
                dialog.body.push(label(Text::HistoryExplanation));
            }
            Category::Security => {
                dialog = dialog.field(label(Text::LockField), false);
                let lock = settings.lock_after.map(|minutes| minutes.to_string());
                dialog.write_field(0, lock.as_deref().unwrap_or_default());
                dialog.fields[0].hint = Some(label(Text::LockHint));
                let delegations =
                    vec![label(Text::DelegationNever), label(Text::DelegationTrusted)];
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
            }
            Category::Kerberos => {
                dialog = dialog.field(label(Text::AuthorityField), false);
                let authority = settings.kerberos_ca_file.as_ref();
                let authority = authority.map(|file| file.display().to_string());
                dialog.write_field(0, authority.as_deref().unwrap_or_default());
                dialog.fields[0].picks_file = true;
            }
            Category::Advanced => {
                dialog = dialog.field(label(Text::AgentField), false);
                dialog.write_field(0, settings.ssh_agent.as_deref().unwrap_or_default());
                dialog.fields[0].hint = Some(label(Text::AgentHint));
            }
            Category::Appearance | Category::Keyboard | Category::Agents => {}
        }
        if !matches!(
            category,
            Category::Appearance | Category::Keyboard | Category::Agents
        ) {
            dialog = dialog.buttons(language, &[(Text::Save, Role::Accept)]);
        }
        dialog.language = Some(language);
        if !matches!(
            category,
            Category::Appearance | Category::Keyboard | Category::Agents
        ) {
            dialog.kept();
        }
        dialog
    }

    /// `base` with what the page holds. What cannot be understood is said in the
    /// page, and nothing is given.
    pub fn settings_form(&mut self, base: &Settings) -> Option<Settings> {
        let language = self.language?;
        let Kind::SettingsPage(category) = self.kind else {
            return None;
        };
        let typed = |rank: usize| {
            self.fields
                .get(rank)
                .map_or_else(String::new, |field| field.input.text().trim().to_owned())
        };
        let mut settings = base.clone();
        match category {
            Category::General => {
                let chosen = self.choices.first().map_or(0, |choice| choice.chosen);
                settings.language = chosen
                    .checked_sub(1)
                    .and_then(|rank| LANGUAGES.get(rank))
                    .map(|(language, _)| *language);
            }
            Category::Terminal => {
                let wait = |rank| match typed(rank).as_str() {
                    "" => Some(None),
                    text => text.parse().ok().filter(|&seconds| seconds > 0).map(Some),
                };
                let (Ok(history_lines), Some(notify_after), Some(notify_after_ssh)) =
                    (typed(0).parse(), wait(1), wait(2))
                else {
                    self.error = Some(language.text(Text::NotANumber).to_owned());
                    return None;
                };
                settings.history_lines = history_lines;
                settings.notify_after = notify_after;
                settings.notify_after_ssh = notify_after_ssh;
                settings.shell_marks = self.ticked(0);
                // Left as shown, what the file says is kept.
                if self.ticked(1) != base.follows_servers() {
                    settings.follow_server_commands = Some(self.ticked(1));
                }
                // Elsewhere the page does not ask: what the file says is kept.
                if cfg!(target_os = "macos") {
                    settings.option_as_meta = self.ticked(2);
                }
            }
            Category::Security => {
                // Empty is never.
                let lock = match typed(0).as_str() {
                    "" => Some(None),
                    text => text.parse().ok().filter(|&minutes| minutes > 0).map(Some),
                };
                let Some(lock_after) = lock else {
                    self.error = Some(language.text(Text::NotANumber).to_owned());
                    return None;
                };
                settings.lock_after = lock_after;
                let chosen = self.choices.first().map_or(0, |choice| choice.chosen);
                settings.ticket_delegation = DELEGATIONS
                    .get(chosen)
                    .copied()
                    .unwrap_or(TicketDelegation::Never);
            }
            Category::Kerberos => {
                settings.kerberos_ca_file = Some(typed(0))
                    .filter(|text| !text.is_empty())
                    .map(PathBuf::from);
            }
            Category::Advanced => {
                let agent = typed(0);
                if !crate::inventory::is_agent(&agent) {
                    self.error =
                        Some(language.organisation_error(&OrganisationError::BadAgent(agent)));
                    return None;
                }
                settings.ssh_agent = Some(agent).filter(|agent| !agent.is_empty());
            }
            Category::Appearance | Category::Keyboard | Category::Agents => {}
        }
        Some(settings)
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
