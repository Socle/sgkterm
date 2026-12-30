// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcuts of the commands: the defaults of each system, adapted to the
//! keyboard, the changes the user makes and their file.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{self, Read},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{files, i18n::Language, inventory::LoadError, menu::Command, tabs};

/// The version of the file.
const VERSION: u32 = 1;
/// A larger file is something else.
const LARGEST: u64 = 64 * 1024;

/// The keys known by a name rather than by what they type.
const NAMED: [(&str, &str, &str); 14] = [
    ("left", "←", "←"),
    ("right", "→", "→"),
    ("up", "↑", "↑"),
    ("down", "↓", "↓"),
    ("tab", "⇥", "Tab"),
    ("enter", "↩", "Enter"),
    ("escape", "⎋", "Escape"),
    ("backspace", "⌫", "Backspace"),
    ("delete", "⌦", "Delete"),
    ("space", "␣", "Space"),
    ("home", "↖", "Home"),
    ("end", "↘", "End"),
    ("pageup", "⇞", "PageUp"),
    ("pagedown", "⇟", "PageDown"),
];

/// What a Linux desktop calls a modifier or a named key, in the languages whose
/// keyboards print another word than English ones.
fn translated(word: &'static str, language: Language) -> &'static str {
    let (french, spanish) = match word {
        "Shift+" => ("Maj+", "Mayús+"),
        "Enter" => ("Entrée", "Intro"),
        "Escape" => ("Échap", "Esc"),
        "Backspace" => ("Retour arrière", "Retroceso"),
        "Delete" => ("Suppr", "Supr"),
        "Space" => ("Espace", "Espacio"),
        "Home" => ("Début", "Inicio"),
        "End" => ("Fin", "Fin"),
        "PageUp" => ("Page préc.", "RePág"),
        "PageDown" => ("Page suiv.", "AvPág"),
        _ => return word,
    };
    match language {
        Language::English => word,
        Language::French => french,
        Language::Spanish => spanish,
    }
}

/// The way a system writes shortcuts and lets them be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// macOS, where Command belongs to the application.
    Mac,
    /// Linux, where the program of a terminal keeps Control alone.
    Linux,
}

impl System {
    /// The one SGKterm was built for.
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

/// A key and the modifiers held with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    /// Control.
    pub control: bool,
    /// Option, or Alt.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
    /// Command, or Super.
    pub command: bool,
    /// The name of the key, or what it types.
    pub key: String,
}

/// The rank of a function key.
fn function_key(key: &str) -> Option<u8> {
    let rank: u8 = key.strip_prefix('f')?.parse().ok()?;
    ((1..=20).contains(&rank) && key == format!("f{rank}")).then_some(rank)
}

/// Whether a text names a key.
fn is_key(key: &str) -> bool {
    let mut characters = key.chars();
    match (characters.next(), characters.next()) {
        (Some(only), None) => !only.is_whitespace() && !only.is_control(),
        _ => NAMED.iter().any(|(name, ..)| *name == key) || function_key(key).is_some(),
    }
}

impl Chord {
    /// Reads a chord written as `ctrl-alt-shift-cmd-key`, the modifiers in any
    /// order.
    pub fn parse(text: &str) -> Option<Self> {
        let mut chord = Self {
            control: false,
            alt: false,
            shift: false,
            command: false,
            key: String::new(),
        };
        let mut rest = text;
        loop {
            let held = [
                ("ctrl-", &mut chord.control),
                ("alt-", &mut chord.alt),
                ("shift-", &mut chord.shift),
                ("cmd-", &mut chord.command),
            ]
            .into_iter()
            .find_map(|(prefix, held)| Some((rest.strip_prefix(prefix)?, held)));
            let Some((after, held)) = held else {
                break;
            };
            *held = true;
            rest = after;
        }
        // The name of a modifier alone is no key.
        is_key(rest).then(|| {
            rest.clone_into(&mut chord.key);
            chord
        })
    }

    /// Whether no modifier is held.
    pub fn is_plain(&self) -> bool {
        !(self.control || self.alt || self.shift || self.command)
    }

