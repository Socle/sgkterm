// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fetching a file of a server onto this disk.
//!
//! It is written under another name, in the folder chosen, and takes its own
//! once whole. Nothing already there is replaced unless chosen, no link of this
//! disk is followed, and what arrives may not be run.

use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Seek},
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use futures_util::stream::{FuturesOrdered, StreamExt};
use russh_sftp::{
    client::error::Error,
    protocol::{FileAttributes, OpenFlags, SftpHandle},
};
use tokio::{io::AsyncWriteExt, time::timeout};

use super::{
    CHUNK, CLOSING, Files, FilesError, IN_FLIGHT, Kind, TAIL, by, is_end, kept_name, local_name,
    part_ending,
};

/// Marks a file as come from elsewhere, so that the system looks at it before
/// opening it.
pub type Mark<'a> = dyn Fn(&fs::File) -> io::Result<()> + Send + Sync + 'a;

/// A file to fetch, and what was chosen about it.
#[derive(Clone, Copy)]
pub struct Fetch<'a> {
    /// Its path on the server.
    pub from: &'a [u8],
    /// The folder chosen on this disk.
    pub folder: &'a Path,
    /// Its name there: see [`kept_name`].
    pub name: &'a OsStr,
    /// Whether a file or a link bearing that name is to be replaced.
    pub replace: bool,
    /// Whether what an earlier fetching left is to be dropped.
    pub restart: bool,
    /// Whether what an earlier fetching left is to be gone on with, once its end
    /// is seen to be that of the file. Dropping wins over it.
    pub resume: bool,
    /// Called on the file before anything is written in it.
    pub mark: &'a Mark<'a>,
}

/// A file fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// Where it is.
    pub file: PathBuf,
    /// How many bytes it holds.
    pub bytes: u64,
    /// Whether the server's file was written to meanwhile, or holds more than it
    /// announced: what is here may not be what it is.
    pub changed: bool,
    /// When the server says its file was last written, in seconds since 1970.
    pub modified: Option<u32>,
}

/// Why a file was not fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The server did not give it.
    Server(FilesError),
    /// What is there holds no bytes to fetch: a folder, a device.
    NotAFile,
    /// This disk takes no such name, or it leads out of the folder.
    Name,
    /// Something bears the name already.
    Taken,
    /// An earlier fetching left a part of it.
    Partial,
    /// What an earlier fetching left is not the start of this file.
    Mismatch,
    /// It ended before the size announced: nothing of it is kept.
    Shorter,
    /// The user stopped it.
    Stopped,
    /// This disk refused, and says why.
    Disk(String),
}

impl From<FilesError> for FetchError {
    fn from(error: FilesError) -> Self {
        Self::Server(error)
    }
}

impl From<Error> for FetchError {
    fn from(error: Error) -> Self {
        Self::Server(error.into())
    }
}

impl From<io::Error> for FetchError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error.to_string())
    }
}

fn unreadable(why: &str) -> FetchError {
    FilesError::Unreadable(why.to_owned()).into()
}

/// What a server says of a file to fetch.
#[derive(Clone, Copy)]
struct Source {
    size: u64,
    modified: Option<u32>,
    permissions: Option<u32>,
}

impl Source {
    fn of(attributes: FileAttributes) -> Result<Self, FetchError> {
        if Kind::of(attributes.permissions) != Kind::File {
            return Err(FetchError::NotAFile);
        }
        let Some(size) = attributes.size else {
            return Err(unreadable("the server does not say the size of the file"));
        };
        Ok(Self {
            size,
            modified: attributes.mtime,
            permissions: attributes.permissions,
        })
    }
}

/// Whether something bears the name, a link leading nowhere included.
fn bears(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Refuses to go over what is at `file`, unless chosen and no folder.
fn free(file: &Path, replace: bool) -> Result<(), FetchError> {
    match bears(file)? {
        Some(found) if !replace || found.is_dir() => Err(FetchError::Taken),
        _ => Ok(()),
    }
}

/// The name a file not whole yet is written under.
fn part_name(name: &OsStr, source: Source) -> OsString {
    let ending = part_ending(source.size, source.modified.unwrap_or_default());
    let room = local_name::LONGEST - ending.len();
    let mut part = if name.len() <= room {
        name.to_owned()
    } else {
        shortened(name, room)
    };
    part.push(ending);
    part
}

/// The start of `name`, of `room` bytes at most, cut between two letters where
/// it is text.
fn shortened(name: &OsStr, room: usize) -> OsString {
    match name.to_str() {
        Some(text) => text[..text.floor_char_boundary(room)].into(),
        #[cfg(unix)]
        None => {
            use std::os::unix::ffi::{OsStrExt, OsStringExt};
            OsString::from_vec(name.as_bytes()[..room].to_vec())
        }
        #[cfg(not(unix))]
        None => {
            let text = name.to_string_lossy();
            text[..text.floor_char_boundary(room)].into()
        }
    }
}

/// Creates the file to write in, which must not exist. It is never to be run,
/// and others read it only where they may read the source.
fn create(part: &Path, source: Source) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(
        &mut options,
        0o600 | (source.permissions.unwrap_or_default() & 0o066),
    );
    #[cfg(not(unix))]
    let _ = source;
    options.open(part)
}

