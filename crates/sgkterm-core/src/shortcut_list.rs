// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list where the user changes the shortcuts: a command is chosen, then the
//! next chord typed becomes its shortcut.

use crate::{
    i18n::{Language, Text},
    menu::{APPLICATION, Command, SECTIONS},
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
    /// The rows, by category, in the order of the menus.
    pub list: Panel,
    /// Every command with its category and its row, whatever is searched.
    all: Vec<(Text, Command, Row)>,
    /// The commands of `list` with their category, in the same order.
    shown: Vec<(Text, Command)>,
    /// What is searched: every word must be in the name or the shortcuts.
    query: String,
    capture: Capture,
    language: Language,
}

/// Every command under the menu that holds it, the menu of the application
/// last, with those no menu holds.
fn categories() -> Vec<(Text, Command)> {
    let mut listed: Vec<(Text, Command)> = [
        Text::TabMenu,
        Text::PaneMenu,
        Text::EditMenu,
        Text::ViewMenu,
        Text::SecurityMenu,
        Text::ToolsMenu,
        Text::WindowMenu,
    ]
    .into_iter()
    .flat_map(|menu| {
        SECTIONS
            .iter()
            .filter(move |(name, _)| *name == menu)
            .flat_map(move |(_, groups)| groups.iter().copied().flatten())
            .map(move |&command| (menu, command))
    })
    .collect();
    let application = APPLICATION.iter().copied().flatten().copied();
    for command in application.chain(Command::ALL) {
        if !listed.iter().any(|&(_, own)| own == command) {
            listed.push((Text::ApplicationMenu, command));
        }
    }
    listed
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
            all: Vec::new(),
            shown: Vec::new(),
            query: String::new(),
            capture: Capture::Idle,
            language,
        };
        list.refresh(shortcuts);
        list
    }

    /// Says anew the shortcuts of each command.
    pub fn refresh(&mut self, shortcuts: &Shortcuts) {
        let language = self.language;
        self.all = categories()
            .into_iter()
            .map(|(category, command)| {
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
                (
                    category,
                    command,
                    Row {
                        title,
                        detail,
                        group: None,
                    },
                )
            })
            .collect();
        self.filter();
    }

    /// Keeps the rows that have every word searched, the command selected
    /// staying selected when it is still there.
    fn filter(&mut self) {
        let before = self.command();
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let (shown, rows): (Vec<(Text, Command)>, Vec<Row>) = self
            .all
            .iter()
            .filter(|(category, _, row)| {
                let category = self.language.text(*category);
                let said = format!("{category} {} {}", row.title, row.detail).to_lowercase();
                words.iter().all(|word| said.contains(word))
            })
            .map(|(category, command, row)| ((*category, *command), row.clone()))
            .unzip();
        self.shown = shown;
        self.list.replace(rows);
        if let Some(rank) = before.and_then(|c| self.shown.iter().position(|&(_, own)| own == c)) {
            self.list.select(rank);
        } else {
            self.list.select(0);
        }
    }

    /// The category that starts at this row, if one does.
    pub fn heading(&self, rank: usize) -> Option<&'static str> {
        let category = self.shown.get(rank)?.0;
        let before = rank.checked_sub(1).map(|before| self.shown[before].0);
        (before != Some(category)).then(|| self.language.text(category))
    }

    /// What is searched.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Searches the commands by name, category or shortcut, giving up any change
    /// under way.
    pub fn search(&mut self, query: &str, _: &Shortcuts) {
        self.capture = Capture::Idle;
        query.clone_into(&mut self.query);
        self.filter();
    }

    /// Adds a letter to the search.
    pub fn type_char(&mut self, letter: char, shortcuts: &Shortcuts) {
        let mut query = self.query.clone();
        query.push(letter);
        self.search(&query, shortcuts);
    }

    /// Takes the last letter off the search.
    pub fn erase(&mut self, shortcuts: &Shortcuts) {
        let mut query = self.query.clone();
        query.pop();
        self.search(&query, shortcuts);
    }

    /// The command selected.
    pub fn command(&self) -> Option<Command> {
        self.shown
            .get(self.list.selected()?)
            .map(|&(_, command)| command)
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
