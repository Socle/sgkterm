// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files of a server, over SFTP. What a server answers is not trusted: a
//! listing ends whatever the server does, no name leaves here that could stand
//! for anything but a file of the folder asked for, and what is fetched goes
//! nowhere but into the folder chosen. Neither this disk nor the server loses a
//! file that was not chosen to be replaced.

use std::{future::Future, time::Duration};

use russh_sftp::{
    client::{RawSftpSession, error::Error},
    extensions,
    protocol::{File, StatusCode},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{Instant, timeout, timeout_at},
};

use crate::ssh::printable;

mod copy;
mod fetch;
mod local_name;
mod tree;
mod upload;

pub use copy::Copy;
pub use fetch::{Fetch, FetchError, Fetched, Mark};
pub use local_name::{adapted_name, kept_name};
pub use tree::{FolderError, RemoveError, Tree, TreeBounds, TreeFile, make_disk_folder, walk_disk};
pub use upload::{Expect, Present, Upload, UploadError, Uploaded, Way};

/// The longest name of a file taken from a server, in bytes.
pub const LONGEST_NAME: usize = 1024;
/// The longest path of a folder taken from a server, in bytes.
const LONGEST_PATH: usize = 4096;
/// How long the closing of a folder or a file is waited for.
const CLOSING: Duration = Duration::from_secs(1);
/// The bytes of a file asked for or written at once, which every server takes.
const CHUNK: u32 = 32 * 1024;
/// How much of the end of a part left is compared with the file before it is
/// gone on with, in bytes.
const TAIL: u64 = 64 * 1024;
/// The readings or writings sent before the first is answered: a slow link is
/// not left idle between two.
const IN_FLIGHT: usize = 128;

/// How the name of a file not whole yet ends. It says what its source was, which
/// a later transfer may compare.
fn part_ending(size: u64, modified: u32) -> String {
    format!(".{size}-{modified}.sgkterm-part")
}

/// The path of `name` in the folder of a server at `folder`. A name holds no `/`.
pub(crate) fn inside(folder: &[u8], name: &[u8]) -> Vec<u8> {
    let mut path = folder.to_vec();
    if !path.ends_with(b"/") {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    path
}

/// What a listing may cost, and how long an answer is waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// The entries received, kept or not.
    pub entries: usize,
    /// The bytes of the names kept.
    pub name_bytes: usize,
    /// The replies in a row that may hold nothing.
    pub empty_replies: usize,
    /// How long opening a folder and reading it may take, and how long a file
    /// being transferred may not advance.
    pub within: Duration,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            entries: 20_000,
            name_bytes: 2 * 1024 * 1024,
            empty_replies: 8,
            within: Duration::from_secs(30),
        }
    }
}

/// What an entry of a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A folder.
    Folder,
    /// A file holding bytes.
    File,
    /// A link to somewhere else, which nothing here follows.
    Link,
    /// Anything else, a device or a socket, or what the server does not say.
    Other,
}

impl Kind {
    /// Reads the four bits of the permissions that tell the type.
    fn of(permissions: Option<u32>) -> Self {
        match permissions.map(|mode| mode & 0o170_000) {
            Some(0o040_000) => Self::Folder,
            Some(0o100_000) => Self::File,
            Some(0o120_000) => Self::Link,
            _ => Self::Other,
        }
    }
}

/// An entry of a folder, as the server tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its name, byte for byte: what asks the server for it again. It holds no
    /// `/` and no null byte.
    pub name: Vec<u8>,
    /// What it is.
    pub kind: Kind,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// When it was last written, in seconds since 1970.
    pub modified: Option<u32>,
    /// Who may do what with it, without its type.
    pub permissions: Option<u32>,
}

impl Entry {
    /// Its name made safe to show.
    pub fn shown(&self) -> String {
        printable(&String::from_utf8_lossy(&self.name))
    }
}

/// What a folder holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// Where the folder is: an absolute path.
    pub folder: Vec<u8>,
    /// The folders first, then the rest, each by name.
    pub entries: Vec<Entry>,
    /// Whether the reading stopped before the server said it was over.
    pub cut: bool,
    /// How many names were set aside, which no file may bear.
    pub refused: usize,
}

/// Why files could not be reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesError {
    /// The server gives no access to its files: it knows no such subsystem, or
    /// opens no further channel.
    Unavailable,
    /// There is nothing by that name.
    Missing,
    /// The account may not.
    Denied,
    /// The server refused, and says why.
    Refused(String),
    /// The server no longer answers.
    Lost,
    /// The server answers what cannot be understood.
    Unreadable(String),
}

impl From<Error> for FilesError {
    fn from(error: Error) -> Self {
        match error {
            Error::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => Self::Missing,
                StatusCode::PermissionDenied => Self::Denied,
                StatusCode::NoConnection | StatusCode::ConnectionLost => Self::Lost,
                _ => Self::Refused(printable(&status.error_message)),
            },
            Error::Timeout | Error::IO(_) | Error::UnexpectedBehavior(_) => Self::Lost,
            other => Self::Unreadable(printable(&other.to_string())),
        }
    }
}

/// Waits for an answer until `deadline`.
async fn by<T>(
    deadline: Instant,
    answer: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    timeout_at(deadline, answer)
        .await
        .unwrap_or(Err(Error::Timeout))
}

/// Whether the reading of a folder is over.
fn is_end(error: &Error) -> bool {
    matches!(error, Error::Status(status) if status.status_code == StatusCode::Eof)
}

