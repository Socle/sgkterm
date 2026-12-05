// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The screen of the tunnels, without its drawing: those saved, those the SSH
//! configuration writes, and how each is doing.

use crate::{
    i18n::{Language, Text},
    origin::Origin,
    panel::Row,
    recent::Destination,
    ssh::{SshConfig, printable},
    tunnels::{Activity, State, Tunnel, TunnelKey, Tunnels},
};

/// What can be done with a tunnel from the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelAction {
    /// Opens it.
    Start,
    /// Closes it, or gives up opening it.
    Stop,
    /// Answers what its connection asks.
    Answer,
    /// Changes it.
    Edit,
    /// Removes it, once asked twice.
    Remove,
}

/// Where a tunnel stands, which colours its mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    /// Not started.
    Off,
    /// Opening.
    Opening,
    /// Open.
    Open,
    /// Waiting for an answer.
    Asking,
    /// Ended by a failure.
    Failed,
}

/// A button of a tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelButton {
    /// What it does.
    pub action: TunnelAction,
    /// Said when pointed at.
    pub tooltip: String,
    /// Whether pressing it again does what cannot be undone.
    pub armed: bool,
}

/// A tunnel as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelEntry {
    /// What designates it.
    pub key: TunnelKey,
    /// Its name.
    pub title: String,
    /// Where it leads and how it is doing.
    pub detail: String,
    /// Where it stands.
    pub light: Light,
    /// What can be done with it now.
    pub buttons: Vec<TunnelButton>,
    /// Whether it is the chosen one.
    pub chosen: bool,
}

/// A tunnel the screen offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// What designates it.
    pub key: TunnelKey,
    /// What it is.
    pub tunnel: Tunnel,
}

/// The saved tunnels, then those the SSH configuration writes for the names it
/// offers, which are only ever started by hand.
pub fn offered(saved: &Tunnels, config: &SshConfig) -> Vec<Offered> {
    let saved = saved.all().iter().map(|tunnel| Offered {
        key: TunnelKey::Saved(tunnel.id),
        tunnel: tunnel.clone(),
    });
    let configured = config.hosts().into_iter().flat_map(|host| {
        let forwards = config.forwards(&host);
        forwards
            .into_iter()
            .enumerate()
            .map(move |(rank, forward)| Offered {
                key: TunnelKey::Configured(host.clone(), rank),
                tunnel: Tunnel {
                    id: 0,
                    name: host.clone(),
                    origin: Origin::Remote {
                        typed: Destination::new(&host, "", ""),
                        server: None,
                    },
                    forward,
                },
            })
    });
    saved.chain(configured).collect()
}

/// The tunnels as listed and chosen.
#[derive(Debug, Clone, Default)]
pub struct TunnelList {
    items: Vec<Offered>,
    selected: usize,
    /// Whether the removal of the chosen tunnel waits to be confirmed.
    armed: bool,
}

impl TunnelList {
    /// A list on its first tunnel.
    pub fn new(items: Vec<Offered>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    /// Shows the tunnels as they now are, staying on the chosen one.
    pub fn show(&mut self, items: Vec<Offered>) {
        let chosen = self.chosen().map(|one| one.key.clone());
        self.items = items;
        let found = chosen.and_then(|key| self.items.iter().position(|one| one.key == key));
        self.selected = found
            .unwrap_or(self.selected)
            .min(self.items.len().saturating_sub(1));
        self.armed = false;
    }

    /// The rows: the name of each tunnel, where it leads and how it is doing,
    /// `activity` telling it for those started.
    pub fn rows<'a>(
        &self,
        language: Language,
        activity: impl Fn(&TunnelKey) -> Option<&'a Activity>,
    ) -> Vec<Row> {
        self.items
            .iter()
            .map(|one| {
                let title = match one.key {
                    TunnelKey::Saved(_) => one.tunnel.name.clone(),
                    TunnelKey::Configured(..) => format!("{} (ssh_config)", one.tunnel.name),
                };
                let through = match &one.tunnel.origin {
                    Origin::Remote { typed, .. } => typed.server.as_str(),
                    Origin::Local => "",
                };
                let detail =
                    language.tunnel_detail(&one.tunnel.forward, through, activity(&one.key));
                Row {
                    title: printable(&title),
                    detail: printable(&detail),
                    group: None,
                }
            })
            .collect()
    }

