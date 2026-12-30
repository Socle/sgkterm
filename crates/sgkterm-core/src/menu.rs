// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The commands, and the menus of a right click, on a terminal or on a tab.

use crate::{
    i18n::{Language, Text},
    shortcuts::{Shortcuts, System},
};

/// A command of the application: what a menu entry or a shortcut asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Command {
    /// Open a local terminal.
    NewTab,
    /// Connect to a server.
    QuickConnect,
    /// Close the tab.
    CloseTab,
    /// Show the following tab.
    NextTab,
    /// Show the preceding tab.
    PreviousTab,
    /// Keep the tab as a workspace.
    SaveWorkspace,
    /// Divide the pane, side by side.
    SplitColumns,
    /// Divide the pane, one above the other.
    SplitRows,
    /// Give every pane as much room as the others.
    BalancePanes,
    /// Give the pane a tab of its own.
    PaneToTab,
    /// Close the pane.
    ClosePane,
    /// Walk to the pane on the left.
    PaneLeft,
    /// Walk to the pane on the right.
    PaneRight,
    /// Walk to the pane above.
    PaneUp,
    /// Walk to the pane below.
    PaneDown,
    /// Start or stop synchronized input.
    ToggleSync,
    /// Take the pane in or out of synchronized input.
    TogglePane,
    /// Show the inventory.
    ShowServers,
    /// Show the workspaces.
    ShowWorkspaces,
    /// Show the snippets.
    ShowSnippets,
    /// Share the pane with an agent, or stop.
    ShareWithAgent,
    /// Share every pane of the tab with an agent, or stop.
    ShareTabWithAgent,
    /// Hand the selected text to the agent.
    SelectionToAgent,
    /// Open the session of the pane again, once it ended.
    Reconnect,
    /// Follow the connection of the pane step by step.
    Diagnose,
    /// Read the summary of the machine of the pane.
    Summary,
    /// Show the tunnels.
    ShowTunnels,
    /// Show the files of the server of the pane.
    ShowFiles,
    /// Show the log of the application.
    ShowLogs,
    /// Search everything the application can open or do.
    Palette,
    /// Look for a new version.
    CheckForUpdates,
    /// Look for new versions on its own, or stop doing so.
    AutomaticUpdates,
    /// Copy the selection.
    Copy,
    /// Cut the selection of a text.
    Cut,
    /// Paste the clipboard.
    Paste,
    /// Search the terminal.
    Find,
    /// Go to the occurrence above.
    FindOlder,
    /// Go to the occurrence below.
    FindNewer,
    /// Go to the command above in the history.
    PreviousCommand,
    /// Go to the command below.
    NextCommand,
    /// Copy what a command wrote.
    CopyOutput,
    /// Copy a command.
    CopyCommand,
    /// Show the vault.
    ShowVault,
    /// Lock the vault.
    LockVault,
    /// Change the master password of the vault.
    ChangeMasterPassword,
    /// Put an empty vault in the place of this one.
    ReplaceVault,
    /// Show the keys.
    ShowKeys,
    /// Writes the Kerberos configuration of SGKterm.
    KerberosConfiguration,
    /// Show the Kerberos ticket.
    ShowTicket,
    /// Choose a theme.
    Themes,
    /// Choose the font of the terminals.
    Fonts,
    /// Make the text of the terminals larger.
    TextLarger,
    /// Make the text of the terminals smaller.
    TextSmaller,
    /// Give the text of the terminals its usual size back.
    TextUsual,
    /// Change the shortcuts.
    Shortcuts,
    /// Change the settings.
    Settings,
    /// Say what the application is.
    About,
    /// Hide the application.
    Hide,
    /// Hide the other applications.
    HideOthers,
    /// Show every application again.
    ShowAll,
    /// Put the window away.
    Minimize,
    /// Enlarge the window, or give it back its size.
    Zoom,
    /// Fill the screen with the window, or give it back its place.
    ToggleFullScreen,
    /// Close the window.
    CloseWindow,
    /// Leave the application.
    Quit,
}

