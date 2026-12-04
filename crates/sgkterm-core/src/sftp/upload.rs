// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sending a file of this disk to a server.
//!
//! Nothing there is replaced unless chosen, and the way it is. A file is sent
//! under another name, in its folder, and takes its own once whole, unless the
//! one there was chosen to be written over.

use std::{
    io,
    ops::ControlFlow,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use futures_util::stream::{FuturesOrdered, StreamExt};
use russh_sftp::{
    client::error::Error,
    protocol::{FileAttributes, OpenFlags, SftpHandle},
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
    time::timeout,
};

use super::{
    CHUNK, CLOSING, Files, FilesError, IN_FLIGHT, Kind, TAIL, by, inside, is_a_place, is_end,
    local_name, names_a_file, part_ending,
};

/// The rights no file sent is without: it can be written anew.
pub(super) const OWNER_WRITES: u32 = 0o200;
/// The rights a file sent takes from another: reading, writing and running,
/// nothing that lends an identity.
pub(super) const ORDINARY: u32 = 0o777;
/// The rights of a file on its way to replace another.
pub(super) const OWNER_ONLY: u32 = 0o600;

/// What is to become of a file already bearing the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// It stays: nothing is replaced.
    New,
    /// A new file takes its place at once. The owner, the access lists and the
    /// other names of the old one are not those of the new one, and a link is
    /// replaced by a file.
    Rename,
    /// It is written over where it is, or where a link leads: it keeps all it
    /// is, and is not whole until the sending ends.
    InPlace,
}

/// A file to send, and what was chosen about it.
#[derive(Debug, Clone, Copy)]
pub struct Upload<'a> {
    /// The file on this disk.
    pub from: &'a Path,
    /// The folder of the server: an absolute path.
    pub folder: &'a [u8],
    /// Its name there.
    pub name: &'a [u8],
    /// What is to become of what bears that name.
    pub way: Way,
    /// Whether what an earlier sending left is to be dropped.
    pub restart: bool,
    /// Whether what an earlier sending left is to be gone on with, once its end
    /// is seen to be that of the file. Dropping wins over it. A file written over
    /// leaves no part to go on with.
    pub resume: bool,
    /// What the file already there was when last seen: it is not gone over when
    /// it is no longer so.
    pub expect: Option<Expect>,
}

/// A file sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploaded {
    /// Where it is on the server.
    pub path: Vec<u8>,
    /// How many bytes it holds.
    pub bytes: u64,
    /// Whether the source was written to while a file was being written over:
    /// what the server holds may not be what it is.
    pub changed: bool,
    /// When the server says the file was last written, once sent.
    pub modified: Option<u32>,
}

/// What a file of the server was when it was last seen: a sending that goes
/// over it is refused when it is no longer so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expect {
    /// Its size in bytes.
    pub size: Option<u64>,
    /// When it was last written, in seconds since 1970.
    pub modified: Option<u32>,
}

/// What bears the name on the server, and how it may be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Present {
    /// What it is, a link not followed.
    pub kind: Kind,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// When it was last written, in seconds since 1970.
    pub modified: Option<u32>,
    /// Whether [`Way::Rename`] can work.
    pub by_rename: bool,
    /// Whether [`Way::InPlace`] can work.
    pub in_place: bool,
}

/// Why a file was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadError {
    /// The server did not take it.
    Server(FilesError),
    /// This disk did not give it, and says why.
    Local(String),
    /// What is to be sent holds no bytes to send: a folder, a device.
    NotAFile,
    /// No file may bear that name, or the folder is no place of the server.
    Name,
    /// Something bears the name, and what was chosen does not replace it.
    Taken(Present),
    /// The file there is no longer what it was when last seen.
    Stale(Present),
    /// An earlier sending left a part of it.
    Partial,
    /// What an earlier sending left is not the start of this file.
    Mismatch,
    /// The source ended before its size: nothing of it is kept.
    Shorter,
    /// The source was written to meanwhile: nothing was put in place.
    Changed,
    /// The user stopped it.
    Stopped,
    /// The file of the server was being written over, and is not whole.
    Incomplete(Box<UploadError>),
}

