// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One SGKterm at a time for a folder, whose files two would write over each
//! other, and starting a new folder from the files of another.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, DirEntry, File, TryLockError},
    io,
    path::{Path, PathBuf},
};

/// The file locked by the one using a folder.
const LOCK: &str = "instance.lock";
/// Says that a folder was started from once.
const STARTED: &str = "started";
/// What SGKterm makes in its folder on its own, which holds nothing of the user
/// worth copying.
const OWN: [&str; 4] = [LOCK, STARTED, "bundle.krb5.conf", "window.toml"];

/// A folder in use, as long as this lasts.
#[derive(Debug)]
pub struct Claim {
    _lock: File,
}

/// Why a folder cannot be claimed.
#[derive(Debug)]
pub enum ClaimError {
    /// Another SGKterm uses it.
    AlreadyOpen,
    /// It cannot be made or locked.
    Io(io::Error),
}

impl Claim {
    /// Claims a folder, made if need be.
    pub fn of(folder: &Path) -> Result<Self, ClaimError> {
        fs::create_dir_all(folder).map_err(ClaimError::Io)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(LOCK))
            .map_err(ClaimError::Io)?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(ClaimError::AlreadyOpen),
            Err(TryLockError::Error(error)) => Err(ClaimError::Io(error)),
        }
    }
}

fn own(name: &OsStr) -> bool {
    OWN.iter().any(|own| name == *own)
}

/// What a folder holds of the user, by name; nothing when it is absent.
fn held(folder: &Path) -> io::Result<Vec<OsString>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut held = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        if !own(&name) {
            held.push(name);
        }
    }
    Ok(held)
}

/// Whether a folder holds nothing of the user and was never started from.
pub fn is_first_start(folder: &Path) -> bool {
    !folder.join(STARTED).exists() && held(folder).is_ok_and(|held| held.is_empty())
}

/// Notes that a folder was started from.
pub fn mark_started(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join(STARTED), "")
}

/// Whether a folder holds files of the user.
pub fn holds_files(folder: &Path) -> bool {
    held(folder).is_ok_and(|held| !held.is_empty())
}

/// A folder beside `folder` that does not exist yet.
fn aside(folder: &Path) -> PathBuf {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|rank| folder.with_file_name(format!("{name} before copy {rank}")))
        .find(|place| !place.exists())
        .unwrap_or_default()
}

/// Copies what the user keeps in the folder `from` into `to`. What `to` held of
/// theirs is first moved into a folder beside it, which is given back. Links are
/// not followed; each file keeps its permissions.
pub fn copy_data(from: &Path, to: &Path) -> io::Result<Option<PathBuf>> {
    // Nothing moves unless there is something to bring.
    let wanted = fs::read_dir(from)?;
    let there = held(to)?;
    let kept = if there.is_empty() {
        None
    } else {
        let place = aside(to);
        fs::create_dir(&place)?;
        for name in there {
            fs::rename(to.join(&name), place.join(&name))?;
        }
        Some(place)
    };
    fs::create_dir_all(to)?;
    for entry in wanted {
        let entry = entry?;
        if !own(&entry.file_name()) {
            copy(&entry, to)?;
        }
    }
    Ok(kept)
}

/// Copies the files of the user from `from` into `to` when `to` was never used,
/// leaving `from` as it was. Says whether it did.
pub fn take_over(from: &Path, to: &Path) -> io::Result<bool> {
    if !is_first_start(to) || !holds_files(from) {
        return Ok(false);
    }
    copy_data(from, to)?;
    Ok(true)
}

fn copy(entry: &DirEntry, into: &Path) -> io::Result<()> {
    let kind = entry.file_type()?;
    let place = into.join(entry.file_name());
    if kind.is_dir() {
        fs::create_dir_all(&place)?;
        for inner in fs::read_dir(entry.path())? {
            copy(&inner?, &place)?;
        }
    } else if kind.is_file() {
        fs::copy(entry.path(), place)?;
    }
    Ok(())
}
