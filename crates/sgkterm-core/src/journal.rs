// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log of the application, kept on the computer: when it ran and what went
//! wrong, so that a failure can be shown to someone. An event carries no name of
//! a server or an account, no secret and nothing typed: only the events below can
//! be written, and none holds a text of the user.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{discovery::DirectoryError, edition::Edition, ssh::SshError};

/// Size past which the file is set aside, one such file being kept.
const LIMIT: u64 = 256 * 1024;

/// Something that happened to the application.
#[derive(Debug, Clone)]
pub enum Event {
    /// It started.
    Started {
        /// Its version.
        version: &'static str,
        /// Which application it is.
        edition: Edition,
    },
    /// It was quit.
    Stopped,
    /// A connection failed or was lost.
    SessionFailed {
        /// The kind of failure.
        kind: &'static str,
    },
    /// The directory could not be read.
    DirectoryFailed {
        /// The kind of failure.
        kind: &'static str,
    },
    /// A file of SGKterm could not be read, and is left as it is.
    FileRefused {
        /// Its name.
        file: &'static str,
    },
    /// The application stopped on a fault of its own.
    Crashed {
        /// Where in its source.
        place: String,
    },
}

impl Event {
    /// The failure of a connection, without what it says of the server.
    pub fn session_failed(error: &SshError) -> Self {
        let kind = match error {
            SshError::NoServer => "no-server",
            SshError::Unreachable { .. } => "unreachable",
            SshError::TimedOut { .. } => "timed-out",
            SshError::HostKeyRefused { .. } => "host-key-refused",
            SshError::HostKeyChanged { .. } => "host-key-changed",
            SshError::HostKeyNotInDirectory { .. } => "host-key-not-in-directory",
            SshError::HostKeyRevoked { .. } => "host-key-revoked",
            SshError::KnownHosts { .. } => "known-hosts",
            SshError::AuthenticationFailed { .. } => "authentication-failed",
            SshError::CannotListen { .. } => "cannot-listen",
            SshError::ForwardRefused { .. } => "forward-refused",
            SshError::Cancelled => "cancelled",
            SshError::ConnectionLost { .. } => "connection-lost",
            SshError::Protocol { .. } => "protocol",
        };
        Self::SessionFailed { kind }
    }

    /// The failure to read the directory, without what it says of the server.
    pub fn directory_failed(error: &DirectoryError) -> Self {
        let kind = match error {
            DirectoryError::NotFound { .. } => "not-found",
            DirectoryError::Unreachable { .. } => "unreachable",
            DirectoryError::Refused { .. } => "refused",
            DirectoryError::Unsupported { .. } => "unsupported",
            DirectoryError::Failed { .. } => "failed",
        };
        Self::DirectoryFailed { kind }
    }

    fn said(&self) -> String {
        match self {
            Self::Started { version, edition } => {
                format!("started {} {version}", edition.name())
            }
            Self::Stopped => "stopped".to_owned(),
            Self::SessionFailed { kind } => format!("session failed: {kind}"),
            Self::DirectoryFailed { kind } => format!("directory failed: {kind}"),
            Self::FileRefused { file } => format!("file left alone: {file}"),
            Self::Crashed { place } => format!("crashed at {place}"),
        }
    }
}

/// A moment, in universal time, as `2026-11-27T16:05:09Z`.
pub(crate) fn moment(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days counted from the first of March of year 0, whose leap days then fall
    // at the end of each year, in cycles of 400 years.
    let days = days + 719_468;
    let (cycle, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    let year = cycle * 400 + year + next;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// Where the log is written.
#[derive(Debug, Clone)]
pub struct Journal {
    folder: PathBuf,
}

impl Journal {
    /// A log kept in `folder`, made when first written.
    pub fn in_folder(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
        }
    }

    /// The folder of the log.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The file written now.
    pub fn file(&self) -> PathBuf {
        self.folder.join("sgkterm.log")
    }

    /// Writes an event that happened at `time`, readable by the user alone.
    pub fn note(&self, event: &Event, time: SystemTime) -> io::Result<()> {
        let line = format!("{} {}\n", moment(time), event.said());
        fs::create_dir_all(&self.folder)?;
        let file = self.file();
        let size = fs::metadata(&file).map_or(0, |found| found.len());
        if size + line.len() as u64 > LIMIT {
            fs::rename(&file, self.folder.join("sgkterm.before.log"))?;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(file)?.write_all(line.as_bytes())
    }
}
