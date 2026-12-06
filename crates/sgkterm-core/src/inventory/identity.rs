// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Named identities: ways of signing in to a server that the user names, sets
//! on a server or a folder, and chooses between when opening it. An identity
//! holds no secret: a password stays in the vault, under the account.

use serde::{Deserialize, Serialize};

use super::{AlertColour, Effective, FolderId, MethodGroup, ServerId};

/// What an earlier version wrote and this one reads without keeping: it is
/// accepted, then dropped when the file is next written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dropped;

impl<'de> Deserialize<'de> for Dropped {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}

/// A way of signing in to a server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Identity {
    /// What the vault knows it by, whatever it is later called: given when it
    /// is made, never changed. Zero until then.
    #[serde(skip_serializing_if = "is_unnumbered")]
    pub id: u64,
    /// Its name, unique where it is defined; the case does not count.
    pub name: String,
    /// The account, instead of the one the server or its folders give.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The ways of signing in, in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub methods: Option<Vec<MethodGroup>>,
    /// A private key file offered first; empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
    /// The colour a session opened with it is warned by, instead of the one of
    /// the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<AlertColour>,
    /// Never the default: it is opened only when chosen.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub single_use: bool,
    /// Once set by an identity; now the server or the folder says it. Read so
    /// that the places naming the identity take it, never written.
    #[doc(hidden)]
    #[serde(skip_serializing)]
    pub delegation: Option<crate::settings::TicketDelegation>,
    /// As `delegation`.
    #[doc(hidden)]
    #[serde(skip_serializing)]
    pub forward_agent: Option<bool>,
}

fn is_unnumbered(id: &u64) -> bool {
    *id == 0
}

/// Where an identity is defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityScope {
    /// For the whole organisation.
    Global,
    /// For a folder and what it holds, hiding the global one of the same name.
    Folder(FolderId),
    /// For one server alone, hiding those of the same name above it.
    Server(ServerId),
}

/// An identity that applies to a server, and where it is defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// The identity.
    pub identity: Identity,
    /// Where it is defined.
    pub scope: IdentityScope,
}

/// Why an identity cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityError {
    /// No identity of this name is offered for the server.
    Unknown(String),
}

/// What a server is opened with, once an identity is applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The settings, those the identity fills replacing the inherited ones.
    pub effective: Effective,
    /// The identity that applied; none for the implicit one, which is the
    /// settings of the server and of its folders as they are.
    pub identity: Option<Known>,
    /// The default identity that could not serve, because it is gone or is
    /// single use. The implicit identity serves instead.
    pub missing: Option<String>,
}
