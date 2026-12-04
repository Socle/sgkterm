// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The kinds of directory SGKterm reads, and how one is told from another.

use serde::{Deserialize, Serialize};

use super::Entry;

/// What a directory announces when it is that of an Active Directory domain.
const ACTIVE_DIRECTORY: &str = "1.2.840.113556.1.4.800";

/// A kind of directory whose servers can be discovered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DirectoryKind {
    /// FreeIPA, with its access rules and the keys of its hosts.
    #[default]
    FreeIpa,
    /// Active Directory, Samba included.
    ActiveDirectory,
}

impl DirectoryKind {
    /// Every kind, in the order they are offered.
    pub const ALL: [Self; 2] = [Self::FreeIpa, Self::ActiveDirectory];

    /// Whether the directory holds rules saying who may open which server.
    pub fn has_rules(self) -> bool {
        self == Self::FreeIpa
    }

    /// Its name, which no language translates.
    pub fn name(self) -> &'static str {
        match self {
            Self::FreeIpa => "FreeIPA",
            Self::ActiveDirectory => "Active Directory",
        }
    }
}

/// The kind of a directory, from what its root says of itself and whether it
/// holds the container of the accounts of FreeIPA. `None` for any other.
pub fn recognise(root: &Entry, holds_accounts: bool) -> Option<DirectoryKind> {
    let announced = root
        .values("supportedCapabilities")
        .iter()
        .any(|capability| capability == ACTIVE_DIRECTORY);
    if announced {
        Some(DirectoryKind::ActiveDirectory)
    } else {
        holds_accounts.then_some(DirectoryKind::FreeIpa)
    }
}