    /// What the panel lists, `activity` telling how the tunnels started are
    /// doing and `asking` which of them wait for an answer.
    pub fn entries<'a>(
        &self,
        language: Language,
        activity: impl Fn(&TunnelKey) -> Option<&'a Activity>,
        asking: impl Fn(&TunnelKey) -> bool,
    ) -> Vec<TunnelEntry> {
        let rows = self.rows(language, &activity);
        self.items
            .iter()
            .zip(rows)
            .enumerate()
            .map(|(rank, (one, row))| {
                let activity = activity(&one.key);
                let asking = asking(&one.key);
                let light = match activity.map(|activity| &activity.state) {
                    _ if asking => Light::Asking,
                    Some(State::Connecting) => Light::Opening,
                    Some(State::Listening(_)) => Light::Open,
                    Some(State::Failed(_)) => Light::Failed,
                    Some(State::Stopped) | None => Light::Off,
                };
                let chosen = rank == self.selected;
                let active = activity.is_some_and(Activity::is_active);
                // A running tunnel is changed once stopped, and only a saved
                // one is.
                let saved = matches!(one.key, TunnelKey::Saved(_));
                use TunnelAction as Action;
                let actions: &[Action] = match (asking, active, saved) {
                    (true, _, _) => &[Action::Answer, Action::Stop],
                    (false, true, _) => &[Action::Stop],
                    (false, false, true) => &[Action::Start, Action::Edit, Action::Remove],
                    (false, false, false) => &[Action::Start],
                };
                let buttons = actions
                    .iter()
                    .map(|&action| {
                        let armed = action == Action::Remove && chosen && self.armed;
                        let said = match action {
                            Action::Start => Text::StartButton,
                            Action::Stop => Text::StopButton,
                            Action::Answer => Text::AnswerButton,
                            Action::Edit => Text::EditButton,
                            Action::Remove if armed => Text::ConfirmRemove,
                            Action::Remove => Text::DeleteButton,
                        };
                        TunnelButton {
                            action,
                            tooltip: language.text(said).to_owned(),
                            armed,
                        }
                    })
                    .collect();
                TunnelEntry {
                    key: one.key.clone(),
                    title: row.title,
                    detail: row.detail,
                    light,
                    buttons,
                    chosen,
                }
            })
            .collect()
    }

    /// Rank of the chosen row, if there is any.
    pub fn selected(&self) -> Option<usize> {
        (!self.items.is_empty()).then_some(self.selected)
    }

    /// The chosen tunnel.
    pub fn chosen(&self) -> Option<&Offered> {
        self.items.get(self.selected)
    }

    /// Chooses a row; a rank without a row changes nothing.
    pub fn choose(&mut self, rank: usize) {
        if rank < self.items.len() {
            self.selected = rank;
            self.armed = false;
        }
    }

    /// Chooses the following row, the first after the last.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Chooses the preceding row, the last before the first.
    pub fn previous(&mut self) {
        self.step(self.items.len().saturating_sub(1));
    }

    fn step(&mut self, forward: usize) {
        if !self.items.is_empty() {
            self.choose((self.selected + forward) % self.items.len());
        }
    }

    /// Whether the next request removes the chosen tunnel.
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Asks to remove the chosen tunnel, when it is a saved one: the first
    /// request arms, the second gives it.
    pub fn request_removal(&mut self) -> Option<u64> {
        let TunnelKey::Saved(id) = self.chosen()?.key else {
            return None;
        };
        self.armed = !self.armed;
        (!self.armed).then_some(id)
    }

    /// The same for a tunnel listed, which is then the chosen one.
    pub fn request_removal_of(&mut self, key: &TunnelKey) -> Option<u64> {
        let rank = self.items.iter().position(|one| one.key == *key)?;
        if rank != self.selected {
            self.choose(rank);
        }
        self.request_removal()
    }

    /// Gives up a removal.
    pub fn withdraw(&mut self) {
        self.armed = false;
    }
}
