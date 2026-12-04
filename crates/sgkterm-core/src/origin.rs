// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the session of a pane comes from, to open it again.

use crate::{
    inventory::{Catalog, ServerId},
    recent::Destination,
    ssh::split_port,
};

/// What a session was opened with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A terminal of this computer.
    Local,
    /// A server.
    Remote {
        /// What was typed or chosen.
        typed: Destination,
        /// The server of the inventory it named, which is then followed.
        server: Option<ServerId>,
    },
}

/// The server of the inventory a session came from is no longer there; this is
/// what it was called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gone(pub String);

impl Origin {
    /// What to connect to now, nothing for a local terminal. A server of the
    /// inventory is written as it is now designated, with the account and port
    /// once typed beside its name.
    pub fn destination(&self, catalog: &Catalog) -> Result<Option<Destination>, Gone> {
        let Self::Remote { typed, server } = self else {
            return Ok(None);
        };
        let Some(server) = server else {
            return Ok(Some(typed.clone()));
        };
        let entry = catalog
            .entry(server)
            .ok_or_else(|| Gone(typed.server.clone()))?;
        let (user, address) = match typed.server.rsplit_once('@') {
            Some((user, address)) => (Some(user), address),
            None => (None, typed.server.as_str()),
        };
        let mut written = catalog.designation(entry);
        if let Some(user) = user {
            written = format!("{user}@{written}");
        }
        if let Some(port) = split_port(address).1 {
            written = format!("{written}:{port}");
        }
        Ok(Some(Destination {
            server: written,
            ..typed.clone()
        }))
    }
}
