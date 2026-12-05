// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files of what the user saves: workspaces, snippets and tunnels. Each is read anew before it is
//! changed, and never written over when it cannot be read.

use std::path::PathBuf;

use sgkterm_core::{
    arrangement::Shape,
    i18n::{Language, Text},
    import,
    origin::Origin,
    snippets::Snippets,
    tunnels::Tunnels,
    workspaces::{NameError, Workspaces},
};

use crate::preferences;

const WORKSPACES: &str = "workspaces.toml";
const SNIPPETS: &str = "snippets.toml";
const TUNNELS: &str = "tunnels.toml";

fn file(name: &str, language: Language) -> Result<PathBuf, String> {
    preferences::folder()
        .map(|folder| folder.join(name))
        .ok_or_else(|| language.text(Text::NoHomeFolder).to_owned())
}

/// The workspaces kept.
pub fn workspaces(language: Language) -> Result<Workspaces, String> {
    Workspaces::load(&file(WORKSPACES, language)?)
        .map_err(|error| language.file_left_alone(WORKSPACES, &error))
}

fn change(
    language: Language,
    act: impl FnOnce(&mut Workspaces) -> Result<(), NameError>,
) -> Result<(), String> {
    let mut kept = workspaces(language)?;
    act(&mut kept).map_err(|error| language.name_error(error).to_owned())?;
    kept.save(&file(WORKSPACES, language)?)
        .map_err(|error| error.to_string())
}

/// Keeps a tab under a name.
pub fn keep(name: &str, tab: Shape<Origin>, language: Language) -> Result<(), String> {
    change(language, |kept| kept.keep(name, vec![tab]).map(|_| ()))
}

fn rank(kept: &Workspaces, name: &str) -> Result<usize, NameError> {
    kept.all()
        .iter()
        .position(|one| one.name == name)
        .ok_or(NameError::Gone)
}

/// Renames a workspace.
pub fn rename(name: &str, new: &str, language: Language) -> Result<(), String> {
    change(language, |kept| {
        let rank = rank(kept, name)?;
        kept.rename(rank, new).map(|_| ())
    })
}

/// Removes a workspace.
pub fn remove(name: &str, language: Language) -> Result<(), String> {
    change(language, |kept| {
        let rank = rank(kept, name)?;
        kept.remove(rank);
        Ok(())
    })
}

/// The snippets kept.
pub fn snippets(language: Language) -> Result<Snippets, String> {
    Snippets::load(&file(SNIPPETS, language)?)
        .map_err(|error| language.file_left_alone(SNIPPETS, &error))
}

/// Writes the snippets, as read just before and changed.
pub fn write_snippets(snippets: &Snippets, language: Language) -> Result<(), String> {
    snippets
        .save(&file(SNIPPETS, language)?)
        .map_err(|error| error.to_string())
}

/// Keeps a copy of the snippets beside, before an import changes them.
pub fn keep_snippets(language: Language) -> Result<(), String> {
    import::keep_copy(&file(SNIPPETS, language)?).map_err(|error| error.to_string())
}

/// Removes a snippet, and gives those left.
pub fn remove_snippet(id: u64, language: Language) -> Result<Snippets, String> {
    let mut kept = snippets(language)?;
    kept.remove(id);
    write_snippets(&kept, language)?;
    Ok(kept)
}

/// The tunnels kept.
pub fn tunnels(language: Language) -> Result<Tunnels, String> {
    Tunnels::load(&file(TUNNELS, language)?)
        .map_err(|error| language.file_left_alone(TUNNELS, &error))
}

/// Writes the tunnels, as read just before and changed.
pub fn write_tunnels(tunnels: &Tunnels, language: Language) -> Result<(), String> {
    tunnels
        .save(&file(TUNNELS, language)?)
        .map_err(|error| error.to_string())
}

/// Removes a tunnel.
pub fn remove_tunnel(id: u64, language: Language) -> Result<(), String> {
    let mut kept = tunnels(language)?;
    kept.remove(id);
    write_tunnels(&kept, language)
}