/// Gives the whole file its name.
fn put_in_place(part: &Path, file: &Path, replace: bool) -> Result<(), FetchError> {
    free(file, replace)?;
    if replace {
        return Ok(fs::rename(part, file)?);
    }
    // A link takes no name already borne, where a renaming would go over it.
    match fs::hard_link(part, file) {
        Ok(()) => {
            // The file is in place, whatever becomes of its other name.
            let _ = fs::remove_file(part);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(FetchError::Taken),
        // This disk knows no such link: the name was free just above.
        Err(_) => Ok(fs::rename(part, file)?),
    }
}

impl Files {
    /// Fetches a file. `progress` is told the bytes written and those announced,
    /// before the first and after each reading, and may stop it. A fetching that
    /// does not end keeps what came under a name of its own; dropping it does
    /// too.
    pub async fn fetch(
        &self,
        fetch: Fetch<'_>,
        progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Fetched, FetchError> {
        if kept_name(fetch.name.as_encoded_bytes()).as_deref() != Some(fetch.name) {
            return Err(FetchError::Name);
        }
        free(&fetch.folder.join(fetch.name), fetch.replace)?;
        // Asked before opening: opening a pipe would hold the server.
        let found = by(self.deadline(), self.session.stat(fetch.from)).await?;
        Source::of(found.attrs)?;
        let opening = self
            .session
            .open(fetch.from, OpenFlags::READ, FileAttributes::empty());
        let handle = by(self.deadline(), opening).await?.handle;
        let fetched = self.receive(fetch, handle.clone(), progress).await;
        // The server is not left holding it; closing is not waited for long.
        let _ = timeout(CLOSING, self.session.close(handle)).await;
        fetched
    }

    /// What the server says of the file opened.
    async fn source(&self, handle: SftpHandle) -> Result<Source, FetchError> {
        let found = by(self.deadline(), self.session.fstat(handle)).await?;
        Source::of(found.attrs)
    }

    async fn receive(
        &self,
        fetch: Fetch<'_>,
        handle: SftpHandle,
        progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Fetched, FetchError> {
        let source = self.source(handle.clone()).await?;
        let file = fetch.folder.join(fetch.name);
        let part = fetch.folder.join(part_name(fetch.name, source));
        let mut start = 0;
        let mut left = bears(&part)?;
        if left.is_some() && fetch.restart {
            // A link is removed, not what it leads to.
            fs::remove_file(&part)?;
            left = None;
        }
        let created = match left {
            None => {
                let created = create(&part, source)?;
                if let Err(error) = (fetch.mark)(&created) {
                    let _ = fs::remove_file(&part);
                    return Err(error.into());
                }
                created
            }
            Some(_) if !fetch.resume => return Err(FetchError::Partial),
            Some(found) => {
                start = self
                    .resumable_here(&part, &found, handle.clone(), source)
                    .await?;
                fs::OpenOptions::new().append(true).open(&part)?
            }
        };
        let mut written = tokio::fs::File::from_std(created);
        let copied = self
            .pull(handle.clone(), source.size, start, &mut written, progress)
            .await;
        // What came is on the disk before anything is said of it.
        let flushed = written.flush().await;
        let ended = async {
            copied?;
            flushed?;
            let changed = self.changed(handle, source).await?;
            written.sync_all().await?;
            put_in_place(&part, &file, fetch.replace)?;
            Ok(changed)
        }
        .await;
        match ended {
            Ok(changed) => Ok(Fetched {
                file,
                bytes: source.size,
                changed,
                modified: source.modified,
            }),
            Err(error) => {
                // A part of nothing, or of a file that is no longer, is of no use.
                let empty = written.metadata().await.is_ok_and(|is| is.len() == 0);
                if empty || error == FetchError::Shorter {
                    let _ = fs::remove_file(&part);
                }
                Err(error)
            }
        }
    }

    /// How much of a part left may be kept: its length, once its end is seen to
    /// be that of the file. That is no proof of the rest, which is not read.
    async fn resumable_here(
        &self,
        part: &Path,
        found: &fs::Metadata,
        handle: SftpHandle,
        source: Source,
    ) -> Result<u64, FetchError> {
        // A link, or more than the file holds, is not the start of it.
        if !found.is_file() || found.len() > source.size {
            return Err(FetchError::Mismatch);
        }
        let held = found.len();
        let tail = held.min(TAIL);
        if tail == 0 {
            return Ok(0);
        }
        let mut here = vec![0; usize::try_from(tail).unwrap_or(0)];
        let mut file = fs::File::open(part)?;
        file.seek(io::SeekFrom::Start(held - tail))?;
        file.read_exact(&mut here)?;
        let there = self.read_range(handle, held - tail, tail).await?;
        if here == there {
            Ok(held)
        } else {
            Err(FetchError::Mismatch)
        }
    }

    /// Reads `length` bytes of the file from `offset`, a piece at a time.
    async fn read_range(
        &self,
        handle: SftpHandle,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, FetchError> {
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < length {
            let at = offset + bytes.len() as u64;
            let asked =
                u32::try_from(length - bytes.len() as u64).map_or(CHUNK, |left| left.min(CHUNK));
            let reading = self.session.read(handle.clone(), at, asked);
            let data = match by(self.deadline(), reading).await {
                Ok(data) => data.data,
                Err(error) if is_end(&error) => return Err(FetchError::Shorter),
                Err(error) => return Err(error.into()),
            };
            if data.is_empty() || data.len() > asked as usize {
                return Err(unreadable(
                    "the server answers a reading with what it cannot be",
                ));
            }
            bytes.extend_from_slice(&data);
        }
        Ok(bytes)
    }

    /// One reading, with what was asked.
    async fn chunk(
        &self,
        handle: SftpHandle,
        offset: u64,
        length: u32,
    ) -> (u64, u32, Result<Vec<u8>, Error>) {
        let answer = self.session.read(handle, offset, length).await;
        (offset, length, answer.map(|data| data.data))
    }

    /// Writes the `size` bytes of the file, in their order: what is written is
    /// always its start.
    async fn pull(
        &self,
        handle: SftpHandle,
        size: u64,
        start: u64,
        written: &mut tokio::fs::File,
        mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<(), FetchError> {
        let mut asked = start;
        let mut done = start;
        let mut flight = FuturesOrdered::new();
        loop {
            // There is nothing left to stop once all came.
            if progress(done, size).is_break() && done < size {
                return Err(FetchError::Stopped);
            }
            while flight.len() < IN_FLIGHT && asked < size {
                let length = u32::try_from(size - asked).map_or(CHUNK, |left| left.min(CHUNK));
                flight.push_back(self.chunk(handle.clone(), asked, length));
                asked += u64::from(length);
            }
            let next = timeout(self.bounds.within, flight.next()).await;
            let Some((offset, length, answer)) = next.map_err(|_| FilesError::Lost)? else {
                return Ok(());
            };
            let data = match answer {
                Ok(data) => data,
                Err(error) if is_end(&error) => return Err(FetchError::Shorter),
                Err(error) => return Err(error.into()),
            };
            let came = u32::try_from(data.len()).unwrap_or(u32::MAX);
            if came == 0 || came > length {
                return Err(unreadable(
                    "the server answers a reading with what it cannot be",
                ));
            }
            written.write_all(&data).await?;
            done += u64::from(came);
            if came < length {
                // The rest of this reading comes before the following ones.
                let rest = offset + u64::from(came);
                flight.push_front(self.chunk(handle.clone(), rest, length - came));
            }
        }
    }

    /// Whether the file read is no longer as it was announced.
    async fn changed(&self, handle: SftpHandle, source: Source) -> Result<bool, FetchError> {
        let beyond = self.session.read(handle.clone(), source.size, 1);
        let more = match by(self.deadline(), beyond).await {
            Ok(data) => !data.data.is_empty(),
            Err(error) if is_end(&error) => false,
            Err(error) => return Err(error.into()),
        };
        let now = self.source(handle).await?;
        Ok(more || now.size != source.size || now.modified != source.modified)
    }
}