impl Command {
    /// Every command, in the order they are listed to the user.
    pub const ALL: [Self; 65] = [
        Self::NewTab,
        Self::QuickConnect,
        Self::CloseTab,
        Self::NextTab,
        Self::PreviousTab,
        Self::SaveWorkspace,
        Self::SplitColumns,
        Self::SplitRows,
        Self::BalancePanes,
        Self::PaneToTab,
        Self::ClosePane,
        Self::PaneLeft,
        Self::PaneRight,
        Self::PaneUp,
        Self::PaneDown,
        Self::ToggleSync,
        Self::TogglePane,
        Self::Palette,
        Self::ShowServers,
        Self::ShowWorkspaces,
        Self::ShowSnippets,
        Self::ShareWithAgent,
        Self::ShareTabWithAgent,
        Self::SelectionToAgent,
        Self::Reconnect,
        Self::Diagnose,
        Self::Summary,
        Self::ShowTunnels,
        Self::ShowFiles,
        Self::ShowLogs,
        Self::Copy,
        Self::Cut,
        Self::Paste,
        Self::Find,
        Self::FindOlder,
        Self::FindNewer,
        Self::PreviousCommand,
        Self::NextCommand,
        Self::CopyOutput,
        Self::CopyCommand,
        Self::ShowVault,
        Self::LockVault,
        Self::ChangeMasterPassword,
        Self::ReplaceVault,
        Self::ShowKeys,
        Self::ShowTicket,
        Self::KerberosConfiguration,
        Self::Themes,
        Self::Fonts,
        Self::TextLarger,
        Self::TextSmaller,
        Self::TextUsual,
        Self::Shortcuts,
        Self::Settings,
        Self::About,
        Self::CheckForUpdates,
        Self::AutomaticUpdates,
        Self::Hide,
        Self::HideOthers,
        Self::ShowAll,
        Self::Minimize,
        Self::Zoom,
        Self::ToggleFullScreen,
        Self::CloseWindow,
        Self::Quit,
    ];

