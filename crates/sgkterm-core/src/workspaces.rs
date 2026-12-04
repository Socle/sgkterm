// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Workspaces: tabs of panes kept under a name, with the origin of each pane, to
//! be opened again at once. No secret, no history and no synchronized input is
//! ever part of them.

use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    arrangement::{Arrangement, Axis, Shape},
    files,
    inventory::{LoadError, ServerId},
    origin::Origin,
    recent::Destination,
    ssh::printable,
};

/// The version of the file.
const VERSION: u32 = 1;
/// A larger file is something else.
const LARGEST: u64 = 4 * 1024 * 1024;

/// Tabs kept under a name.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    /// Its name, unique whatever its case.
    pub name: String,
    /// The arrangement of each of its tabs, at least one.
    pub tabs: Vec<Shape<Origin>>,
}

/// Why a workspace was not named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// This name cannot be used.
    Bad,
    /// Another workspace bears it.
    Taken,
    /// The workspace is gone.
    Gone,
}

/// The workspaces of the user, in the order of their names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workspaces(Vec<Workspace>);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum StoredAxis {
    Columns,
    Rows,
}

/// A pane, or a division of parts, as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPart {
    /// Its share of the division holding it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<f32>,
    /// How the parts of a division follow one another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    split: Option<StoredAxis>,
    /// A terminal of this computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    local: bool,
    /// What was typed or chosen to open a server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    jumps: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    key: String,
    /// The server of the inventory it named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inventory: Option<ServerId>,
    /// The parts of a division; last, as TOML wants its tables.
    #[serde(default, rename = "part", skip_serializing_if = "Vec::is_empty")]
    parts: Vec<StoredPart>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredWorkspace {
    name: String,
    #[serde(rename = "tab")]
    tabs: Vec<StoredPart>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default, rename = "workspace")]
    workspaces: Vec<StoredWorkspace>,
}

fn written(shape: &Shape<Origin>, share: Option<f32>) -> StoredPart {
    let mut part = StoredPart {
        share,
        split: None,
        local: false,
        server: None,
        jumps: String::new(),
        key: String::new(),
        inventory: None,
        parts: Vec::new(),
    };
    match shape {
        Shape::Pane(Origin::Local) => part.local = true,
        Shape::Pane(Origin::Remote { typed, server }) => {
            part.server = Some(typed.server.clone());
            part.jumps.clone_from(&typed.jumps);
            part.key.clone_from(&typed.key);
            part.inventory.clone_from(server);
        }
        Shape::Division(axis, parts) => {
            part.split = Some(match axis {
                Axis::Columns => StoredAxis::Columns,
                Axis::Rows => StoredAxis::Rows,
            });
            part.parts = parts
                .iter()
                .map(|(share, shape)| written(shape, Some(*share)))
                .collect();
        }
    }
    part
}

/// What a part describes, when it is one thing and a sound one.
fn read(part: StoredPart) -> Option<Shape<Origin>> {
    // Shown and typed anew, texts must be what they seem.
    let sound = |text: &str| printable(text) == text;
    let StoredPart {
        split,
        local,
        server,
        jumps,
        key,
        inventory,
        parts,
        ..
    } = part;
    let bare = jumps.is_empty() && key.is_empty() && inventory.is_none();
    match (split, local, server) {
        (Some(axis), false, None) if bare && !parts.is_empty() => {
            let axis = match axis {
                StoredAxis::Columns => Axis::Columns,
                StoredAxis::Rows => Axis::Rows,
            };
            let parts = parts
                .into_iter()
                .map(|part| Some((part.share.unwrap_or(1.0), read(part)?)))
                .collect::<Option<_>>()?;
            Some(Shape::Division(axis, parts))
        }
        (None, true, None) if bare && parts.is_empty() => Some(Shape::Pane(Origin::Local)),
        (None, false, Some(server))
            if parts.is_empty()
                && !server.trim().is_empty()
                && [&server, &jumps, &key].into_iter().all(|text| sound(text)) =>
        {
            Some(Shape::Pane(Origin::Remote {
                typed: Destination::new(&server, &jumps, &key),
                server: inventory,
            }))
        }
        _ => None,
    }
}

