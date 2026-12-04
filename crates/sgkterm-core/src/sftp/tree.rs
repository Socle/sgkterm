// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Walking the folders of a server, or of this disk, before copying them, and
//! making the folders a copy needs.
//!
//! A walk goes no further than its bounds, and says so: what it did not see is
//! not to be copied. Links are never followed, here or there: they are counted
//! as left out, with devices and the names this disk does not keep.

use std::{
    collections::VecDeque,
    ffi::OsStr,
    fs, io,
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use russh_sftp::protocol::FileAttributes;

use super::{Files, FilesError, Kind, by, inside, is_a_place, kept_name, names_a_file};

/// How much of a tree a walk takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeBounds {
    /// The files kept.
    pub files: usize,
    /// The folders kept, the root not counted.
    pub folders: usize,
    /// How many folders deep: the folders of the root are at 1.
    pub depth: usize,
}

impl Default for TreeBounds {
    fn default() -> Self {
        Self {
            files: 20_000,
            folders: 5_000,
            depth: 32,
        }
    }
}

/// A file of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    /// Its path from the root, names joined by `/`.
    pub path: Vec<u8>,
    /// Its size in bytes.
    pub size: u64,
}

/// What a folder holds, to its depths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    /// The folders below the root, from it, parents before the folders they
    /// hold.
    pub folders: Vec<Vec<u8>>,
    /// The files, folder by folder.
    pub files: Vec<TreeFile>,
    /// What the files hold in all.
    pub bytes: u64,
    /// What was not taken: links, devices, names that are not kept, folders
    /// that may not be read.
    pub left_out: usize,
    /// Whether the walk went past a bound or was stopped: nothing of it is to
    /// be copied.
    pub cut: bool,
}

impl Tree {
    /// Whether the bounds allow one more file or folder; says so otherwise.
    fn room_for_file(&mut self, bounds: TreeBounds) -> bool {
        let room = self.files.len() < bounds.files;
        self.cut |= !room;
        room
    }

    fn room_for_folder(&mut self, bounds: TreeBounds, depth: usize) -> bool {
        let room = self.folders.len() < bounds.folders && depth <= bounds.depth;
        self.cut |= !room;
        room
    }

    fn add_file(&mut self, path: Vec<u8>, size: u64) {
        self.bytes = self.bytes.saturating_add(size);
        self.files.push(TreeFile { path, size });
    }
}

/// The path of `name` in the folder at `path` of a tree: both are relative.
fn below(path: &[u8], name: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return name.to_vec();
    }
    inside(path, name)
}

/// Why a folder was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderError {
    /// The server did not make it.
    Server(FilesError),
    /// This disk did not make it, and says why.
    Disk(String),
    /// Something that is no folder bears the name: a file, a link, a device.
    NotAFolder,
    /// Something bears the name already, and it was to be new.
    Taken,
    /// No folder may bear that name.
    Name,
}

impl From<FilesError> for FolderError {
    fn from(error: FilesError) -> Self {
        Self::Server(error)
    }
}

impl From<russh_sftp::client::error::Error> for FolderError {
    fn from(error: russh_sftp::client::error::Error) -> Self {
        Self::Server(error.into())
    }
}

/// Why something was not removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveError {
    /// The server did not remove it.
    Server(FilesError),
    /// This is no path to remove: not a whole path, the root, or one holding
    /// a `.` or a `..`.
    Name,
}

impl From<russh_sftp::client::error::Error> for RemoveError {
    fn from(error: russh_sftp::client::error::Error) -> Self {
        Self::Server(error.into())
    }
}

/// Whether a path may be asked to be removed.
fn removable(path: &[u8]) -> bool {
    is_a_place(path)
        && path.iter().any(|&byte| byte != b'/')
        && !path
            .split(|&byte| byte == b'/')
            .any(|name| matches!(name, b"." | b".."))
}