    /// What names it in the files.
    pub fn id(self) -> &'static str {
        match self {
            Self::NewTab => "new-tab",
            Self::QuickConnect => "quick-connect",
            Self::CloseTab => "close-tab",
            Self::NextTab => "next-tab",
            Self::PreviousTab => "previous-tab",
            Self::SaveWorkspace => "save-workspace",
            Self::SplitColumns => "split-columns",
            Self::SplitRows => "split-rows",
            Self::BalancePanes => "balance-panes",
            Self::PaneToTab => "pane-to-tab",
            Self::ClosePane => "close-pane",
            Self::PaneLeft => "pane-left",
            Self::PaneRight => "pane-right",
            Self::PaneUp => "pane-up",
            Self::PaneDown => "pane-down",
            Self::ToggleSync => "toggle-sync",
            Self::TogglePane => "toggle-pane",
            Self::ShowServers => "show-servers",
            Self::ShowWorkspaces => "show-workspaces",
            Self::ShowSnippets => "show-snippets",
            Self::ShareWithAgent => "share-with-agent",
            Self::ShareTabWithAgent => "share-tab-with-agent",
            Self::SelectionToAgent => "selection-to-agent",
            Self::Reconnect => "reconnect",
            Self::Diagnose => "diagnose",
            Self::Summary => "machine-summary",
            Self::ShowTunnels => "show-tunnels",
            Self::ShowFiles => "show-files",
            Self::ShowLogs => "show-logs",
            Self::Palette => "palette",
            Self::CheckForUpdates => "check-for-updates",
            Self::AutomaticUpdates => "automatic-updates",
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::Paste => "paste",
            Self::Find => "find",
            Self::FindOlder => "find-older",
            Self::FindNewer => "find-newer",
            Self::PreviousCommand => "previous-command",
            Self::NextCommand => "next-command",
            Self::CopyOutput => "copy-output",
            Self::CopyCommand => "copy-command",
            Self::ShowVault => "show-vault",
            Self::LockVault => "lock-vault",
            Self::ChangeMasterPassword => "change-master-password",
            Self::ReplaceVault => "replace-vault",
            Self::ShowKeys => "show-keys",
            Self::KerberosConfiguration => "kerberos-configuration",
            Self::ShowTicket => "show-ticket",
            Self::Themes => "themes",
            Self::Fonts => "fonts",
            Self::TextLarger => "text-larger",
            Self::TextSmaller => "text-smaller",
            Self::TextUsual => "text-usual",
            Self::Shortcuts => "shortcuts",
            Self::Settings => "settings",
            Self::About => "about",
            Self::Hide => "hide",
            Self::HideOthers => "hide-others",
            Self::ShowAll => "show-all",
            Self::Minimize => "minimize",
            Self::Zoom => "zoom",
            Self::ToggleFullScreen => "toggle-full-screen",
            Self::CloseWindow => "close-window",
            Self::Quit => "quit",
        }
    }

    /// What names it on screen.
    pub fn label(self) -> Text {
        match self {
            Self::NewTab => Text::NewTab,
            Self::QuickConnect => Text::QuickConnect,
            Self::CloseTab => Text::CloseTab,
            Self::NextTab => Text::NextTab,
            Self::PreviousTab => Text::PreviousTab,
            Self::SaveWorkspace => Text::SaveTab,
            Self::SplitColumns => Text::SplitColumns,
            Self::SplitRows => Text::SplitRows,
            Self::BalancePanes => Text::BalancePanes,
            Self::PaneToTab => Text::PaneToTab,
            Self::ClosePane => Text::ClosePane,
            Self::PaneLeft => Text::PaneLeft,
            Self::PaneRight => Text::PaneRight,
            Self::PaneUp => Text::PaneUp,
            Self::PaneDown => Text::PaneDown,
            Self::ToggleSync => Text::ToggleSync,
            Self::TogglePane => Text::TogglePane,
            Self::ShowServers => Text::ShowServers,
            Self::ShowWorkspaces => Text::ShowWorkspaces,
            Self::ShowSnippets => Text::ShowSnippets,
            Self::ShareWithAgent => Text::ShareWithAgent,
            Self::ShareTabWithAgent => Text::ShareTabWithAgent,
            Self::SelectionToAgent => Text::SelectionToAgent,
            Self::Reconnect => Text::Reconnect,
            Self::Diagnose => Text::Diagnose,
            Self::Summary => Text::MachineSummary,
            Self::ShowTunnels => Text::ShowTunnels,
            Self::ShowFiles => Text::ShowFiles,
            Self::ShowLogs => Text::ShowLogs,
            Self::Palette => Text::PaletteMenu,
            Self::CheckForUpdates => Text::CheckForUpdates,
            Self::AutomaticUpdates => Text::AutomaticUpdates,
            Self::Copy => Text::Copy,
            Self::Cut => Text::Cut,
            Self::Paste => Text::Paste,
            Self::Find => Text::Find,
            Self::FindOlder => Text::FindOlder,
            Self::FindNewer => Text::FindNewer,
            Self::PreviousCommand => Text::PreviousCommand,
            Self::NextCommand => Text::NextCommand,
            Self::CopyOutput => Text::CopyOutput,
            Self::CopyCommand => Text::CopyCommand,
            Self::ShowVault => Text::ShowVault,
            Self::LockVault => Text::LockVault,
            Self::ChangeMasterPassword => Text::ChangeMasterPassword,
            Self::ReplaceVault => Text::ReplaceVault,
            Self::ShowKeys => Text::ShowKeys,
            Self::KerberosConfiguration => Text::KerberosMenu,
            Self::ShowTicket => Text::ShowTicket,
            Self::Themes => Text::Themes,
            Self::Fonts => Text::Fonts,
            Self::TextLarger => Text::TextLarger,
            Self::TextSmaller => Text::TextSmaller,
            Self::TextUsual => Text::TextUsual,
            Self::Shortcuts => Text::ShortcutsMenu,
            Self::Settings => Text::SettingsMenu,
            Self::About => Text::AboutMenu,
            Self::Hide => Text::HideMenu,
            Self::HideOthers => Text::HideOthersMenu,
            Self::ShowAll => Text::ShowAllMenu,
            Self::Minimize => Text::MinimizeMenu,
            Self::Zoom => Text::ZoomMenu,
            Self::ToggleFullScreen => Text::FullScreen,
            Self::CloseWindow => Text::CloseWindow,
            Self::Quit => Text::Quit,
        }
    }

    /// Its name as `system` says it, where the two do not agree.
    pub fn label_on(self, system: System) -> Text {
        match (self, system) {
            (Self::Minimize, System::Linux) => Text::MinimizeWindow,
            (Self::Zoom, System::Linux) => Text::MaximizeOrRestore,
            _ => self.label(),
        }
    }
}

