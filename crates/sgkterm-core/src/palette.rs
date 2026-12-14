// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command palette, without its drawing: one search over the commands, the
//! folders and tags, the servers, the workspaces, the snippets, the tunnels and
//! the themes.
//!
//! The palette only says what was chosen: nothing runs until the window acts on
//! it, and it never sends a snippet nor starts a tunnel.

use crate::{
    dialog::TextField,
    i18n::{Language, Text},
    inventory::{Catalog, Group, searched},
    menu::{Command, TerminalPlace},
    panel::{Row, workspace_rows},
    shortcuts::Shortcuts,
    snippets::Snippet,
    ssh::printable,
    themes::NamedTheme,
    tunnel_list::{Offered, TunnelList},
    tunnels::TunnelKey,
    workspaces::Workspace,
};

/// The most lines shown at once.
pub const SHOWN: usize = 100;

/// What a line stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A command, to run.
    Command(Command),
    /// A server, by its designation, to open.
    Server(String),
    /// A server, to open with an identity other than its default one.
    ServerAs {
        /// The server, by its designation.
        server: String,
        /// The identity.
        identity: String,
    },
    /// Every server of a folder or of a tag, to open together.
    Group(Group),
    /// A workspace, by its name, to open.
    Workspace(String),
    /// A snippet, to show on the list of snippets.
    Snippet(u64),
    /// A tunnel, to show on the list of tunnels.
    Tunnel(TunnelKey),
    /// A theme, to show on the choice of themes.
    Theme(String),
}

/// What the palette is drawn from.
pub struct Sources<'a> {
    /// The shortcuts, said beside their commands.
    pub shortcuts: &'a Shortcuts,
    /// What the focused terminal holds, which decides the commands offered.
    pub place: TerminalPlace,
    /// The servers.
    pub catalog: &'a Catalog,
    /// The workspaces kept.
    pub workspaces: &'a [Workspace],
    /// The snippets kept.
    pub snippets: &'a [Snippet],
    /// The tunnels offered.
    pub tunnels: &'a [Offered],
    /// The themes.
    pub themes: &'a [NamedTheme],
    /// Whether new versions are searched for on its own; none for a build that
    /// cannot update itself.
    pub updates: Option<bool>,
}

struct Line {
    target: Target,
    row: Row,
    /// The name, as words are looked for in it.
    name: String,
    /// Everything words may be found in.
    text: String,
}

impl Line {
    /// A line of a kind: its name, what is said of it, and what else is looked
    /// into.
    fn new(target: Target, title: &str, detail: &str, kind: &str, more: &str) -> Self {
        let row = Row {
            title: printable(title),
            detail: printable(detail),
            group: None,
        };
        let name = row.title.to_lowercase();
        let text = [&row.title, &row.detail, kind, more]
            .join("\n")
            .to_lowercase();
        Self {
            target,
            row,
            name,
            text,
        }
    }

    /// How close the line is to what is typed, the closest being the least.
    fn distance(&self, typed: &str, words: &[&str]) -> u8 {
        let starts_a_word = |word: &str| {
            self.name
                .split(|c: char| !c.is_alphanumeric())
                .any(|part| part.starts_with(word))
        };
        if self.name.starts_with(typed) {
            0
        } else if words.iter().all(|word| starts_a_word(word)) {
            1
        } else if words.iter().all(|word| self.name.contains(word)) {
            2
        } else {
            3
        }
    }
}

/// Whether a command has something to act on from a terminal.
fn applies(command: Command, sources: &Sources) -> bool {
    let place = sources.place;
    match command {
        Command::CheckForUpdates | Command::AutomaticUpdates => sources.updates.is_some(),
        // Itself, and what only a text being written has.
        Command::Palette | Command::Cut => false,
        Command::Copy => place.selection,
        Command::PaneToTab | Command::BalancePanes => place.shared,
        Command::TogglePane => place.synchronized.is_some(),
        Command::Reconnect => place.ended,
        Command::Diagnose => place.remote,
        Command::Summary => place.remote && place.ready,
        Command::ShowFiles => !place.shared,
        _ => true,
    }
}