/// A name, trimmed.
fn named(name: &str) -> Result<String, NameError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || printable(trimmed) != trimmed {
        return Err(NameError::Bad);
    }
    Ok(trimmed.to_owned())
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Workspaces {
    /// Reads the file; its absence gives no workspace. A file that cannot be
    /// read, or comes from a newer version, is an error: it must not be written
    /// over.
    pub fn load(file: &Path) -> Result<Self, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let damaged = |reason: &str| LoadError::Damaged(reason.to_owned());
        let mut content = String::new();
        match fs::File::open(file) {
            Ok(opened) => {
                let length = opened
                    .take(LARGEST + 1)
                    .read_to_string(&mut content)
                    .map_err(unreadable)?;
                if length as u64 > LARGEST {
                    return Err(damaged("the file is too large"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(unreadable(error)),
        }
        let wrong = |error: toml::de::Error| LoadError::Damaged(error.message().to_owned());
        // A newer file may hold what this version cannot even read.
        let table: toml::Table = toml::from_str(&content).map_err(wrong)?;
        let version = table.get("version").and_then(toml::Value::as_integer);
        if version.is_some_and(|version| version > i64::from(VERSION)) {
            return Err(LoadError::Newer);
        }
        let stored: Stored = toml::from_str(&content).map_err(wrong)?;
        if stored.version != VERSION {
            return Err(damaged("unknown version"));
        }
        let mut workspaces = Self::default();
        for workspace in stored.workspaces {
            let name = named(&workspace.name).map_err(|_| damaged("a name cannot be used"))?;
            if workspaces.rank(&name).is_some() {
                return Err(damaged("a name is given twice"));
            }
            let tabs = workspace
                .tabs
                .into_iter()
                .map(|tab| {
                    read(tab).filter(|shape| Arrangement::from_shape(shape.clone()).is_some())
                })
                .collect::<Option<Vec<_>>>()
                .filter(|tabs| !tabs.is_empty())
                .ok_or_else(|| damaged("a tab cannot be read"))?;
            workspaces.insert(Workspace { name, tabs });
        }
        Ok(workspaces)
    }

    /// Writes the file, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let stored = Stored {
            version: VERSION,
            workspaces: self
                .0
                .iter()
                .map(|workspace| StoredWorkspace {
                    name: workspace.name.clone(),
                    tabs: workspace
                        .tabs
                        .iter()
                        .map(|tab| written(tab, None))
                        .collect(),
                })
                .collect(),
        };
        let text = toml::to_string(&stored).map_err(io::Error::other)?;
        files::replace(file, text.as_bytes())
    }

    /// The workspaces, in the order of their names.
    pub fn all(&self) -> &[Workspace] {
        &self.0
    }

    fn rank(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|one| same(&one.name, name))
    }

    /// Puts a workspace at its place, and says which.
    fn insert(&mut self, workspace: Workspace) -> usize {
        let key = workspace.name.to_lowercase();
        let rank = self.0.partition_point(|one| one.name.to_lowercase() < key);
        self.0.insert(rank, workspace);
        rank
    }

    /// Keeps tabs under a name, in place of the workspace bearing it, and says
    /// where it now is.
    pub fn keep(&mut self, name: &str, tabs: Vec<Shape<Origin>>) -> Result<usize, NameError> {
        let name = named(name)?;
        if let Some(rank) = self.rank(&name) {
            self.0.remove(rank);
        }
        Ok(self.insert(Workspace { name, tabs }))
    }

    /// Renames a workspace, and says where it now is.
    pub fn rename(&mut self, rank: usize, name: &str) -> Result<usize, NameError> {
        let name = named(name)?;
        if rank >= self.0.len() {
            return Err(NameError::Gone);
        }
        if self.rank(&name).is_some_and(|other| other != rank) {
            return Err(NameError::Taken);
        }
        let mut workspace = self.0.remove(rank);
        workspace.name = name;
        Ok(self.insert(workspace))
    }

    /// Removes a workspace.
    pub fn remove(&mut self, rank: usize) -> Option<Workspace> {
        (rank < self.0.len()).then(|| self.0.remove(rank))
    }
}