    /// The chord as the menus of a system write it.
    pub fn shown(&self, system: System, language: Language) -> String {
        let named = NAMED.iter().find(|(name, ..)| *name == self.key);
        let key = match (named, system) {
            (Some((_, symbol, _)), System::Mac) => (*symbol).to_owned(),
            (Some((.., word)), System::Linux) => translated(word, language).to_owned(),
            (None, _) if function_key(&self.key).is_some() => self.key.to_uppercase(),
            // Only the letters of the Latin alphabet are printed in capitals.
            (None, _) => self.key.to_ascii_uppercase(),
        };
        let held = [
            (self.control, "⌃", "Ctrl+"),
            (self.alt, "⌥", "Alt+"),
            (self.shift, "⇧", "Shift+"),
            (self.command, "⌘", "Super+"),
        ];
        let mut shown: String = held
            .iter()
            .filter(|(on, ..)| *on)
            .map(|(_, symbol, word)| match system {
                System::Mac => *symbol,
                System::Linux => translated(word, language),
            })
            .collect();
        shown.push_str(&key);
        shown
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.control, "ctrl-"),
            (self.alt, "alt-"),
            (self.shift, "shift-"),
            (self.command, "cmd-"),
        ] {
            if on {
                out.write_str(name)?;
            }
        }
        out.write_str(&self.key)
    }
}

/// Why a chord cannot be a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The programs of the terminals would lose what it types.
    Modifier,
    /// The tabs or the lists use it.
    Reserved,
}

/// What each command has on a system before any change, the one menus show
/// first.
fn defaults(command: Command, system: System) -> &'static [&'static str] {
    use Command as C;
    let (mac, linux): (&[&str], &[&str]) = match command {
        C::NewTab => (&["cmd-t"], &["ctrl-shift-t"]),
        C::QuickConnect => (&["cmd-n"], &["ctrl-shift-n"]),
        C::CloseTab => (&["shift-cmd-w"], &["ctrl-alt-shift-w"]),
        // Braces need Option on French and Spanish keyboards.
        C::NextTab => (
            &["alt-cmd-right", "ctrl-tab", "cmd-}"],
            &["ctrl-pagedown", "ctrl-tab"],
        ),
        C::PreviousTab => (
            &["alt-cmd-left", "ctrl-shift-tab", "cmd-{"],
            &["ctrl-pageup", "ctrl-shift-tab"],
        ),
        C::SaveWorkspace | C::BalancePanes => (&[], &[]),
        C::SplitColumns => (&["cmd-d"], &["ctrl-shift-d"]),
        C::SplitRows => (&["shift-cmd-d"], &["ctrl-shift-e"]),
        C::PaneToTab => (&["alt-cmd-t"], &["ctrl-alt-shift-d"]),
        C::ClosePane => (&["cmd-w"], &["ctrl-shift-w"]),
        C::PaneLeft => (&["ctrl-cmd-left"], &["ctrl-shift-left"]),
        C::PaneRight => (&["ctrl-cmd-right"], &["ctrl-shift-right"]),
        C::PaneUp => (&["ctrl-cmd-up"], &["ctrl-shift-up"]),
        C::PaneDown => (&["ctrl-cmd-down"], &["ctrl-shift-down"]),
        C::ToggleSync => (&["shift-cmd-i"], &["ctrl-shift-i"]),
        C::TogglePane => (&["alt-cmd-i"], &["ctrl-alt-shift-i"]),
        C::Palette => (&["cmd-k"], &["ctrl-shift-p"]),
        C::ShowServers => (&["cmd-o"], &["ctrl-shift-o"]),
        C::ShowWorkspaces => (&["shift-cmd-o"], &["ctrl-alt-shift-o"]),
        C::ShowSnippets => (&["shift-cmd-s"], &["ctrl-shift-s"]),
        // Chosen from a menu, or given a shortcut by the user.
        C::ShareWithAgent | C::ShareTabWithAgent | C::SelectionToAgent => (&[], &[]),
        C::ShowTunnels => (&["shift-cmd-t"], &["ctrl-alt-shift-t"]),
        C::ShowFiles => (&["shift-cmd-f"], &["ctrl-alt-shift-f"]),
        C::Copy => (&["cmd-c"], &["ctrl-shift-c"]),
        C::Cut => (&["cmd-x"], &["ctrl-shift-x"]),
        C::Paste => (&["cmd-v"], &["ctrl-shift-v"]),
        C::Find => (&["cmd-f"], &["ctrl-shift-f"]),
        C::FindOlder => (&["cmd-g"], &["ctrl-shift-g"]),
        C::FindNewer => (&["shift-cmd-g"], &["ctrl-alt-g"]),
        C::PreviousCommand => (&["cmd-up"], &["ctrl-shift-pageup"]),
        C::NextCommand => (&["cmd-down"], &["ctrl-shift-pagedown"]),
        C::CopyOutput => (&["shift-cmd-c"], &["ctrl-alt-shift-c"]),
        C::CopyCommand => (&["alt-cmd-c"], &["ctrl-alt-shift-x"]),
        // Command-plus is written with the key that types the plus, or without
        // Shift on a keyboard that has it apart.
        C::TextLarger => (&["cmd-+", "cmd-="], &["ctrl-shift-+", "ctrl-shift-="]),
        C::TextSmaller => (&["cmd--"], &["ctrl-shift--", "ctrl-shift-_"]),
        C::TextUsual => (&["cmd-0"], &["ctrl-shift-0"]),
        C::ShowVault
        | C::LockVault
        | C::ShowKeys
        | C::Themes
        | C::Fonts
        | C::KerberosConfiguration => (&[], &[]),
        // Command-comma opens the settings of any application of macOS.
        C::Settings => (&["cmd-,"], &["ctrl-alt-,"]),
        C::ChangeMasterPassword | C::ReplaceVault => (&[], &[]),
        // Those of macOS; a Linux desktop has its own for its windows.
        C::Hide => (&["cmd-h"], &[]),
        C::HideOthers => (&["alt-cmd-h"], &[]),
        C::Minimize => (&["cmd-m"], &[]),
        // Shift-Command-W closes a tab here; the window has no shortcut on a
        // Mac. A Linux desktop closes windows with Alt-F4.
        C::CloseWindow => (&[], &["alt-f4"]),
        // The shortcut each system gives it: Control-Command-F on a Mac, F11 on
        // a Linux desktop.
        C::ToggleFullScreen => (&["ctrl-cmd-f"], &["f11"]),
        C::About | C::ShowAll | C::Zoom | C::ShowLogs | C::Diagnose | C::Summary | C::Reconnect => {
            (&[], &[])
        }
        C::CheckForUpdates | C::AutomaticUpdates => (&[], &[]),
        C::ShowTicket => (&["shift-cmd-k"], &["ctrl-shift-k"]),
        C::Shortcuts => (&["alt-cmd-,"], &["ctrl-alt-shift-k"]),
        C::Quit => (&["cmd-q"], &["ctrl-shift-q"]),
    };
    match system {
        System::Mac => mac,
        System::Linux => linux,
    }
}

