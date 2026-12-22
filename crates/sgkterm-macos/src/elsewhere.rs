// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What systems other than macOS have of this: the signal of sleep, on Linux.

use std::{fs::File, io};

use zeroize::Zeroizing;

use crate::TouchIdError;

fn absent() -> TouchIdError {
    TouchIdError::Failed("this system has no Touch ID".to_owned())
}

/// Whether Touch ID can be used now.
pub fn touch_id_available() -> bool {
    false
}

/// Seals a secret so that only a finger opens it.
pub fn seal(_secret: &[u8]) -> Result<Vec<u8>, TouchIdError> {
    Err(absent())
}

/// Opens a sealed secret, asking for a finger.
pub fn open(_sealed: &[u8], _reason: &str) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    Err(absent())
}

/// Tries to open a sealed secret without asking anything.
pub fn open_silently(_sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    Err(absent())
}

/// Marks a file as come from elsewhere, which only macOS reads: nothing here.
pub fn quarantine(_file: &File) -> io::Result<()> {
    Ok(())
}

/// Calls `then` each time the computer is about to sleep. Says whether this
/// system can tell.
pub fn on_sleep(then: impl Fn() + Send + Sync + 'static) -> bool {
    #[cfg(target_os = "linux")]
    return crate::logind::watch(then);
    #[cfg(not(target_os = "linux"))]
    {
        drop(then);
        false
    }
}

pub(crate) fn notices_start(_told: extern "C" fn(u64, i32)) -> bool {
    false
}

/// Nothing to change: a held key repeats.
pub fn repeat_held_keys() {}

pub(crate) fn notices_ask() {}

pub(crate) fn notice(_title: &str, _body: &str, _tag: u64) {}

pub(crate) fn attention(application: &str, on: bool) {
    #[cfg(target_os = "linux")]
    crate::launcher::urgent(application, on);
    #[cfg(not(target_os = "linux"))]
    let _ = (application, on);
}

pub(crate) fn updates_start() -> bool {
    false
}

pub(crate) fn updates_check() {}

pub(crate) fn updates_automatic() -> bool {
    false
}

pub(crate) fn updates_set_automatic(_on: bool) {}

pub(crate) fn updates_hold(_held: bool) {}

/// While one exists, other programs cannot read the keyboard.
#[derive(Debug)]
pub struct SecureInput(());

impl SecureInput {
    /// Starts protecting the keyboard, where the system can.
    pub fn start() -> Option<Self> {
        None
    }
}
