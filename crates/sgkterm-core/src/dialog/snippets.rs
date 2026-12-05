// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dialogs of snippets: writing one, giving its variables, and confirming
//! what sending it would do.

use super::TagOrigin;
use super::{Dialog, Kind, Role, TagInput, Target, tags::Kept};
use crate::{
    i18n::{Language, Text},
    shortcuts::System,
    snippets::{NewSnippet, Sending, Snippets, Variable, Warning, fill, variables},
    ssh::printable,
    text_area::TextArea,
};

/// What stands for the value of a secret on screen, whatever its length.
const HIDDEN: &str = "••••••";

/// What a dialog of snippets works on.
#[derive(Debug, Clone)]
pub(super) enum State {
    /// A snippet being written; none yet designates a new one.
    Editing(Option<u64>),
    /// The variables of a text being given.
    Filling {
        text: String,
        variables: Vec<Variable>,
    },
}

impl Dialog {
    /// Writes a new snippet, or one of `snippets` anew.
    pub fn snippet_form(language: Language, id: Option<u64>, snippets: &Snippets) -> Self {
        let edited = id.and_then(|id| snippets.get(id));
        let title = match edited {
            Some(_) => Text::EditSnippetTitle,
            None => Text::NewSnippetTitle,
        };
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::SnippetForm, language.text(title))
            .field(label(Text::SnippetNameField), false)
            .field(label(Text::SnippetFolderField), false)
            .buttons(
                language,
                &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.snippet = Some(State::Editing(edited.map(|snippet| snippet.id)));
        let mut known: Vec<String> = Vec::new();
        for tag in snippets.all().iter().flat_map(|snippet| &snippet.tags) {
            if !known.iter().any(|kept| kept.eq_ignore_ascii_case(tag)) {
                known.push(tag.clone());
            }
        }
        known.sort_by_key(|tag| tag.to_lowercase());
        let none = Kept {
            origin: TagOrigin::Group,
            label: String::new(),
            tags: Vec::new(),
        };
        let chips = edited.map_or_else(Vec::new, |snippet| {
            snippet
                .tags
                .iter()
                .map(|tag| super::Chip {
                    name: tag.clone(),
                    partial: None,
                })
                .collect()
        });
        let mut tags = TagInput::new(language, language.text(Text::TagsLabel), chips, none, known);
        language
            .text(Text::TagsPlaceholder)
            .clone_into(&mut tags.placeholder);
        dialog.tags = Some(tags);
        let mut area = TextArea::default();
        if let Some(snippet) = edited {
            dialog.write_field(0, &snippet.name);
            dialog.write_field(1, &snippet.folder);
            area.preset(&snippet.text);
        }
        dialog.area = Some(area);
        dialog.area_label = Some(language.text(Text::SnippetTextLabel).to_owned());
        if let Some(folder) = dialog.fields.get_mut(1) {
            folder.hint = Some(label(Text::SnippetFolderHint));
        }
        let variables = language.keyed(Text::SnippetVariablesHint, System::here());
        dialog.body.push(variables);
        dialog
    }

    /// Keeps what the form of a snippet holds. When it cannot, nothing changes,
    /// the form says why and `false` is given.
    pub fn save_snippet(&mut self, language: Language, snippets: &mut Snippets) -> bool {
        let Some(State::Editing(id)) = &self.snippet else {
            return false;
        };
        let typed = |rank: usize| {
            self.fields
                .get(rank)
                .map_or_else(String::new, |field| field.input.text().to_owned())
        };
        let tags = match self
            .tags
            .as_ref()
            .map_or(Ok(Vec::new()), TagInput::finished)
        {
            Ok(chips) => chips.into_iter().map(|chip| chip.name).collect(),
            Err(problem) => {
                self.error = Some(problem);
                return false;
            }
        };
        let new = NewSnippet {
            name: typed(0),
            folder: typed(1),
            tags,
            text: self
                .area
                .as_ref()
                .map_or_else(String::new, |area| area.text().to_owned()),
        };
        let done = match id {
            Some(id) => snippets.update(*id, new),
            None => snippets.add(new).map(|_| ()),
        };
        match done {
            Ok(()) => true,
            Err(error) => {
                self.error = Some(language.snippet_error(error).to_owned());
                false
            }
        }
    }

    /// Asks for the variables of a snippet before it is sent, showing what will
    /// be.
    pub fn snippet_variables(language: Language, name: &str, text: &str, sending: Sending) -> Self {
        let send = match sending {
            Sending::Insert => Text::InsertButton,
            Sending::Execute => Text::ExecuteButton,
        };
        let variables = variables(text);
        let mut dialog = Self::new(Kind::SnippetVariables, &printable(name));
        for variable in &variables {
            dialog = dialog.field(variable.name.clone(), variable.secret);
        }
        let mut dialog = dialog.buttons(
            language,
            &[(send, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        for (rank, variable) in variables.iter().enumerate() {
            if let Some(default) = &variable.default {
                dialog.write_field(rank, default);
            }
        }
        dialog
            .body
            .push(language.text(Text::ValuesAsTyped).to_owned());
        dialog.snippet = Some(State::Filling {
            text: text.to_owned(),
            variables,
        });
        dialog.preview_values();
        dialog.focus(Target::Field(0));
        dialog
    }

    /// The text of the snippet with the values typed, secret ones hidden unless
    /// `revealed`.
    fn filled(&self, revealed: bool) -> Option<String> {
        let Some(State::Filling { text, variables }) = &self.snippet else {
            return None;
        };
        let values: Vec<(&str, &str)> = variables
            .iter()
            .zip(&self.fields)
            .map(|(variable, field)| {
                let typed = field.input.text();
                let value = if variable.secret && !revealed && !typed.is_empty() {
                    HIDDEN
                } else {
                    typed
                };
                (variable.name.as_str(), value)
            })
            .collect();
        Some(fill(text, &values))
    }

    /// Shows what the values typed so far would send.
    pub(super) fn preview_values(&mut self) {
        if let Some(shown) = self.filled(false) {
            self.preview = Some(shown);
        }
    }

    /// What to send, with the values typed.
    pub fn snippet_text(&self) -> String {
        self.filled(true).unwrap_or_default()
    }

    /// Asks before a text goes where it would do more than be written: `shown`
    /// is that text, secrets hidden.
    pub fn snippet_confirm(
        language: Language,
        shown: &str,
        warning: Warning,
        panes: usize,
        sensitive: &[String],
    ) -> Self {
        let mut dialog = Self::sync_paste(language, shown, panes, sensitive);
        dialog.kind = Kind::SnippetConfirm;
        if warning == Warning::WouldRun {
            language
                .text(Text::WouldRunTitle)
                .clone_into(&mut dialog.title);
            dialog
                .body
                .insert(0, language.text(Text::WouldRunExplanation).to_owned());
        }
        dialog
    }
}