/// What the user changed on one system, as written.
type Table = BTreeMap<String, Vec<String>>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    macos: Table,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    linux: Table,
}

/// The shortcuts in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcuts {
    system: System,
    /// The commands whose shortcuts the user chose.
    changed: BTreeMap<Command, Vec<Chord>>,
    /// What the keyboard types where a United States one types some signs.
    layout: BTreeMap<char, char>,
    /// The changes of the other system, kept as they were read.
    elsewhere: Table,
}

impl Shortcuts {
    /// The defaults of a system.
    pub fn new(system: System) -> Self {
        Self {
            system,
            changed: BTreeMap::new(),
            layout: BTreeMap::new(),
            elsewhere: Table::new(),
        }
    }

    /// The system whose shortcuts these are.
    pub fn system(&self) -> System {
        self.system
    }

    /// Moves the defaults to where the keyboard types them: `layout` gives what
    /// it types where a United States one types a character.
    pub fn follow_layout(&mut self, layout: BTreeMap<char, char>) {
        self.layout = layout;
    }

    fn adapted_defaults(&self, command: Command) -> Vec<Chord> {
        defaults(command, self.system)
            .iter()
            .filter_map(|text| Chord::parse(text))
            .map(|mut chord| {
                let mut characters = chord.key.chars();
                if let (Some(only), None) = (characters.next(), characters.next())
                    && let Some(&typed) = self.layout.get(&only)
                {
                    chord.key = typed.to_string();
                }
                chord
            })
            .collect()
    }

    /// The shortcuts of a command, the one menus show first.
    pub fn of(&self, command: Command) -> Vec<Chord> {
        self.changed
            .get(&command)
            .cloned()
            .unwrap_or_else(|| self.adapted_defaults(command))
    }

    /// Whether the user chose the shortcuts of a command.
    pub fn changed(&self, command: Command) -> bool {
        self.changed.contains_key(&command)
    }

    /// Another command than `except` having a chord.
    pub fn holder(&self, chord: &Chord, except: Command) -> Option<Command> {
        Command::ALL
            .into_iter()
            .find(|&command| command != except && self.of(command).contains(chord))
    }

