// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the user lets an agent do, and what SGKterm keeps of what it asks.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

pub mod check;
pub mod connect;
pub mod diff;
pub mod mask;
pub mod proposals;
pub mod trust;

/// The number of the next pane shared, after those shared now.
pub fn next_number(shared: impl IntoIterator<Item = u32>) -> u32 {
    shared.into_iter().max().map_or(1, |last| last + 1)
}

/// The file of the settings, in the folder of the application.
const FILE: &str = "agents.toml";

/// What the user set for agents. Off until asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether agents may connect at all.
    pub enabled: bool,
    /// The servers carrying one of these tags are never shared.
    pub never_tags: Vec<String>,
    /// Nor those filed in one of these folders.
    pub never_folders: Vec<String>,
}

impl Settings {
    /// What `folder` keeps; nothing is shared by a file that cannot be read.
    pub fn load(folder: &Path) -> Self {
        fs::read_to_string(folder.join(FILE))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Keeps them in `folder`.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        fs::create_dir_all(folder)?;
        let written = folder.join("agents.toml.new");
        fs::write(&written, text)?;
        fs::rename(written, folder.join(FILE))
    }

    /// Whether a server of these folders and tags is never shared.
    pub fn forbids(&self, folders: &[String], tags: &[String]) -> bool {
        let listed = |never: &[String], found: &[String]| {
            never
                .iter()
                .any(|name| found.iter().any(|other| other.eq_ignore_ascii_case(name)))
        };
        listed(&self.never_folders, folders) || listed(&self.never_tags, tags)
    }
}
