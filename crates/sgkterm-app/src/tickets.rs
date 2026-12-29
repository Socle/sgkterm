// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Kerberos ticket of the running application: what is known of it, and what
//! is done to keep it.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use gpui::{App, Global, Task};
use sgkterm_core::kerberos_config::Store;
use sgkterm_core::{
    i18n::Text,
    kerberos::{self, LoginError, TicketCache, TicketRequest},
    ssh::Secret,
    ticket::{Due, Keeper, TicketPreferences, TicketStatus},
    vault::{SecretId, VaultState},
};

use crate::{Preferences, preferences, secrets::Secrets, servers};

/// How often the ticket is looked at.
const LOOK: Duration = Duration::from_secs(30);

/// The ticket and what the user asks about it.
#[derive(Default)]
pub struct Tickets {
    /// What the user asked for.
    pub preferences: TicketPreferences,
    /// Where they stand, as last seen.
    pub status: TicketStatus,
    /// What the user is to be told, until they dismiss it.
    pub notice: Option<String>,
    keeper: Keeper,
    /// Whether the user is asking the realm: the watch then waits.
    asking: bool,
}

impl Global for Tickets {}

fn file() -> Option<PathBuf> {
    Some(preferences::folder()?.join("ticket.toml"))
}

impl Tickets {
    /// Reads what was asked for last time.
    pub fn load() -> Self {
        Self {
            preferences: file().map_or_else(Default::default, |f| TicketPreferences::load(&f)),
            ..Self::default()
        }
    }
}

/// Keeps new preferences; the user acting, what failed may be tried again.
pub fn choose(preferences: TicketPreferences, cx: &mut App) {
    if let Some(file) = file() {
        // They hold for this run even when they cannot be written.
        let _ = preferences.save(&file);
    }
    let tickets = cx.global_mut::<Tickets>();
    tickets.preferences = preferences;
    tickets.notice = None;
    tickets.keeper.reset();
    cx.refresh_windows();
    look(cx).detach();
}

/// A request for a ticket, as the preferences and settings say.
pub fn request(
    principal: String,
    password: Secret,
    code: Option<Secret>,
    cache: Option<String>,
    cx: &App,
) -> TicketRequest {
    let settings = &cx.global::<Preferences>().settings;
    TicketRequest {
        principal,
        password,
        code,
        cache,
        // Giving it would hide the anchors the configuration of SGKterm names.
        authority: settings
            .kerberos_ca_file
            .as_ref()
            .filter(|_| {
                !preferences::folder().is_some_and(|folder| Store::new(&folder).names_an_anchor())
            })
            .map(|file| file.display().to_string()),
    }
}

/// The user asks the realm for a ticket, or got an answer: `accepted` is none
/// while it is awaited.
pub fn asked(accepted: Option<bool>, cx: &mut App) {
    let tickets = cx.global_mut::<Tickets>();
    tickets.asking = accepted.is_none();
    // What the user could not do is not tried again on its own.
    if accepted == Some(false) {
        tickets.keeper.failed();
    }
}

/// Takes note of a ticket just obtained or renewed.
pub fn obtained(cache: &TicketCache, cx: &mut App) {
    let status = TicketStatus::of(std::slice::from_ref(cache), SystemTime::now());
    let tickets = cx.global_mut::<Tickets>();
    tickets.status = status;
    tickets.notice = None;
    cx.refresh_windows();
    servers::look(cx);
}

/// Reads the caches, then does what is due. The task is to be awaited or
/// detached: dropped, it stops.
pub fn look(cx: &mut App) -> Task<()> {
    let chosen = cx.global::<Tickets>().preferences.cache.clone();
    cx.spawn(async move |cx| {
        let caches = cx
            .background_executor()
            .spawn(async move { kerberos::caches(chosen.as_deref()) })
            .await;
        // Caches that cannot be listed leave what was known.
        let Ok(caches) = caches else {
            return;
        };
        cx.update(|cx| seen(&caches, cx));
    })
}

fn seen(caches: &[TicketCache], cx: &mut App) {
    let now = SystemTime::now();
    let status = TicketStatus::of(caches, now);
    let secrets = cx.global::<Secrets>();
    let vault = secrets.vault.clone();
    let state = secrets.state();
    let tickets = cx.global_mut::<Tickets>();
    let changed = tickets.status != status;
    tickets.status = status;
    let kept = tickets
        .preferences
        .principal
        .as_ref()
        .and_then(|principal| {
            vault.with(|vault| vault.secret(&SecretId::Kerberos(principal.clone())))
        });
    let due = if tickets.asking {
        None
    } else {
        tickets.keeper.tick(
            &tickets.status,
            &tickets.preferences,
            state,
            kept.is_some(),
            now,
        )
    };
    if matches!(tickets.status, TicketStatus::Valid(_)) && tickets.notice.is_some() && changed {
        tickets.notice = None;
    }
    let told = |text, cx: &mut App| {
        let message = cx.global::<Preferences>().language.text(text).to_owned();
        cx.global_mut::<Tickets>().notice = Some(message);
        cx.refresh_windows();
    };
    match due {
        None => {}
        Some(Due::Expired) => told(Text::TicketEnded, cx),
        Some(Due::Unlock) if state == VaultState::Locked => told(Text::TicketNeedsVault, cx),
        Some(Due::Unlock) => {}
        Some(Due::Renew { cache, early }) => {
            attempt(move || kerberos::renew(&cache), early, cx);
        }
        Some(Due::Obtain { principal }) => {
            if let Some(password) = kept {
                let cache = cx.global::<Tickets>().preferences.cache.clone();
                let request = request(principal, password, None, cache, cx);
                attempt(move || kerberos::obtain(&request), false, cx);
            }
        }
    }
    // The bar says how long a ticket has left, which changes by itself.
    let counting = matches!(cx.global::<Tickets>().status, TicketStatus::Valid(_));
    if changed || counting {
        cx.refresh_windows();
    }
    // A new ticket opens the directory anew.
    servers::look(cx);
}

/// Runs an attempt nobody watches, and says when it fails, unless it was made
/// `early`: the ticket still holds, and the network may just not be back.
fn attempt(
    act: impl FnOnce() -> Result<TicketCache, LoginError> + Send + 'static,
    early: bool,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let result = cx.background_executor().spawn(async move { act() }).await;
        cx.update(|cx| match result {
            Ok(cache) => obtained(&cache, cx),
            Err(_) if early => {}
            Err(error) => {
                let message = cx.global::<Preferences>().language.login_error(&error);
                let tickets = cx.global_mut::<Tickets>();
                if error.ends_attempts() {
                    tickets.keeper.failed();
                }
                tickets.notice = Some(message);
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// Looks at the ticket for as long as the application runs.
pub fn watch(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.update(|cx| look(cx).detach());
            cx.background_executor().timer(LOOK).await;
        }
    })
    .detach();
}