fn lines(language: Language, sources: &Sources) -> Vec<Line> {
    let kind = |text| language.text(text);
    // The kind, then what is known of the thing.
    let said = |kind: &str, known: &str| match known {
        "" => kind.to_owned(),
        known => format!("{kind} · {known}"),
    };
    let commands = Command::ALL
        .into_iter()
        .filter(|&command| applies(command, sources))
        .map(|command| {
            // Beside a command that turns something on and off, whether it is
            // on; beside the others, their shortcut.
            let beside = if command == Command::AutomaticUpdates && sources.updates == Some(true) {
                "✓".to_owned()
            } else {
                sources
                    .shortcuts
                    .of(command)
                    .first()
                    .map(|chord| chord.shown(sources.shortcuts.system(), language))
                    .unwrap_or_default()
            };
            Line::new(
                Target::Command(command),
                language.text(command.label_on(sources.shortcuts.system())),
                &beside,
                kind(Text::PaletteCommand),
                "",
            )
        });
    let groups = sources
        .catalog
        .groups()
        .into_iter()
        .map(|(group, name, count)| {
            let of = match group {
                Group::Folder(_) => kind(Text::PaletteFolder),
                Group::Tag(_) => kind(Text::PaletteTag),
            };
            let mut line = Line::new(
                Target::Group(group),
                &language.open_all_named(&name),
                &said(of, &language.server_count(count)),
                of,
                "",
            );
            // Ranked by the name of what is opened, not by what opens it.
            line.name = printable(&name).to_lowercase();
            line
        });
    let servers = sources.catalog.entries().iter().map(|entry| {
        let name = sources.catalog.designation(entry);
        let of = kind(Text::PaletteServer);
        let known = format!(
            "{}\n{}",
            searched(entry),
            sources.catalog.path(entry.folder)
        );
        Line::new(Target::Server(name.clone()), &name, of, of, &known)
    });
    // Each identity a server may be opened with, but the one it opens with. The
    // names above a folder are worked out once for all it holds.
    let above: std::cell::RefCell<std::collections::BTreeMap<_, Vec<String>>> =
        std::cell::RefCell::new(std::collections::BTreeMap::new());
    let servers_as = sources.catalog.entries().iter().flat_map(|entry| {
        let catalog = sources.catalog;
        let mut names = above
            .borrow_mut()
            .entry(entry.folder)
            .or_insert_with(|| {
                catalog
                    .identities_in(entry.folder)
                    .into_iter()
                    .map(|known| known.identity.name)
                    .collect()
            })
            .clone();
        // What the server defines for itself, over what it shares.
        for own in &entry.identities {
            if !names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&own.name))
            {
                names.push(own.name.clone());
            }
        }
        let used = if names.is_empty() {
            None
        } else {
            catalog.effective(entry).identity.map(|held| held.value)
        };
        let name = catalog.designation(entry);
        // What finds the server finds it under another identity too.
        let server = format!("{}\n{}", searched(entry), catalog.path(entry.folder));
        names
            .into_iter()
            .filter(move |identity| {
                used.as_ref()
                    .is_none_or(|used| !used.trim().eq_ignore_ascii_case(identity))
            })
            .map(move |identity| {
                let of = kind(Text::PaletteServer);
                let title = format!("{name} · {identity}");
                Line::new(
                    Target::ServerAs {
                        server: name.clone(),
                        identity: identity.clone(),
                    },
                    &title,
                    of,
                    of,
                    &format!("{identity}\n{server}"),
                )
            })
    });
    let workspaces = sources
        .workspaces
        .iter()
        .zip(workspace_rows(language, sources.workspaces))
        .map(|(workspace, row)| {
            let of = kind(Text::PaletteWorkspace);
            Line::new(
                Target::Workspace(workspace.name.clone()),
                &row.title,
                &said(of, &row.detail),
                of,
                "",
            )
        });
    let snippets = sources.snippets.iter().map(|snippet| {
        let of = kind(Text::PaletteSnippet);
        // Its text is not shown, and so not searched.
        Line::new(
            Target::Snippet(snippet.id),
            &snippet.name,
            &said(of, &snippet.folder),
            of,
            &snippet.tags.join("\n"),
        )
    });
    let rows = TunnelList::new(sources.tunnels.to_vec()).rows(language, |_| None);
    let tunnels = sources.tunnels.iter().zip(rows).map(|(offered, row)| {
        let of = kind(Text::PaletteTunnel);
        Line::new(
            Target::Tunnel(offered.key.clone()),
            &row.title,
            // Not how it is doing, which the list of tunnels follows.
            &said(of, &language.tunnel_route(&offered.tunnel)),
            of,
            "",
        )
    });
    let themes = sources.themes.iter().map(|theme| {
        let of = kind(Text::PaletteTheme);
        Line::new(Target::Theme(theme.name.clone()), &theme.name, of, of, "")
    });
    commands
        .chain(groups)
        .chain(servers)
        .chain(servers_as)
        .chain(workspaces)
        .chain(snippets)
        .chain(tunnels)
        .chain(themes)
        .collect()
}

