// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list where the user changes the shortcuts: a command is chosen, then the
//! next chord typed becomes its shortcut.

use crate::{
    i18n::{Language, Text},
    menu::Command,
    panel::{Panel, Row},
    shortcuts::{Chord, Refusal, Shortcuts, System},
};

#[derive(Debug, Clone, Default)]
enum Capture {
    #[default]
    Idle,
    /// A chord is awaited, after one that could not be used.
    Waiting(Option<(Chord, Refusal)>),
    /// A chord of another command was typed.
    Confirming(Chord, Command),
}

/// The commands and their shortcuts, one command selected.
#[derive(Debug, Clone)]
pub struct ShortcutList {
    /// The rows, in the order of [`Command::ALL`].
    pub list: Panel,
    capture: Capture,
    language: Language,
}

/// The name of a command, without what menus add after it.
fn name(command: Command, language: Language, system: System) -> &'static str {
    language
        .text(command.label_on(system))
        .trim_end_matches('…')
}

impl ShortcutList {
    /// The list on its first command.
    pub fn new(language: Language, shortcuts: &Shortcuts) -> Self {
        let mut list = Self {
            list: Panel::default(),
            capture: Capture::Idle,
            language,
        };
        list.refresh(shortcuts);
        list
    }

    /// Says anew the shortcuts of each command.
    pub fn refresh(&mut self, shortcuts: &Shortcuts) {
        let language = self.language;
        let rows = Command::ALL
            .into_iter()
            .map(|command| {
                let chords: Vec<String> = shortcuts
                    .of(command)
                    .iter()
                    .map(|chord| chord.shown(shortcuts.system(), language))
                    .collect();
                let mut detail = chords.join(", ");
                if detail.is_empty() {
                    detail = language.text(Text::NoShortcut).to_owned();
                }
                if shortcuts.changed(command) {
                    detail = format!("{detail} — {}", language.text(Text::ShortcutChanged));
                }
                let title = name(command, language, shortcuts.system()).to_owned();
                Row {
                    title,
                    detail,
                    group: None,
                }
            })
            .collect();
        self.list.replace(rows);
    }

    /// The command selected.
    pub fn command(&self) -> Option<Command> {
        Command::ALL.get(self.list.selected()?).copied()
    }

    /// Selects a command, giving up any change under way.
    pub fn choose(&mut self, rank: usize) {
        self.list.select(rank);
        self.capture = Capture::Idle;
    }

    /// Selects the following command, or the preceding one.
    pub fn walk(&mut self, forward: bool) {
        if forward {
            self.list.next();
        } else {
            self.list.previous();
        }
        self.capture = Capture::Idle;
    }

    /// Awaits the new shortcut of the command selected.
    pub fn capture(&mut self) {
        if self.command().is_some() {
            self.capture = Capture::Waiting(None);
        }
    }

    /// Whether a chord is awaited.
    pub fn waiting(&self) -> bool {
        matches!(self.capture, Capture::Waiting(_))
    }

    /// Whether taking a chord from another command waits to be confirmed.
    pub fn confirming(&self) -> bool {
        matches!(self.capture, Capture::Confirming(..))
    }

    /// Gives up the change under way.
    pub fn cancel(&mut self) {
        self.capture = Capture::Idle;
    }

    /// Takes a chord typed while one is awaited or a question asked; says
    /// whether the shortcuts changed. Escape gives up, Return confirms, and
    /// Backspace alone removes the shortcut.
    pub fn typed(&mut self, chord: Chord, shortcuts: &mut Shortcuts) -> bool {
        let Some(command) = self.command() else {
            return false;
        };
        let plain = |key: &str| chord.is_plain() && chord.key == key;
        match &self.capture {
            Capture::Idle => return false,
            _ if plain("escape") => {
                self.cancel();
                return false;
            }
            Capture::Confirming(asked, _) if plain("enter") => {
                let asked = asked.clone();
                return self.give(command, asked, shortcuts);
            }
            Capture::Waiting(_) if plain("backspace") || plain("delete") => {
                self.clear(shortcuts);
                return true;
            }
            _ => {}
        }
        if let Some(refusal) = shortcuts.refusal(&chord) {
            self.capture = Capture::Waiting(Some((chord, refusal)));
            return false;
        }
        if let Some(holder) = shortcuts.holder(&chord, command) {
            self.capture = Capture::Confirming(chord, holder);
            return false;
        }
        self.give(command, chord, shortcuts)
    }

    fn give(&mut self, command: Command, chord: Chord, shortcuts: &mut Shortcuts) -> bool {
        self.capture = Capture::Idle;
        // Only chords that may be given reach here.
        let given = shortcuts.assign(command, chord).is_ok();
        self.refresh(shortcuts);
        given
    }

    /// Removes the shortcut of the command selected.
    pub fn clear(&mut self, shortcuts: &mut Shortcuts) {
        self.cancel();
        if let Some(command) = self.command() {
            shortcuts.clear(command);
            self.refresh(shortcuts);
        }
    }

    /// Gives the command selected its defaults back.
    pub fn reset(&mut self, shortcuts: &mut Shortcuts) {
        self.cancel();
        if let Some(command) = self.command() {
            shortcuts.reset(command);
            self.refresh(shortcuts);
        }
    }

    /// Gives every command its defaults back.
    pub fn reset_all(&mut self, shortcuts: &mut Shortcuts) {
        self.cancel();
        shortcuts.reset_all();
        self.refresh(shortcuts);
    }

    /// What to say about the change under way.
    pub fn message(&self, shortcuts: &Shortcuts) -> Option<String> {
        let language = self.language;
        let system = shortcuts.system();
        Some(match &self.capture {
            Capture::Idle => return None,
            Capture::Waiting(None) => {
                language.press_a_shortcut(name(self.command()?, language, system))
            }
            Capture::Waiting(Some((chord, refusal))) => {
                language.shortcut_refused(&chord.shown(system, language), *refusal, system)
            }
            Capture::Confirming(chord, holder) => language.shortcut_taken(
                &chord.shown(system, language),
                name(*holder, language, system),
            ),
        })
    }
}