impl From<FilesError> for UploadError {
    fn from(error: FilesError) -> Self {
        Self::Server(error)
    }
}

impl From<Error> for UploadError {
    fn from(error: Error) -> Self {
        Self::Server(error.into())
    }
}

impl From<io::Error> for UploadError {
    fn from(error: io::Error) -> Self {
        Self::Local(error.to_string())
    }
}

/// The file of this disk being sent.
struct Source {
    file: File,
    size: u64,
    written: Option<SystemTime>,
    /// The ordinary rights it is sent with.
    rights: u32,
}

impl Source {
    async fn open(path: &Path) -> Result<Self, UploadError> {
        // Asked before opening: opening a pipe would wait for its other end.
        if !tokio::fs::metadata(path).await?.is_file() {
            return Err(UploadError::NotAFile);
        }
        let file = File::open(path).await?;
        let found = file.metadata().await?;
        if !found.is_file() {
            return Err(UploadError::NotAFile);
        }
        #[cfg(unix)]
        let rights = std::os::unix::fs::PermissionsExt::mode(&found.permissions());
        #[cfg(not(unix))]
        let rights = 0o644;
        Ok(Self {
            file,
            size: found.len(),
            written: found.modified().ok(),
            rights: (rights & ORDINARY) | OWNER_WRITES,
        })
    }

    /// When it was last written, in the seconds the protocol counts.
    fn seconds(&self) -> u32 {
        let since = self
            .written
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        since.map_or(0, |since| {
            u32::try_from(since.as_secs()).unwrap_or(u32::MAX)
        })
    }

    /// Whether it was written to since it was opened, once read whole.
    async fn changed(&mut self) -> io::Result<bool> {
        let more = self.file.read(&mut [0]).await? > 0;
        let now = self.file.metadata().await?;
        Ok(more || now.len() != self.size || now.modified().ok() != self.written)
    }
}

/// The name a file not whole yet is sent under.
fn part_name(name: &[u8], source: &Source) -> Vec<u8> {
    part_named(name, source.size, source.seconds())
}

/// The name a file of that size and date, not whole yet, is written under.
pub(super) fn part_named(name: &[u8], size: u64, seconds: u32) -> Vec<u8> {
    let ending = part_ending(size, seconds);
    let mut kept = name.len().min(local_name::LONGEST - ending.len());
    // A name that is text is cut between two letters.
    if let Ok(text) = std::str::from_utf8(name) {
        kept = text.floor_char_boundary(kept);
    }
    [&name[..kept], ending.as_bytes()].concat()
}

pub(super) fn rights(rights: u32) -> FileAttributes {
    FileAttributes {
        permissions: Some(rights),
        ..FileAttributes::empty()
    }
}

/// Whether a file may be put where this is.
pub(super) fn replaceable(kind: Kind) -> bool {
    matches!(kind, Kind::File | Kind::Link)
}

/// Where a file goes, and under which other name it is sent.
pub(super) struct Target {
    pub(super) path: Vec<u8>,
    pub(super) part: Vec<u8>,
}

