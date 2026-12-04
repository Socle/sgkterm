// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The local side of editing a file of a server: the private folders where the
//! files wait to be edited, and how to read what a local file looks like.

use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process,
    time::{SystemTime, UNIX_EPOCH},
};

use sgkterm_core::edit::Stamp;

use crate::preferences;

/// The file kept in the folder of an edit whose file never reached the server.
const UNSENT: &str = ".unsent";

/// The folder holding all the edits, in the folder of the files of the edition.
fn root() -> Option<PathBuf> {
    Some(preferences::folder()?.join("edits"))
}

/// Makes a folder of its own for an edit: nobody else can read it.
pub fn new_folder() -> io::Result<PathBuf> {
    let root = root().ok_or_else(|| io::Error::other("no folder"))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&root)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = root.join(format!("{}-{nanos}", process::id()));
    fs::DirBuilder::new().mode(0o700).create(&folder)?;
    Ok(folder)
}

/// What a file looks like, when it is one.
pub fn stamp(path: &Path) -> Option<Stamp> {
    let found = fs::metadata(path).ok()?;
    if !found.is_file() {
        return None;
    }
    let modified = u64::try_from(found.mtime()).ok()?;
    let nanos = u64::try_from(found.mtime_nsec()).ok()?;
    Some(Stamp {
        size: found.len(),
        modified: modified.saturating_mul(1_000_000_000).saturating_add(nanos),
    })
}

/// Ends an edit: its folder goes, unless what was saved never reached the
/// server, in which case it stays, and says why.
pub fn end(folder: &Path, keep: bool) {
    if keep {
        let _ = fs::write(folder.join(UNSENT), b"");
    } else {
        let _ = fs::remove_dir_all(folder);
    }
}

/// Removes the folders of the edits of an earlier run, but those that keep what
/// was never sent.
pub fn sweep() {
    let Some(root) = root() else {
        return;
    };
    let Ok(found) = fs::read_dir(root) else {
        return;
    };
    for folder in found.flatten().map(|entry| entry.path()) {
        if folder.is_dir() && !folder.join(UNSENT).exists() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}
