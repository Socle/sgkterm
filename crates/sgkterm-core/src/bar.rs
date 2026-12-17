// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar above the terminals: its buttons, what each says when pointed at,
//! and what it shows of the Kerberos ticket.

use std::time::{Duration, SystemTime};

use crate::{
    i18n::{Language, Text},
    menu::Command,
    shortcuts::Shortcuts,
    side::offers_files,
    ticket::{AHEAD, TicketStatus},
};

/// A button of the bar, drawn as an icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// What it does.
    pub command: Command,
    /// Its name and shortcut, said when pointed at.
    pub tooltip: String,
    /// A short mark over the icon.
    pub badge: Option<String>,
    /// Whether it can be chosen now.
    pub enabled: bool,
}

/// A name followed by the shortcut of a command, when it has one.
fn with_chord(language: Language, shortcuts: &Shortcuts, command: Command, name: &str) -> String {
    match shortcuts.of(command).first() {
        Some(chord) => format!("{name} ({})", chord.shown(shortcuts.system(), language)),
        None => name.to_owned(),
    }
}

fn button(
    language: Language,
    shortcuts: &Shortcuts,
    command: Command,
    badge: Option<String>,
) -> Button {
    // An ellipsis announces a question in a menu, which a name does not need.
    let name = language.text(command.label()).trim_end_matches('…');
    Button {
        command,
        tooltip: with_chord(language, shortcuts, command, name),
        badge,
        enabled: true,
    }
}

/// The button of the files, which says why when it cannot be chosen.
fn files(language: Language, shortcuts: &Shortcuts, panes: usize) -> Button {
    let button = button(language, shortcuts, Command::ShowFiles, None);
    if panes == 0 {
        // No terminal to act on, on the home page: the name says enough.
        return Button {
            enabled: false,
            ..button
        };
    }
    if offers_files(panes) {
        return button;
    }
    Button {
        tooltip: language.text(Text::FilesOnePane).to_owned(),
        enabled: false,
        ..button
    }
}

/// The button of the logo, which leads to the servers.
pub fn home(language: Language, shortcuts: &Shortcuts) -> Button {
    button(language, shortcuts, Command::ShowServers, None)
}

/// The buttons after the tabs. `open` tunnels are counted, unless one of them
/// asks something. The tab in front holds `panes` panes: none on the home page.
pub fn buttons(
    language: Language,
    shortcuts: &Shortcuts,
    open: usize,
    asking: bool,
    panes: usize,
) -> [Button; 4] {
    let tunnels = if asking {
        Some("?".to_owned())
    } else {
        (open > 0).then(|| open.to_string())
    };
    [
        button(language, shortcuts, Command::Palette, None),
        Button {
            // A snippet is typed in a terminal, of which the home page has none.
            enabled: panes > 0,
            ..button(language, shortcuts, Command::ShowSnippets, None)
        },
        button(language, shortcuts, Command::ShowTunnels, tunnels),
        files(language, shortcuts, panes),
    ]
}

/// The button that starts and stops synchronized input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncButton {
    /// Its word.
    pub text: &'static str,
    /// What choosing it does, with the shortcut.
    pub tooltip: String,
    /// Whether the input is synchronized.
    pub on: bool,
}

/// That button, for a tab of `panes` panes: only several can be synchronized.
pub fn sync(
    language: Language,
    shortcuts: &Shortcuts,
    panes: usize,
    on: bool,
) -> Option<SyncButton> {
    let does = if on {
        Text::StopSyncCommand
    } else {
        Text::ToggleSync
    };
    (panes > 1 || on).then(|| SyncButton {
        text: language.text(Text::SyncPill),
        tooltip: with_chord(
            language,
            shortcuts,
            Command::ToggleSync,
            language.text(does),
        ),
        on,
    })
}

/// Where the ticket stands, which colours its mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillState {
    /// No ticket.
    Absent,
    /// A ticket with time ahead of it.
    Valid,
    /// A ticket about to end.
    Ending,
    /// A ticket past its end.
    Expired,
}

/// The ticket, as the bar shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// The few words shown: how long is left, when there is a ticket.
    pub text: String,
    /// What is said when pointed at.
    pub tooltip: String,
    /// Where it stands.
    pub state: PillState,
}

/// Whole hours or minutes, never more than what is left.
fn remaining(left: Duration) -> String {
    match left.as_secs() {
        0..60 => "<1 min".to_owned(),
        seconds @ 60..3600 => format!("{} min", seconds / 60),
        seconds => format!("{} h", seconds / 3600),
    }
}

/// What the bar shows of the ticket at a time.
pub fn ticket(
    status: &TicketStatus,
    now: SystemTime,
    language: Language,
    shortcuts: &Shortcuts,
) -> Pill {
    let left = match status {
        TicketStatus::Valid(held) => held
            .ends
            .duration_since(now)
            .ok()
            .filter(|left| !left.is_zero()),
        TicketStatus::Absent | TicketStatus::Expired(_) => None,
    };
    let (text, name, state) = match (status, left) {
        (TicketStatus::Absent, _) => (
            language.text(Text::TicketButton).to_owned(),
            language
                .text(Command::ShowTicket.label())
                .trim_end_matches('…')
                .to_owned(),
            PillState::Absent,
        ),
        (_, Some(left)) => {
            let text = remaining(left);
            let state = if left <= AHEAD {
                PillState::Ending
            } else {
                PillState::Valid
            };
            let name = language.ticket_left(&text);
            (text, name, state)
        }
        (_, None) => (
            language.text(Text::TicketPillExpired).to_owned(),
            language.text(Text::TicketPillExpiredHint).to_owned(),
            PillState::Expired,
        ),
    };
    Pill {
        text,
        tooltip: with_chord(language, shortcuts, Command::ShowTicket, &name),
        state,
    }
}
