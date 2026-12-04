// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Asking a directory which servers the user may reach.
//!
//! Reading the directory gives [`Records`]; [`evaluate`] reads those of FreeIPA
//! into a [`Discovery`], and [`computers`] those of an Active Directory. Only a
//! complete discovery may remove a server.

mod domain;
mod evaluate;
mod kind;
mod ldap;
mod locate;
mod records;

pub use domain::computers;
pub use evaluate::{evaluate, rights_cover};
pub use kind::{DirectoryKind, recognise};
pub use ldap::{Directory, DirectoryError, read};
pub use locate::{DiscoveryRequest, authorities, candidates, discover, service_name};
pub use records::{Entry, Part, Records, Side};
pub use sgkterm_dns::Service;

/// Whether the rules of the directory let the user reach a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    /// They do.
    Verified,
    /// They were never read: the server is merely in the directory.
    Unverified,
}

/// A server the directory knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredServer {
    /// Its full name.
    pub name: String,
    /// Its SSH keys, as the directory writes them, if it holds and shows any.
    pub keys: Vec<String>,
    /// Names of the host groups it belongs to, sorted.
    pub groups: Vec<String>,
    /// Whether the user may open it.
    pub access: Access,
}

/// Why a discovery may have missed something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gap {
    /// The directory cut a search short, or refused it.
    Cut(Part),
    /// The entry of the user cannot be read.
    NoUser,
    /// The groups of the user are hidden.
    NoMemberships,
    /// No access rule can be read.
    NoRules,
    /// A rule hides whether it applies.
    HiddenRule(String),
    /// A rule names an entry that cannot be read.
    HiddenReference(String),
    /// A host hides its name.
    NamelessHost(String),
}

/// What a directory told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// The servers the user may reach, by name; every server of the directory
    /// when the rules were not read.
    pub servers: Vec<DiscoveredServer>,
    /// Whether the access rules could be applied.
    pub rules_read: bool,
    /// What may have been missed.
    pub gaps: Vec<Gap>,
    /// The kind of directory read.
    pub kind: DirectoryKind,
}

impl Discovery {
    /// Whether everything was read: the servers, and their rules where the
    /// directory holds some.
    pub fn is_complete(&self) -> bool {
        (self.rules_read || !self.kind.has_rules()) && self.gaps.is_empty()
    }
}