impl Files {
    /// Walks the folder at `root`, an absolute path, within `bounds`. `progress`
    /// is told how many files were found after each folder, and may stop the
    /// walk, which then says it is cut. A folder below that may not be read is
    /// left out; any other failure ends the walk.
    pub async fn walk(
        &self,
        root: &[u8],
        bounds: TreeBounds,
        progress: impl FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Tree, FilesError> {
        self.walk_in(root, bounds, false, progress).await
    }

    /// Walks the folder at `root` to remove it: as [`Files::walk`], except that
    /// everything is met. A link or a device is a file of no size, to be removed
    /// as itself, and no name is left out. Only what could not be read is.
    pub async fn walk_for_removal(
        &self,
        root: &[u8],
        bounds: TreeBounds,
        progress: impl FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Tree, FilesError> {
        self.walk_in(root, bounds, true, progress).await
    }

    /// Walks what was chosen in the folder `parent`, to remove it all: each
    /// folder as [`Files::walk_for_removal`] does, each file as itself. The
    /// paths are from `parent`, the folders chosen included.
    pub async fn walk_items_for_removal(
        &self,
        parent: &[u8],
        items: &[(Vec<u8>, bool)],
        bounds: TreeBounds,
        mut progress: impl FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Tree, FilesError> {
        let mut all = Tree::default();
        for (name, is_a_folder) in items {
            if !*is_a_folder {
                if all.room_for_file(bounds) {
                    all.add_file(name.clone(), 0);
                }
                continue;
            }
            if !all.room_for_folder(bounds, 1) {
                break;
            }
            all.folders.push(name.clone());
            let inside_it = inside(parent, name);
            let sub = self
                .walk_in(&inside_it, bounds, true, |_| ControlFlow::Continue(()))
                .await?;
            all.cut |= sub.cut;
            all.left_out += sub.left_out;
            for folder in sub.folders {
                all.folders.push(below(name, &folder));
            }
            for file in sub.files {
                all.add_file(below(name, &file.path), file.size);
            }
            all.cut |= all.files.len() > bounds.files || all.folders.len() > bounds.folders;
            if all.cut || progress(all.files.len()).is_break() {
                all.cut = true;
                break;
            }
        }
        Ok(all)
    }

    async fn walk_in(
        &self,
        root: &[u8],
        bounds: TreeBounds,
        removing: bool,
        mut progress: impl FnMut(usize) -> ControlFlow<()>,
    ) -> Result<Tree, FilesError> {
        let mut tree = Tree::default();
        // Each folder to read, from the root, and how deep it is.
        let mut waiting = VecDeque::from([(Vec::new(), 0)]);
        while let Some((path, depth)) = waiting.pop_front() {
            let folder = if path.is_empty() {
                root.to_vec()
            } else {
                inside(root, &path)
            };
            let listing = match self.list(&folder).await {
                Ok(listing) => listing,
                Err(FilesError::Denied | FilesError::Missing) if depth > 0 => {
                    tree.left_out += 1;
                    continue;
                }
                Err(error) => return Err(error),
            };
            tree.cut |= listing.cut;
            tree.left_out += listing.refused;
            for entry in &listing.entries {
                if tree.cut {
                    break;
                }
                // A name that is not kept here is not copied, but it is removed.
                if !removing && kept_name(&entry.name).is_none() {
                    tree.left_out += 1;
                    continue;
                }
                let at = below(&path, &entry.name);
                match (entry.kind, entry.size) {
                    (Kind::Folder, _) => {
                        if tree.room_for_folder(bounds, depth + 1) {
                            tree.folders.push(at.clone());
                            waiting.push_back((at, depth + 1));
                        }
                    }
                    (Kind::File, Some(size)) => {
                        if tree.room_for_file(bounds) {
                            tree.add_file(at, size);
                        }
                    }
                    // What a removal meets goes as itself, with nothing to count.
                    (_, size) if removing => {
                        if tree.room_for_file(bounds) {
                            tree.add_file(
                                at,
                                size.filter(|_| entry.kind == Kind::File).unwrap_or(0),
                            );
                        }
                    }
                    _ => tree.left_out += 1,
                }
            }
            if tree.cut || progress(tree.files.len()).is_break() {
                tree.cut = true;
                break;
            }
        }
        Ok(tree)
    }

    /// Makes the folder `name` in the folder `parent`, where nothing bears that
    /// name: unlike [`Files::make_folder`], a folder already there is refused.
    pub async fn create_folder(&self, parent: &[u8], name: &[u8]) -> Result<(), FolderError> {
        if !names_a_file(name) || matches!(name, b"." | b"..") || !is_a_place(parent) {
            return Err(FolderError::Name);
        }
        let path = inside(parent, name);
        match by(self.deadline(), self.session.lstat(path.as_slice())).await {
            Ok(_) => return Err(FolderError::Taken),
            Err(russh_sftp::client::error::Error::Status(status))
                if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile => {}
            Err(error) => return Err(error.into()),
        }
        let made = self.session.mkdir(path.as_slice(), FileAttributes::empty());
        match by(self.deadline(), made).await {
            Ok(_) => Ok(()),
            // Made meanwhile by another: that name is borne now.
            Err(error) => match by(self.deadline(), self.session.lstat(path.as_slice())).await {
                Ok(_) => Err(FolderError::Taken),
                Err(_) => Err(error.into()),
            },
        }
    }

    /// Gives what bears `name` in the folder `parent` the name `new`, in the
    /// same folder, where nothing bears it. What a folder holds goes with it.
    pub async fn rename_in(
        &self,
        parent: &[u8],
        name: &[u8],
        new: &[u8],
    ) -> Result<(), FolderError> {
        let alone = |name: &[u8]| names_a_file(name) && !matches!(name, b"." | b"..");
        if !alone(name) || !alone(new) || !is_a_place(parent) {
            return Err(FolderError::Name);
        }
        let (from, to) = (inside(parent, name), inside(parent, new));
        match by(self.deadline(), self.session.lstat(to.as_slice())).await {
            Ok(_) => return Err(FolderError::Taken),
            Err(russh_sftp::client::error::Error::Status(status))
                if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile => {}
            Err(error) => return Err(error.into()),
        }
        let renaming = self.session.rename(from.as_slice(), to.as_slice());
        match by(self.deadline(), renaming).await {
            Ok(_) => Ok(()),
            Err(error) => match by(self.deadline(), self.session.lstat(to.as_slice())).await {
                // Taken by another between the question and the renaming.
                Ok(_) => Err(FolderError::Taken),
                Err(_) => Err(error.into()),
            },
        }
    }

    /// Removes a file, a link or a device of the server: not what a link leads
    /// to, and not a folder.
    pub async fn remove_file(&self, path: &[u8]) -> Result<(), RemoveError> {
        if !removable(path) {
            return Err(RemoveError::Name);
        }
        by(self.deadline(), self.session.remove(path)).await?;
        Ok(())
    }

    /// Removes an empty folder of the server.
    pub async fn remove_folder(&self, path: &[u8]) -> Result<(), RemoveError> {
        if !removable(path) {
            return Err(RemoveError::Name);
        }
        by(self.deadline(), self.session.rmdir(path)).await?;
        Ok(())
    }

    /// Makes the folder `name` in the folder `parent`, unless one is there.
    /// Nothing is followed: a link bearing the name is no folder.
    pub async fn make_folder(&self, parent: &[u8], name: &[u8]) -> Result<(), FolderError> {
        if !names_a_file(name) || matches!(name, b"." | b"..") || !is_a_place(parent) {
            return Err(FolderError::Name);
        }
        let path = inside(parent, name);
        let found = by(self.deadline(), self.session.lstat(path.as_slice())).await;
        match found {
            Ok(found) => return Self::only_a_folder(found.attrs),
            Err(russh_sftp::client::error::Error::Status(status))
                if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile => {}
            Err(error) => return Err(error.into()),
        }
        let made = self.session.mkdir(path.as_slice(), FileAttributes::empty());
        match by(self.deadline(), made).await {
            Ok(_) => Ok(()),
            Err(error) => {
                // Made meanwhile by another: it is as good.
                let again = by(self.deadline(), self.session.lstat(path.as_slice())).await;
                match again {
                    Ok(found) => Self::only_a_folder(found.attrs),
                    Err(_) => Err(error.into()),
                }
            }
        }
    }

    fn only_a_folder(attributes: FileAttributes) -> Result<(), FolderError> {
        match Kind::of(attributes.permissions) {
            Kind::Folder => Ok(()),
            _ => Err(FolderError::NotAFolder),
        }
    }
}

/// Walks the folder at `root` of this disk, within `bounds`, as [`Files::walk`]
/// does for a server. It reads the disk: run it where that may wait.
pub fn walk_disk(
    root: &Path,
    bounds: TreeBounds,
    mut progress: impl FnMut(usize) -> ControlFlow<()>,
) -> io::Result<Tree> {
    let mut tree = Tree::default();
    let mut waiting = VecDeque::from([(Vec::new(), PathBuf::from(root), 0)]);
    while let Some((path, folder, depth)) = waiting.pop_front() {
        let read = fs::read_dir(&folder).and_then(|read| read.collect::<io::Result<Vec<_>>>());
        let mut entries = match read {
            Ok(entries) => entries,
            Err(_) if depth > 0 => {
                tree.left_out += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if tree.cut {
                break;
            }
            let name = entry.file_name().as_encoded_bytes().to_vec();
            if !names_a_file(&name) {
                tree.left_out += 1;
                continue;
            }
            let at = below(&path, &name);
            // Not followed: what a link leads to is not asked.
            let Ok(kind) = entry.file_type() else {
                tree.left_out += 1;
                continue;
            };
            if kind.is_dir() {
                if tree.room_for_folder(bounds, depth + 1) {
                    tree.folders.push(at.clone());
                    waiting.push_back((at, entry.path(), depth + 1));
                }
            } else if kind.is_file() {
                let Ok(found) = entry.metadata() else {
                    tree.left_out += 1;
                    continue;
                };
                if tree.room_for_file(bounds) {
                    tree.add_file(at, found.len());
                }
            } else {
                tree.left_out += 1;
            }
        }
        if tree.cut || progress(tree.files.len()).is_break() {
            tree.cut = true;
            break;
        }
    }
    Ok(tree)
}

/// Makes the folder `name` in `parent` on this disk, unless one is there, and
/// gives its path. Nothing is followed: a link bearing the name is no folder,
/// so that nothing goes through it.
pub fn make_disk_folder(parent: &Path, name: &OsStr) -> Result<PathBuf, FolderError> {
    if kept_name(name.as_encoded_bytes()).as_deref() != Some(name) {
        return Err(FolderError::Name);
    }
    let path = parent.join(name);
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_dir() => return Ok(path),
        Ok(_) => return Err(FolderError::NotAFolder),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(FolderError::Disk(error.to_string())),
    }
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        // Made meanwhile by another.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            match fs::symlink_metadata(&path) {
                Ok(found) if found.is_dir() => Ok(path),
                _ => Err(FolderError::NotAFolder),
            }
        }
        Err(error) => Err(FolderError::Disk(error.to_string())),
    }
}