/// Whether a file of a folder may bear this name.
fn names_a_file(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST_NAME
        && !name.iter().any(|&byte| byte == b'/' || byte == 0)
}

/// Whether a server may say a folder is there.
fn is_a_place(path: &[u8]) -> bool {
    path.starts_with(b"/") && path.len() <= LONGEST_PATH && !path.contains(&0)
}

/// What is read of a folder so far.
struct Reading {
    bounds: Bounds,
    listing: Listing,
    received: usize,
    name_bytes: usize,
}

impl Reading {
    /// Takes the files of a reply. Says whether there is room for more.
    fn take(&mut self, files: Vec<File>) -> bool {
        for file in files {
            if self.received == self.bounds.entries {
                return false;
            }
            self.received += 1;
            let name = file.filename.into_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            if !names_a_file(&name) {
                self.listing.refused += 1;
                continue;
            }
            if self.name_bytes + name.len() > self.bounds.name_bytes {
                return false;
            }
            self.name_bytes += name.len();
            let attributes = file.attrs;
            self.listing.entries.push(Entry {
                name,
                kind: Kind::of(attributes.permissions),
                size: attributes.size,
                modified: attributes.mtime,
                permissions: attributes.permissions.map(|mode| mode & 0o7777),
            });
        }
        true
    }

    fn done(mut self, cut: bool) -> Listing {
        self.listing.cut = cut;
        self.listing.entries.sort_by_cached_key(|entry| {
            (
                entry.kind != Kind::Folder,
                String::from_utf8_lossy(&entry.name).to_lowercase(),
                entry.name.clone(),
            )
        });
        self.listing
    }
}

/// The files of a server, reached on a stream of their own.
pub struct Files {
    session: RawSftpSession,
    bounds: Bounds,
    /// Whether the server renames a file over another at once.
    renames: bool,
    /// Whether it can be asked to put a file on its disk.
    syncs: bool,
    /// Whether it copies the bytes of a file into another by itself.
    copies: bool,
}

impl Files {
    /// Speaks SFTP on `stream`, a channel whose server side answers it.
    pub async fn open<S>(stream: S, bounds: Bounds) -> Result<Self, FilesError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let session = RawSftpSession::new(stream);
        // Each waiting has a deadline of its own. The delay of the library,
        // counted from the sending, would end the last of many requests sent
        // together over a slow link.
        session.set_timeout(u64::from(u32::MAX));
        let version = by(Instant::now() + bounds.within, session.init()).await?;
        let knows = |extension: &str| {
            let told = version.extensions.get(extension);
            told.is_some_and(|version| version == "1")
        };
        Ok(Self {
            session,
            bounds,
            renames: knows(extensions::POSIX_RENAME),
            syncs: knows(extensions::FSYNC),
            copies: knows("copy-data"),
        })
    }

    /// What `folder` holds, within the bounds. A relative path starts from the
    /// folder the server puts the account in.
    pub async fn list(&self, folder: &[u8]) -> Result<Listing, FilesError> {
        let deadline = self.deadline();
        let folder = self.place(deadline, folder).await?;
        let opening = self.session.opendir(folder.as_slice());
        let handle = by(deadline, opening).await?.handle;
        let read = self.read(deadline, handle.clone()).await;
        // The server is not left holding it; closing is not waited for long.
        let _ = timeout(CLOSING, self.session.close(handle)).await;
        read.map(|listing| Listing { folder, ..listing })
    }

    /// When an answer asked for now is no longer waited for.
    fn deadline(&self) -> Instant {
        Instant::now() + self.bounds.within
    }

    /// Where `folder` is. An absolute path says it; the server is asked about
    /// any other, and must answer one absolute path.
    async fn place(&self, deadline: Instant, folder: &[u8]) -> Result<Vec<u8>, FilesError> {
        if folder.starts_with(b"/") {
            return Ok(folder.to_vec());
        }
        let mut told = by(deadline, self.session.realpath(folder)).await?.files;
        if let (Some(file), true) = (told.pop(), told.is_empty()) {
            let path = file.filename.into_bytes();
            if is_a_place(&path) {
                return Ok(path);
            }
        }
        Err(FilesError::Unreadable(
            "the server does not say where the folder is".to_owned(),
        ))
    }

    async fn read(
        &self,
        deadline: Instant,
        handle: russh_sftp::protocol::SftpHandle,
    ) -> Result<Listing, FilesError> {
        let mut reading = Reading {
            bounds: self.bounds,
            listing: Listing::default(),
            received: 0,
            name_bytes: 0,
        };
        let mut empty = 0;
        loop {
            match by(deadline, self.session.readdir(handle.clone())).await {
                Ok(reply) if reply.files.is_empty() => {
                    empty += 1;
                    if empty > self.bounds.empty_replies {
                        return Err(FilesError::Unreadable(
                            "the server keeps answering nothing".to_owned(),
                        ));
                    }
                }
                Ok(reply) => {
                    empty = 0;
                    if !reading.take(reply.files) {
                        return Ok(reading.done(true));
                    }
                }
                Err(error) if is_end(&error) => return Ok(reading.done(false)),
                // Late, with something read already: what came is worth showing.
                Err(Error::Timeout) if reading.received > 0 => return Ok(reading.done(true)),
                Err(error) => return Err(error.into()),
            }
        }
    }
}