/// The groups of commands of one section of a menu.
pub type Groups = &'static [&'static [Command]];

/// The sections of the menu bar after that of the application, which each system
/// lays out its way.
pub const SECTIONS: [(Text, Groups); 7] = {
    use Command as C;
    [
        (
            Text::EditMenu,
            &[
                &[C::Cut, C::Copy, C::Paste],
                &[C::Find, C::FindOlder, C::FindNewer],
                &[
                    C::PreviousCommand,
                    C::NextCommand,
                    C::CopyCommand,
                    C::CopyOutput,
                ],
            ],
        ),
        (
            Text::ViewMenu,
            &[
                &[C::Palette],
                &[C::Themes, C::Fonts],
                &[C::TextLarger, C::TextSmaller, C::TextUsual],
            ],
        ),
        (
            Text::SecurityMenu,
            &[
                &[C::ShowVault, C::LockVault],
                &[C::ChangeMasterPassword, C::ReplaceVault],
                &[C::ShowKeys],
                &[C::ShowTicket, C::KerberosConfiguration],
            ],
        ),
        (
            Text::TabMenu,
            &[
                &[C::NewTab, C::QuickConnect, C::CloseTab],
                &[C::NextTab, C::PreviousTab],
                &[C::SaveWorkspace],
            ],
        ),
        (
            Text::PaneMenu,
            &[
                &[C::SplitColumns, C::SplitRows, C::BalancePanes],
                &[C::PaneToTab, C::ClosePane],
                &[C::PaneLeft, C::PaneRight, C::PaneUp, C::PaneDown],
                &[C::ToggleSync, C::TogglePane],
            ],
        ),
        (
            Text::ToolsMenu,
            &[
                &[
                    C::ShowServers,
                    C::ShowWorkspaces,
                    C::ShowSnippets,
                    C::ShowTunnels,
                    C::ShowFiles,
                ],
                &[C::Reconnect, C::Diagnose, C::Summary, C::ShowLogs],
                &[C::ShareWithAgent, C::ShareTabWithAgent, C::SelectionToAgent],
            ],
        ),
        (
            Text::WindowMenu,
            &[
                &[C::Minimize, C::Zoom],
                &[C::ToggleFullScreen],
                &[C::CloseWindow],
            ],
        ),
    ]
};

/// The section of the application where no system lays one out: on Linux.
pub const APPLICATION: Groups = &[
    &[Command::About],
    &[Command::Settings, Command::Shortcuts],
    // Shown only where the application looks for versions itself.
    &[Command::CheckForUpdates, Command::AutomaticUpdates],
    &[Command::Quit],
];

/// The menu a Linux desktop reaches by a button, section after section.
pub fn button_menu() -> impl Iterator<Item = (Text, Groups)> {
    std::iter::once((Text::ApplicationMenu, APPLICATION)).chain(SECTIONS)
}