/// The palette as searched and chosen.
pub struct Palette {
    /// What is searched: words, all of which a line must hold.
    pub field: TextField,
    lines: Vec<Line>,
    /// The lines answering the search, by rank, the closest first.
    matching: Vec<usize>,
    selected: usize,
}

impl Palette {
    /// Every line, the first one chosen.
    pub fn new(language: Language, sources: &Sources) -> Self {
        let lines = lines(language, sources);
        let matching = (0..lines.len()).collect();
        Self {
            field: TextField::default(),
            lines,
            matching,
            selected: 0,
        }
    }

    /// Takes account of what was just searched, from the top of the list.
    pub fn searched(&mut self) {
        let typed = self.field.text().trim().to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let mut matching: Vec<usize> = (0..self.lines.len())
            .filter(|&rank| {
                let text = &self.lines[rank].text;
                words.iter().all(|word| text.contains(word))
            })
            .collect();
        if !words.is_empty() {
            // Equally close lines stay in their order.
            matching.sort_by_key(|&rank| self.lines[rank].distance(&typed, &words));
        }
        self.matching = matching;
        self.selected = 0;
    }

    fn visible(&self) -> impl Iterator<Item = &Line> {
        self.matching
            .iter()
            .take(SHOWN)
            .map(|&rank| &self.lines[rank])
    }

    /// What the lines shown stand for.
    pub fn shown(&self) -> impl Iterator<Item = &Target> {
        self.visible().map(|line| &line.target)
    }

    /// The lines shown.
    pub fn rows(&self) -> Vec<Row> {
        self.visible().map(|line| line.row.clone()).collect()
    }

    /// Says how many lines are not shown, when some are not.
    pub fn left_out(&self, language: Language) -> Option<String> {
        let left = self.matching.len().saturating_sub(SHOWN);
        (left > 0).then(|| language.palette_left_out(left))
    }

    /// Rank of the chosen line, if there is any.
    pub fn selected(&self) -> Option<usize> {
        (!self.matching.is_empty()).then_some(self.selected)
    }

    /// What the chosen line stands for.
    pub fn chosen(&self) -> Option<&Target> {
        self.shown().nth(self.selected)
    }

    /// Chooses a line; a rank without a line changes nothing.
    pub fn select(&mut self, rank: usize) {
        if rank < self.matching.len().min(SHOWN) {
            self.selected = rank;
        }
    }

    /// Chooses the following line, the first after the last.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Chooses the preceding line, the last before the first.
    pub fn previous(&mut self) {
        self.step(self.matching.len().min(SHOWN).saturating_sub(1));
    }

    fn step(&mut self, forward: usize) {
        let shown = self.matching.len().min(SHOWN);
        if shown > 0 {
            self.selected = (self.selected + forward) % shown;
        }
    }
}