    /// Why a chord cannot be given to a command.
    pub fn refusal(&self, chord: &Chord) -> Option<Refusal> {
        if chord.key == "escape" {
            return Some(Refusal::Reserved);
        }
        let function = function_key(&chord.key).is_some();
        let allowed = function
            || chord.command
            || match self.system {
                System::Mac => chord.control && chord.key == "tab",
                System::Linux => {
                    chord.control
                        && (chord.shift
                            || chord.alt
                            || ["tab", "pageup", "pagedown"].contains(&chord.key.as_str()))
                }
            };
        if !allowed {
            return Some(Refusal::Modifier);
        }
        let only_command = chord.command && !chord.control && !chord.alt;
        let rank = tabs::rank_of_key(&chord.key, |us| self.layout.get(&us).copied());
        // The keys the lists read themselves, which a command would take.
        let listed = self.system == System::Mac
            && !chord.shift
            && ["enter", "e", "backspace", "a"].contains(&chord.key.as_str());
        (only_command && (rank.is_some() || listed)).then_some(Refusal::Reserved)
    }

    /// Sets the shortcuts of a command, forgetting a choice that is none.
    fn set(&mut self, command: Command, chords: Vec<Chord>) {
        if chords == self.adapted_defaults(command) {
            self.changed.remove(&command);
        } else {
            self.changed.insert(command, chords);
        }
    }

    /// Takes a chord from every other command than `except`.
    fn release(&mut self, chord: &Chord, except: Command) {
        while let Some(holder) = self.holder(chord, except) {
            let mut left = self.of(holder);
            left.retain(|own| own != chord);
            self.set(holder, left);
        }
    }

    /// Gives a command this shortcut in place of those it had, taking it from
    /// the command that had it.
    pub fn assign(&mut self, command: Command, chord: Chord) -> Result<(), Refusal> {
        if let Some(refusal) = self.refusal(&chord) {
            return Err(refusal);
        }
        self.release(&chord, command);
        self.set(command, vec![chord]);
        Ok(())
    }

    /// Leaves a command without a shortcut.
    pub fn clear(&mut self, command: Command) {
        self.set(command, Vec::new());
    }

    /// Gives a command its defaults back, taking them from who had them.
    pub fn reset(&mut self, command: Command) {
        self.changed.remove(&command);
        for chord in self.adapted_defaults(command) {
            self.release(&chord, command);
        }
    }

    /// Gives every command its defaults back.
    pub fn reset_all(&mut self) {
        self.changed.clear();
    }

    /// Reads the changes of a system; the absence of the file gives none. A file
    /// that cannot be read, or comes from a newer version, is an error: it must
    /// not be written over.
    pub fn load(file: &Path, system: System) -> Result<Self, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let damaged = |reason: &str| LoadError::Damaged(reason.to_owned());
        let mut shortcuts = Self::new(system);
        let mut content = String::new();
        match fs::File::open(file) {
            Ok(opened) => {
                let length = opened
                    .take(LARGEST + 1)
                    .read_to_string(&mut content)
                    .map_err(unreadable)?;
                if length as u64 > LARGEST {
                    return Err(damaged("the file is too large"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(shortcuts),
            Err(error) => return Err(unreadable(error)),
        }
        let wrong = |error: toml::de::Error| LoadError::Damaged(error.message().to_owned());
        // A newer file may hold what this version cannot even read.
        let table: toml::Table = toml::from_str(&content).map_err(wrong)?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        if version.is_some_and(|version| version > i64::from(VERSION)) {
            return Err(LoadError::Newer);
        }
        let stored: Stored = toml::from_str(&content).map_err(wrong)?;
        if stored.version != VERSION {
            return Err(damaged("unknown version"));
        }
        let (own, elsewhere) = match system {
            System::Mac => (stored.macos, stored.linux),
            System::Linux => (stored.linux, stored.macos),
        };
        shortcuts.elsewhere = elsewhere;
        for (name, chords) in own {
            let command = Command::ALL
                .into_iter()
                .find(|command| command.id() == name)
                .ok_or_else(|| damaged("an unknown command"))?;
            let chords = chords
                .iter()
                .map(|text| Chord::parse(text).filter(|chord| shortcuts.refusal(chord).is_none()))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| damaged("a shortcut cannot be used"))?;
            shortcuts.changed.insert(command, chords);
        }
        Ok(shortcuts)
    }

    /// Writes the file, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let own: Table = self
            .changed
            .iter()
            .map(|(command, chords)| {
                let chords = chords.iter().map(Chord::to_string).collect();
                (command.id().to_owned(), chords)
            })
            .collect();
        let (macos, linux) = match self.system {
            System::Mac => (own, self.elsewhere.clone()),
            System::Linux => (self.elsewhere.clone(), own),
        };
        let stored = Stored {
            version: VERSION,
            macos,
            linux,
        };
        let text = toml::to_string(&stored).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }
}
