// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Passwords kept in the vault, tried one at a time for each account name.
//!
//! Servers of one realm share the password of an account: opening several of
//! them with an outdated one would count as many failures, and could lock the
//! account.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use tokio::sync::{Mutex as Queue, OwnedMutexGuard};

/// Whether the last kept password of an account name was refused, and nothing
/// proved one right since.
type Refused = Arc<Queue<bool>>;

/// The turns of the sessions of an application, shared by their requests.
#[derive(Debug, Clone, Default)]
pub struct PasswordTurns(Arc<Mutex<HashMap<String, Refused>>>);

/// The right to send a kept password of an account name. Dropped without proof,
/// it holds back the kept passwords of that account.
pub(super) struct Turn {
    refused: OwnedMutexGuard<bool>,
    proven: bool,
}

impl Turn {
    /// A password of the account opened it.
    pub fn proven(mut self) {
        self.proven = true;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *self.refused = !self.proven;
    }
}

impl PasswordTurns {
    fn queue(&self, account: &str) -> Refused {
        let mut accounts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(accounts.entry(account.to_owned()).or_default())
    }

    /// Whether another session holds the turn of an account.
    pub(super) fn is_taken(&self, account: &str) -> bool {
        self.queue(account).try_lock().is_err()
    }

    /// Waits for the turn of an account; none when its kept passwords are held
    /// back.
    pub(super) async fn take(&self, account: &str) -> Option<Turn> {
        let refused = self.queue(account).lock_owned().await;
        // Reading does not change what is held back.
        (!*refused).then(|| Turn {
            refused,
            proven: false,
        })
    }

    /// A password typed for the account opened it: kept ones may be tried again.
    pub(super) fn proven(&self, account: &str) {
        // A session holding the turn settles it itself.
        if let Ok(mut refused) = self.queue(account).try_lock() {
            *refused = false;
        }
    }
}