/// Whether a command of a menu has something to act on from a terminal.
fn acts(command: Command, place: TerminalPlace) -> bool {
    use Command as C;
    match command {
        // A text being written has its own menu.
        C::Cut => false,
        C::LockVault => place.vault_open,
        C::Copy => place.selection,
        C::CopyOutput => place.output,
        C::CopyCommand => place.command,
        C::PaneToTab | C::BalancePanes | C::PaneLeft | C::PaneRight | C::PaneUp | C::PaneDown => {
            place.shared
        }
        C::SplitColumns | C::SplitRows | C::ClosePane => place.there,
        C::ToggleSync => place.shared || place.synchronized.is_some(),
        C::TogglePane => place.synchronized.is_some(),
        C::Reconnect => place.ended,
        C::Diagnose => place.remote,
        C::Summary => place.remote && place.ready,
        C::ShowFiles => !place.shared,
        _ => true,
    }
}

/// The lines of a section, for the terminal in `place`, each with the keys of its
/// command.
pub fn section_lines(
    language: Language,
    groups: &[&[Command]],
    place: TerminalPlace,
    shortcuts: &Shortcuts,
) -> Vec<(Entry, String)> {
    let mut lines = Vec::new();
    for group in groups {
        if !lines.is_empty() {
            lines.push((Entry::Separator, String::new()));
        }
        for &command in *group {
            let entry = Entry::Item {
                command,
                label: language.text(command.label_on(shortcuts.system())),
                enabled: acts(command, place),
            };
            let keys = shortcuts
                .of(command)
                .first()
                .map(|chord| chord.shown(shortcuts.system(), language));
            lines.push((entry, keys.unwrap_or_default()));
        }
    }
    lines
}

/// What the menu of a text field asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAction {
    /// Take the selection out, to the clipboard.
    Cut,
    /// Copy it there.
    Copy,
    /// Write what the clipboard holds.
    Paste,
    /// Select everything.
    SelectAll,
}

/// What a text field holds, which decides the entries of its menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuState {
    /// Whether something is selected that may be copied.
    pub copy: bool,
    /// Whether it holds any text.
    pub something: bool,
}

/// A line of the menu of a text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextEntry {
    /// What it asks for.
    pub action: TextAction,
    /// Its text.
    pub label: &'static str,
    /// Whether it can be chosen now.
    pub enabled: bool,
}

/// The menu of a text field.
pub fn text_menu(language: Language, state: MenuState) -> [TextEntry; 4] {
    [
        (TextAction::Cut, Text::Cut, state.copy),
        (TextAction::Copy, Text::Copy, state.copy),
        (TextAction::Paste, Text::Paste, true),
        (TextAction::SelectAll, Text::SelectAll, state.something),
    ]
    .map(|(action, text, enabled)| TextEntry {
        action,
        label: language.text(text),
        enabled,
    })
}

/// A line of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A command.
    Item {
        /// What it asks for.
        command: Command,
        /// Its text.
        label: &'static str,
        /// Whether it can be chosen now.
        enabled: bool,
    },
    /// A line between two groups.
    Separator,
}

/// What a terminal holds, which decides the entries of its menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminalPlace {
    /// Whether a terminal is shown at all: none is on the home screen.
    pub there: bool,
    /// Whether text is selected.
    pub selection: bool,
    /// Whether the last command wrote something that can be copied.
    pub output: bool,
    /// Whether there is a command that can be copied.
    pub command: bool,
    /// Whether its tab holds other panes.
    pub shared: bool,
    /// Whether its session is that of a server.
    pub remote: bool,
    /// Whether its shell runs and takes what is typed.
    pub ready: bool,
    /// While the input of its tab is synchronized, whether it takes part.
    pub synchronized: Option<bool>,
    /// Whether the vault is open: not of the terminal, but asked with it.
    pub vault_open: bool,
    /// Whether its session of a server is over, and can be opened again.
    pub ended: bool,
    /// Whether it is shared with an agent.
    pub agent: bool,
    /// Whether every pane of its tab is.
    pub agent_tab: bool,
}

/// What starting or stopping synchronized input is called.
fn sync_text(on: bool) -> Text {
    if on {
        Text::StopSyncCommand
    } else {
        Text::ToggleSync
    }
}

