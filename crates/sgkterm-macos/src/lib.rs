// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What SGKterm asks the system itself: Touch ID, the signal of sleep, the
//! secure input of secrets, the mark of fetched files and the engine of its
//! updates. The only place of the project where `unsafe` is admitted, for macOS.
//!
//! Elsewhere than on macOS everything exists, so that the application builds the
//! same way, and does nothing but tell of sleep on Linux.

use std::fmt;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

#[cfg(not(target_os = "macos"))]
#[path = "elsewhere.rs"]
mod system;

#[cfg(target_os = "linux")]
mod launcher;
#[cfg(target_os = "linux")]
mod logind;

pub use system::{
    SecureInput, on_sleep, open, open_silently, quarantine, repeat_held_keys, seal,
    touch_id_available,
};

pub mod notice;

pub mod updates;

/// Why Touch ID did not give what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TouchIdError {
    /// The user closed the request.
    Cancelled,
    /// A finger is needed and no request may be shown.
    NeedsUser,
    /// Anything else, as macOS describes it.
    Failed(String),
}

impl fmt::Display for TouchIdError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => out.write_str("cancelled"),
            Self::NeedsUser => out.write_str("a fingerprint is needed"),
            Self::Failed(reason) => out.write_str(reason),
        }
    }
}

impl std::error::Error for TouchIdError {}
