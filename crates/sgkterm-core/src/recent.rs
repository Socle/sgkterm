// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The destinations connected to lately, kept in a file of SGKterm to be offered
//! again. It holds no secret: what a quick connection asks for, no more.

use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::files;

/// How many destinations are kept.
const KEPT: usize = 20;
/// The list is short: a larger file is something else.
const LARGEST: u64 = 64 * 1024;

/// What a quick connection asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    /// The server, with the account and port when they were written.
    pub server: String,
    /// The jump hosts typed; empty when none.
    pub jumps: String,
    /// The key file typed; empty when none.
    pub key: String,
    /// The identity it is opened with, instead of the default one of the
    /// server. Never kept among the recent destinations: only a session
    /// remembers it, to open again as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

impl Destination {
    /// A destination as typed, without the spaces around its parts.
    pub fn new(server: &str, jumps: &str, key: &str) -> Self {
        let text = |text: &str| text.trim().to_owned();
        Self {
            server: text(server),
            jumps: text(jumps),
            key: text(key),
            identity: None,
        }
    }

    /// The same, opened with an identity of this name.
    #[must_use]
    pub fn with_identity(mut self, identity: &str) -> Self {
        // Empty is a choice too: the usual settings, whatever the default.
        self.identity = Some(identity.trim().to_owned());
        self
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default, rename = "destination")]
    destinations: Vec<Destination>,
}

/// The destinations of the file, the latest first; none when it is absent or
/// damaged, since only suggestions are lost.
pub fn load(file: &Path) -> Vec<Destination> {
    let mut content = String::new();
    let read =
        fs::File::open(file).and_then(|file| file.take(LARGEST).read_to_string(&mut content));
    let stored: Stored = read
        .ok()
        .and_then(|_| toml::from_str(&content).ok())
        .unwrap_or_default();
    stored.destinations
}

/// Puts a destination at the head of the file, in place of what was kept for the
/// same server.
pub fn record(file: &Path, mut destination: Destination) -> io::Result<()> {
    if destination.server.is_empty() {
        return Ok(());
    }
    // An identity chosen once, a single-use one perhaps, is not what to propose
    // again.
    destination.identity = None;
    let mut destinations = load(file);
    destinations.retain(|kept| kept.server != destination.server);
    destinations.insert(0, destination);
    destinations.truncate(KEPT);
    write(file, destinations)
}

/// Removes what the file keeps for a server.
pub fn forget(file: &Path, server: &str) -> io::Result<()> {
    let mut destinations = load(file);
    let kept = destinations.len();
    destinations.retain(|destination| destination.server != server);
    if destinations.len() == kept {
        return Ok(());
    }
    write(file, destinations)
}

fn write(file: &Path, destinations: Vec<Destination>) -> io::Result<()> {
    let content = toml::to_string(&Stored { destinations }).map_err(io::Error::other)?;
    files::replace(file, content.as_bytes())
}
