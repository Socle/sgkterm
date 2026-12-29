// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Kerberos ticket SGKterm keeps when asked to: what it shows of it, and
//! what it does about it. Nothing here talks to a realm.

use std::{
    fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::{files, kerberos::TicketCache, vault::VaultState};

/// How long before its end a ticket is renewed, or obtained again.
pub(crate) const AHEAD: Duration = Duration::from_secs(3600);
/// Time between two attempts on a ticket.
const PAUSE: Duration = Duration::from_secs(5 * 60);

/// What the user asks SGKterm to do with their ticket. It holds no secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TicketPreferences {
    /// Whether SGKterm keeps the ticket up to date and says when it ends.
    pub managed: bool,
    /// The account the ticket is obtained for.
    pub principal: Option<String>,
    /// Whether that account signs in with a one-time code.
    pub code: bool,
    /// Whether its password is kept in the vault.
    pub remember: bool,
    /// The ticket cache to use, instead of the one the computer designates.
    pub cache: Option<String>,
}

impl TicketPreferences {
    /// Reads the preferences; their absence, or a damaged file, asks nothing of
    /// SGKterm.
    pub fn load(file: &Path) -> Self {
        fs::read_to_string(file)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the preferences.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }
}

/// The ticket of a cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The cache holding it.
    pub cache: String,
    /// Who it is for.
    pub principal: String,
    /// Since when it is accepted.
    pub starts: SystemTime,
    /// When it stops being accepted.
    pub ends: SystemTime,
    /// Until when it can be renewed.
    pub renewable_until: Option<SystemTime>,
}

/// Where the user stands with their realm.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TicketStatus {
    /// No ticket.
    #[default]
    Absent,
    /// A ticket the realm accepts.
    Valid(Held),
    /// A ticket past its end.
    Expired(Held),
}

impl TicketStatus {
    /// The status given by caches, the one used first coming first.
    pub fn of(caches: &[TicketCache], now: SystemTime) -> Self {
        let Some((cache, ticket)) = caches
            .iter()
            .find_map(|cache| cache.ticket.map(|ticket| (cache, ticket)))
        else {
            return Self::Absent;
        };
        let held = Held {
            cache: cache.name.clone(),
            principal: cache.principal.clone(),
            starts: ticket.starts,
            ends: ticket.ends,
            renewable_until: ticket.renewable_until,
        };
        if ticket.is_valid(now) {
            Self::Valid(held)
        } else {
            Self::Expired(held)
        }
    }

    /// Whether the ticket can still be used at `now`: it may have ended since it
    /// was last looked at.
    pub fn holds(&self, now: SystemTime) -> bool {
        matches!(self, Self::Valid(held) if held.ends > now)
    }
}

/// What is to be done about a ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Due {
    /// Renew the ticket of a cache.
    Renew {
        /// The cache.
        cache: String,
        /// Well ahead of its end: a failure is tried again, and not said.
        early: bool,
    },
    /// Obtain a new ticket with the password the vault keeps.
    Obtain {
        /// For whom.
        principal: String,
    },
    /// Ask the user to open the vault, which holds the password.
    Unlock,
    /// Tell the user that they hold no usable ticket.
    Expired,
}

/// Remembers what was already done and said about the ticket.
#[derive(Debug, Default)]
pub struct Keeper {
    /// When the last attempt on a ticket was asked for.
    attempted: Option<SystemTime>,
    /// An automatic sign-in failed: only the user may try again.
    failed: bool,
    announced: bool,
    asked_to_unlock: bool,
}

impl Keeper {
    /// What to do now. `remembered` tells whether the open vault holds the
    /// password of the account.
    pub fn tick(
        &mut self,
        status: &TicketStatus,
        preferences: &TicketPreferences,
        vault: VaultState,
        remembered: bool,
        now: SystemTime,
    ) -> Option<Due> {
        if !preferences.managed {
            return None;
        }
        let paused = self
            .attempted
            .is_some_and(|last| now.duration_since(last).is_ok_and(|since| since < PAUSE));
        let ending = match status {
            TicketStatus::Valid(held) => {
                self.announced = false;
                self.asked_to_unlock = false;
                let left = held.ends.duration_since(now).unwrap_or_default();
                let near = left <= AHEAD;
                // Renewed at half of its life, a ticket has the most to live
                // when the computer goes to sleep.
                let halfway = held
                    .ends
                    .duration_since(held.starts)
                    .is_ok_and(|life| left <= life / 2);
                let renewable = held.renewable_until.is_some_and(|until| until > held.ends);
                if renewable && (near || halfway) {
                    if paused {
                        return None;
                    }
                    self.attempted = Some(now);
                    return Some(Due::Renew {
                        cache: held.cache.clone(),
                        early: !near,
                    });
                }
                if !near {
                    return None;
                }
                true
            }
            TicketStatus::Absent | TicketStatus::Expired(_) => false,
        };
        // A new ticket: only a password kept, with no code to type, gets one.
        let principal = preferences
            .principal
            .as_ref()
            .filter(|_| preferences.remember && !preferences.code && !self.failed);
        match (principal, vault) {
            (Some(principal), VaultState::Open) if remembered => {
                if paused {
                    return None;
                }
                self.attempted = Some(now);
                Some(Due::Obtain {
                    principal: principal.clone(),
                })
            }
            (Some(_), VaultState::Locked) => {
                let first = !std::mem::replace(&mut self.asked_to_unlock, true);
                first.then_some(Due::Unlock)
            }
            // A ticket still accepted has nothing to be announced yet.
            _ if ending => None,
            _ => {
                let first = !std::mem::replace(&mut self.announced, true);
                first.then_some(Due::Expired)
            }
        }
    }

    /// An attempt asked for did not succeed.
    pub fn failed(&mut self) {
        self.failed = true;
    }

    /// The user acted: start afresh.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