/// The menu of a terminal.
pub fn terminal_menu(language: Language, place: TerminalPlace) -> Vec<Entry> {
    let on = place.synchronized.is_some();
    let part = match place.synchronized {
        Some(false) => Text::TakePaneIn,
        Some(true) | None => Text::LeavePaneOut,
    };
    let item = |command, text, enabled| Entry::Item {
        command,
        label: language.text(text),
        enabled,
    };
    let mut entries = vec![
        item(Command::Copy, Text::Copy, place.selection),
        item(Command::Paste, Text::Paste, true),
        item(Command::CopyCommand, Text::CopyCommand, place.command),
        item(Command::CopyOutput, Text::CopyOutput, place.output),
        item(Command::Find, Text::Find, true),
        item(Command::Reconnect, Text::Reconnect, place.ended),
        item(Command::Diagnose, Text::Diagnose, place.remote),
        item(
            Command::Summary,
            Text::MachineSummary,
            place.remote && place.ready,
        ),
        item(
            Command::ShowFiles,
            Text::ShowFiles,
            place.remote && place.ready && !place.shared,
        ),
        Entry::Separator,
        item(Command::SplitColumns, Text::SplitColumns, true),
        item(Command::SplitRows, Text::SplitRows, true),
        item(Command::BalancePanes, Text::BalancePanes, place.shared),
        item(Command::PaneToTab, Text::PaneToTab, place.shared),
        item(Command::ClosePane, Text::ClosePane, true),
        Entry::Separator,
        item(Command::ToggleSync, sync_text(on), place.shared || on),
        item(Command::TogglePane, part, on),
        item(Command::ShowSnippets, Text::ShowSnippets, true),
        Entry::Separator,
        item(
            Command::ShareWithAgent,
            if place.agent {
                Text::StopSharingWithAgent
            } else {
                Text::ShareWithAgent
            },
            true,
        ),
        item(
            Command::ShareTabWithAgent,
            if place.agent_tab {
                Text::StopSharingTab
            } else {
                Text::ShareTabWithAgent
            },
            place.shared,
        ),
        item(
            Command::SelectionToAgent,
            Text::SelectionToAgent,
            place.selection,
        ),
        Entry::Separator,
        item(Command::NewTab, Text::NewTab, true),
        item(Command::QuickConnect, Text::QuickConnect, true),
        item(Command::CloseTab, Text::CloseTab, true),
        Entry::Separator,
        item(Command::Themes, Text::Themes, true),
        item(Command::Fonts, Text::Fonts, true),
        item(Command::Shortcuts, Text::ShortcutsMenu, true),
    ];
    // What a local terminal, or a pane alone, will never offer is left out
    // rather than greyed.
    entries.retain(|entry| match entry {
        Entry::Item { command, .. } => match command {
            Command::Diagnose | Command::Summary | Command::ShowFiles => place.remote,
            // A session that goes on has nothing to reconnect.
            Command::Reconnect => place.ended,
            Command::ShareTabWithAgent => place.shared,
            Command::SelectionToAgent => place.selection,
            Command::BalancePanes | Command::PaneToTab => place.shared,
            Command::ToggleSync => place.shared || on,
            Command::TogglePane => on,
            _ => true,
        },
        Entry::Separator => true,
    });
    entries
}

/// The menu of a tab holding `panes` panes, whose input is synchronized or not.
pub fn tab_menu(language: Language, panes: usize, synchronized: bool) -> Vec<Entry> {
    let item = |command, text, enabled| Entry::Item {
        command,
        label: language.text(text),
        enabled,
    };
    vec![
        item(Command::NewTab, Text::NewTab, true),
        item(Command::QuickConnect, Text::QuickConnect, true),
        Entry::Separator,
        item(Command::SplitColumns, Text::SplitColumns, true),
        item(Command::SplitRows, Text::SplitRows, true),
        item(Command::BalancePanes, Text::BalancePanes, panes > 1),
        item(
            Command::ToggleSync,
            sync_text(synchronized),
            panes > 1 || synchronized,
        ),
        item(Command::SaveWorkspace, Text::SaveTab, true),
        Entry::Separator,
        item(Command::CloseTab, Text::CloseTab, true),
    ]
}
