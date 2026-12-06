// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The vault of the running application, and when it closes by itself.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use gpui::{AnyWeakEntity, App, BorrowAppContext, Global};
use sgkterm_core::vault::{AutoLock, SharedVault, Vault, VaultState};

use crate::preferences;

/// The usual time without activity in the application after which the vault
/// locks; the settings may say otherwise, or never.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// How often the clock is looked at.
const LOOK: Duration = Duration::from_secs(5);

/// The vault and its lock.
pub struct Secrets {
    /// The vault, shared with the connections.
    pub vault: SharedVault,
    lock: AutoLock,
    /// How many times the computer was about to sleep.
    sleeps: Arc<AtomicU64>,
    /// The vault proposed to a connection, while it is.
    pub proposal: Option<AnyWeakEntity>,
    /// When a proposal was last given up.
    pub declined: Option<Instant>,
}

impl Global for Secrets {}

impl Secrets {
    /// The vault of the folder of SGKterm, locked.
    pub fn load() -> Self {
        // Without a home, no vault can be created.
        let file = preferences::folder().map_or_else(PathBuf::new, |dir| dir.join("vault.toml"));
        Self {
            vault: SharedVault::new(Vault::new(file)),
            lock: AutoLock::new(IDLE, Instant::now(), SystemTime::now()),
            sleeps: Arc::default(),
            proposal: None,
            declined: None,
        }
    }

    /// How many times the computer was about to sleep since the start.
    pub fn sleeps(&self) -> u64 {
        self.sleeps.load(Ordering::SeqCst)
    }

    /// Whether the vault is being proposed somewhere.
    pub fn proposing(&self) -> bool {
        let shown = self.proposal.as_ref();
        shown.is_some_and(|gate| gate.upgrade().is_some())
    }

    /// Whether the vault is not to be proposed to what started at `since`:
    /// it was given up meanwhile.
    pub fn given_up_since(&self, since: Instant) -> bool {
        self.declined.is_some_and(|declined| declined >= since)
    }

    /// What the vault can do now.
    pub fn state(&self) -> VaultState {
        self.vault.with(|vault| vault.state())
    }
}

/// Notes that the user did something.
pub fn activity(cx: &mut App) {
    // Written without telling the observers: nothing to draw changes.
    let secrets = cx.global_mut::<Secrets>();
    secrets.lock.activity(Instant::now(), SystemTime::now());
}

/// Locks the vault and has whatever shows it drawn again.
pub fn lock(cx: &mut App) {
    cx.update_global(|secrets: &mut Secrets, _| secrets.vault.with(Vault::lock));
    cx.refresh_windows();
}

/// Locks the vault when the computer sleeps, and when it was left alone for too
/// long, for as long as the application runs.
pub fn watch(cx: &mut App) {
    let secrets = cx.global::<Secrets>();
    let vault = secrets.vault.clone();
    let told = secrets.sleeps.clone();
    let slept = secrets.sleeps.clone();
    let mut seen = 0;
    // The secrets leave the memory before the computer sleeps; the windows
    // follow at the next look.
    sgkterm_macos::on_sleep(move || {
        vault.with(Vault::lock);
        told.fetch_add(1, Ordering::SeqCst);
    });
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK).await;
            cx.update(|cx| {
                // What the settings say now: the time, or never.
                let idle = cx
                    .global::<preferences::Preferences>()
                    .settings
                    .lock_after
                    .map(|minutes| Duration::from_secs(minutes * 60));
                let secrets = cx.global_mut::<Secrets>();
                secrets.lock.set_idle(idle);
                let due = secrets.lock.due(Instant::now(), SystemTime::now());
                let open = secrets.state() == VaultState::Open;
                let sleeps = slept.load(Ordering::SeqCst);
                if std::mem::replace(&mut seen, sleeps) != sleeps || due && open {
                    lock(cx);
                }
            });
        }
    })
    .detach();
}