impl Files {
    /// Sends a file. `progress` is told the bytes the server holds and those to
    /// send, before anything is asked of it and after each writing, and may stop
    /// the sending. One that does not end keeps what was sent under a name of its
    /// own, unless it was writing over a file.
    pub async fn upload(
        &self,
        upload: Upload<'_>,
        mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Uploaded, UploadError> {
        let named = names_a_file(upload.name) && upload.name != b"." && upload.name != b"..";
        if !named || !is_a_place(upload.folder) {
            return Err(UploadError::Name);
        }
        let source = Source::open(upload.from).await?;
        if progress(0, source.size).is_break() {
            return Err(UploadError::Stopped);
        }
        let target = Target {
            path: inside(upload.folder, upload.name),
            part: inside(upload.folder, &part_name(upload.name, &source)),
        };
        let Some(there) = self.borne(&target.path).await? else {
            return self.beside(upload, source, target, false, progress).await;
        };
        if let Some(expect) = upload.expect
            && (there.size, there.mtime) != (expect.size, expect.modified)
        {
            let present = self.present(&target, there).await?;
            return Err(UploadError::Stale(present));
        }
        let kind = Kind::of(there.permissions);
        let chosen = match upload.way {
            Way::New => false,
            Way::Rename => self.renames && replaceable(kind),
            Way::InPlace => replaceable(kind) && self.leads_to_a_file(&target.path).await?,
        };
        if !chosen {
            let present = self.present(&target, there).await?;
            return Err(UploadError::Taken(present));
        }
        if upload.way == Way::InPlace {
            self.over(source, target.path, progress).await
        } else {
            self.beside(upload, source, target, true, progress).await
        }
    }

    /// What bears a path of the server, a link not followed.
    pub(super) async fn borne(&self, path: &[u8]) -> Result<Option<FileAttributes>, FilesError> {
        match by(self.deadline(), self.session.lstat(path)).await {
            Ok(found) => Ok(Some(found.attrs)),
            Err(error) => match error.into() {
                FilesError::Missing => Ok(None),
                other => Err(other),
            },
        }
    }

    /// What a path of the server leads to.
    pub(super) async fn led_to(&self, path: &[u8]) -> Result<Option<FileAttributes>, FilesError> {
        match by(self.deadline(), self.session.stat(path)).await {
            Ok(found) => Ok(Some(found.attrs)),
            Err(error) => match error.into() {
                FilesError::Missing => Ok(None),
                other => Err(other),
            },
        }
    }

    async fn leads_to_a_file(&self, path: &[u8]) -> Result<bool, FilesError> {
        let found = self.led_to(path).await?;
        Ok(found.is_some_and(|found| Kind::of(found.permissions) == Kind::File))
    }

    /// Opens a file and closes it at once, to know whether it may be: nothing
    /// is changed in it. Says whether the server let it.
    async fn tries(&self, path: &[u8], flags: OpenFlags) -> Result<bool, FilesError> {
        let opening = self.session.open(path, flags, rights(OWNER_ONLY));
        match by(self.deadline(), opening).await {
            Ok(opened) => {
                let _ = timeout(CLOSING, self.session.close(opened.handle)).await;
                Ok(true)
            }
            Err(error) => match error.into() {
                FilesError::Lost => Err(FilesError::Lost),
                _ => Ok(false),
            },
        }
    }

    /// What is there, with the ways of replacing it that can work.
    pub(super) async fn present(
        &self,
        target: &Target,
        there: FileAttributes,
    ) -> Result<Present, FilesError> {
        let kind = Kind::of(there.permissions);
        let mut by_rename = false;
        if self.renames && replaceable(kind) {
            // A file can be renamed where one can be created.
            let new = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
            if self.tries(&target.part, new).await? {
                let removing = self.session.remove(target.part.as_slice());
                let _ = timeout(CLOSING, removing).await;
                by_rename = true;
            } else {
                by_rename = self.borne(&target.part).await?.is_some();
            }
        }
        let in_place = replaceable(kind)
            && self.leads_to_a_file(&target.path).await?
            && self.tries(&target.path, OpenFlags::WRITE).await?;
        Ok(Present {
            kind,
            size: there.size,
            modified: there.mtime,
            by_rename,
            in_place,
        })
    }

    /// Sends under another name, then gives the file its own.
    async fn beside(
        &self,
        upload: Upload<'_>,
        mut source: Source,
        target: Target,
        replaces: bool,
        progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Uploaded, UploadError> {
        let part = target.part.as_slice();
        let mut start = 0;
        let mut left = self.borne(part).await?;
        if left.is_some() && upload.restart {
            by(self.deadline(), self.session.remove(part)).await?;
            left = None;
        }
        if let Some(found) = &left {
            if !upload.resume {
                return Err(UploadError::Partial);
            }
            start = self.resumable_there(part, found, &mut source).await?;
        }
        // The rights of the file replaced are those the new one takes, once
        // whole: until then its owner alone reads it.
        let old = if replaces {
            let found = self.led_to(&target.path).await?;
            found.and_then(|found| found.permissions)
        } else {
            None
        };
        let created = if replaces { OWNER_ONLY } else { source.rights };
        // A part gone on with is written to where it stands, not created.
        let flags = if left.is_some() {
            OpenFlags::WRITE
        } else {
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE
        };
        let opening = self.session.open(part, flags, rights(created));
        let handle = by(self.deadline(), opening).await?.handle;
        let (held, poured) = self
            .pour(handle.clone(), &mut source, start, progress)
            .await;
        let ready = async {
            poured?;
            if source.changed().await? {
                return Err(UploadError::Changed);
            }
            self.holds(handle.clone(), source.size).await?;
            if replaces {
                let kept = old.map_or(source.rights, |old| old & ORDINARY);
                let giving = self.session.fsetstat(handle.clone(), rights(kept));
                by(self.deadline(), giving).await?;
            }
            self.flush(handle.clone()).await
        }
        .await;
        if let Err(error) = self.end(handle, held, ready).await {
            // A part of nothing, or of a file that is no longer, is of no use.
            if held == 0 || matches!(error, UploadError::Shorter | UploadError::Changed) {
                let _ = timeout(CLOSING, self.session.remove(part)).await;
            }
            return Err(error);
        }
        let renamed = if replaces {
            let renaming = self.session.posix_rename(part, target.path.as_slice());
            by(self.deadline(), renaming).await
        } else {
            // This renaming goes over nothing.
            let renaming = self.session.rename(part, target.path.as_slice());
            by(self.deadline(), renaming).await
        };
        if let Err(error) = renamed {
            let error = FilesError::from(error);
            if !replaces
                && error != FilesError::Lost
                && let Some(there) = self.borne(&target.path).await?
            {
                let present = self.present(&target, there).await?;
                return Err(UploadError::Taken(present));
            }
            return Err(error.into());
        }
        let modified = self.modified_of(&target.path).await;
        Ok(Uploaded {
            path: target.path,
            bytes: source.size,
            changed: false,
            modified,
        })
    }

    /// When the server says a file was last written; nothing when it does not
    /// say, which the sending does not depend on.
    async fn modified_of(&self, path: &[u8]) -> Option<u32> {
        self.led_to(path)
            .await
            .ok()
            .flatten()
            .and_then(|found| found.mtime)
    }

    /// Writes over the file at `path`, or where it leads.
    async fn over(
        &self,
        mut source: Source,
        path: Vec<u8>,
        progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Uploaded, UploadError> {
        let emptied = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE;
        let opening = self
            .session
            .open(path.as_slice(), emptied, rights(source.rights));
        let handle = match by(self.deadline(), opening).await {
            Ok(opened) => opened.handle,
            Err(error) => {
                return Err(match FilesError::from(error) {
                    // Unanswered, it may have been emptied.
                    FilesError::Lost => UploadError::Incomplete(Box::new(FilesError::Lost.into())),
                    refused => refused.into(),
                });
            }
        };
        let (held, poured) = self.pour(handle.clone(), &mut source, 0, progress).await;
        let mut changed = false;
        let ready = async {
            poured?;
            changed = source.changed().await?;
            self.holds(handle.clone(), source.size).await?;
            self.flush(handle.clone()).await
        }
        .await;
        match self.end(handle, held, ready).await {
            Ok(()) => Ok(Uploaded {
                modified: self.modified_of(&path).await,
                path,
                bytes: source.size,
                changed,
            }),
            Err(error) => Err(UploadError::Incomplete(Box::new(error))),
        }
    }

    /// One writing, with how much it holds.
    async fn put(
        &self,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> (usize, Result<(), Error>) {
        let length = data.len();
        let answer = self.session.write(handle, offset, data).await;
        (length, answer.map(drop))
    }

    /// Writes the source, and says how many bytes from its start the server
    /// holds.
    async fn pour(
        &self,
        handle: SftpHandle,
        source: &mut Source,
        start: u64,
        mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> (u64, Result<(), UploadError>) {
        let size = source.size;
        let mut read = start;
        let mut held = start;
        let mut flight = FuturesOrdered::new();
        let poured = async {
            loop {
                // There is nothing left to stop once all is there.
                if progress(held, size).is_break() && held < size {
                    return Err(UploadError::Stopped);
                }
                while flight.len() < IN_FLIGHT && read < size {
                    let length = u32::try_from(size - read).map_or(CHUNK, |left| left.min(CHUNK));
                    let mut data = vec![0; length as usize];
                    if let Err(error) = source.file.read_exact(&mut data).await {
                        return Err(match error.kind() {
                            io::ErrorKind::UnexpectedEof => UploadError::Shorter,
                            _ => error.into(),
                        });
                    }
                    flight.push_back(self.put(handle.clone(), read, data));
                    read += u64::from(length);
                }
                let next = timeout(self.bounds.within, flight.next()).await;
                let Some((length, answer)) = next.map_err(|_| FilesError::Lost)? else {
                    return Ok(());
                };
                answer?;
                held += length as u64;
            }
        }
        .await;
        (held, poured)
    }

    /// How much of a part left on the server may be kept: its length, once its
    /// end is seen to be that of the file, which is then read from there. That is
    /// no proof of the rest, which is not read.
    async fn resumable_there(
        &self,
        part: &[u8],
        found: &FileAttributes,
        source: &mut Source,
    ) -> Result<u64, UploadError> {
        let held = match (Kind::of(found.permissions), found.size) {
            (Kind::File, Some(held)) if held <= source.size => held,
            _ => return Err(UploadError::Mismatch),
        };
        let tail = held.min(TAIL);
        if tail > 0 {
            let there = self.read_part(part, held - tail, tail).await?;
            let mut here = vec![0; usize::try_from(tail).unwrap_or(0)];
            source.file.seek(io::SeekFrom::Start(held - tail)).await?;
            source.file.read_exact(&mut here).await?;
            if here != there {
                return Err(UploadError::Mismatch);
            }
        }
        source.file.seek(io::SeekFrom::Start(held)).await?;
        Ok(held)
    }

    /// Reads `length` bytes of a file of the server from `offset`.
    async fn read_part(
        &self,
        path: &[u8],
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, UploadError> {
        let opening = self
            .session
            .open(path, OpenFlags::READ, FileAttributes::empty());
        let handle = by(self.deadline(), opening).await?.handle;
        let mut bytes = Vec::new();
        let read = async {
            while (bytes.len() as u64) < length {
                let at = offset + bytes.len() as u64;
                let rest = length - bytes.len() as u64;
                let asked = u32::try_from(rest).map_or(CHUNK, |left| left.min(CHUNK));
                let reading = self.session.read(handle.clone(), at, asked);
                match by(self.deadline(), reading).await {
                    Ok(data) if !data.data.is_empty() && data.data.len() <= asked as usize => {
                        bytes.extend_from_slice(&data.data);
                    }
                    Ok(_) => return Err(UploadError::Mismatch),
                    Err(error) if is_end(&error) => return Err(UploadError::Mismatch),
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(())
        }
        .await;
        let _ = timeout(CLOSING, self.session.close(handle)).await;
        read.map(|()| bytes)
    }

    /// Whether the server holds the whole of what was sent.
    pub(super) async fn holds(&self, handle: SftpHandle, size: u64) -> Result<(), UploadError> {
        let found = by(self.deadline(), self.session.fstat(handle)).await?;
        if found.attrs.size.is_some_and(|held| held != size) {
            let why = "the server does not hold what was sent";
            return Err(FilesError::Unreadable(why.to_owned()).into());
        }
        Ok(())
    }

    /// Has the file put on the disk of the server, where it can be asked.
    pub(super) async fn flush(&self, handle: SftpHandle) -> Result<(), UploadError> {
        if self.syncs {
            by(self.deadline(), self.session.fsync(handle)).await?;
        }
        Ok(())
    }

    /// Closes the file written. A server may only then say that it could not
    /// keep it. After a failure, what follows the bytes held is cut off, so that
    /// what stays is the start of the source.
    async fn end(
        &self,
        handle: SftpHandle,
        held: u64,
        ready: Result<(), UploadError>,
    ) -> Result<(), UploadError> {
        if ready.is_err() {
            let cut = FileAttributes {
                size: Some(held),
                ..FileAttributes::empty()
            };
            let cutting = self.session.fsetstat(handle.clone(), cut);
            let _ = timeout(CLOSING, cutting).await;
            let _ = timeout(CLOSING, self.session.close(handle)).await;
            return ready;
        }
        by(self.deadline(), self.session.close(handle)).await?;
        Ok(())
    }
}
