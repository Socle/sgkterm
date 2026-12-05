// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The server keys the user already trusts, in the format of OpenSSH.
//!
//! The files of the user are only read; accepted keys go to a file of SGKterm.

use std::{
    fmt, fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use data_encoding::BASE64;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{Algorithm, PublicKey};
use sha1::Sha1;

/// The known hosts files of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHosts {
    /// Files that are only read; absent ones are skipped.
    pub read: Vec<PathBuf>,
    /// File receiving the accepted keys, read too.
    pub write: PathBuf,
}

/// What the files say of a presented key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyVerdict {
    /// The key is recorded for this server.
    Trusted,
    /// Nothing is recorded for this server.
    Unknown,
    /// Only other keys are recorded for this server.
    Changed {
        /// File of the first of them.
        file: PathBuf,
        /// Its line.
        line: usize,
    },
    /// The key is revoked.
    Revoked {
        /// File revoking it.
        file: PathBuf,
        /// Line of the revocation.
        line: usize,
    },
}

/// A known hosts file that cannot be used.
#[derive(Debug)]
pub struct KnownHostsError {
    file: PathBuf,
    source: io::Error,
}

impl fmt::Display for KnownHostsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.file.display(), self.source)
    }
}

impl std::error::Error for KnownHostsError {}

/// Starts a line of the file of SGKterm setting aside a key the user replaced,
/// wherever it is recorded. OpenSSH reads it as a comment.
const REPLACED: &str = "# sgkterm-replaced ";

/// A line naming the server.
struct Entry {
    file: PathBuf,
    line: usize,
    revoked: bool,
    /// The kind of the key and the key, as written.
    written: String,
    /// Absent when the key cannot be understood.
    key: Option<PublicKey>,
}

/// How a server is named in the files.
fn name(host: &str, port: u16) -> String {
    let host = host.to_lowercase();
    if port == 22 {
        host
    } else {
        format!("[{host}]:{port}")
    }
}

impl KnownHosts {
    /// The files of OpenSSH, only read, and a file in the folder of SGKterm.
    pub fn standard(home: &Path, config: &Path) -> Self {
        let user = home.join(".ssh");
        let system = Path::new("/etc/ssh");
        Self {
            read: vec![
                user.join("known_hosts"),
                user.join("known_hosts2"),
                system.join("ssh_known_hosts"),
                system.join("ssh_known_hosts2"),
            ],
            write: config.join("known_hosts"),
        }
    }

    fn entries(&self, host: &str, port: u16) -> Result<Vec<Entry>, KnownHostsError> {
        let name = name(host, port);
        let mut entries = Vec::new();
        let replaced: Vec<String> = fs::read_to_string(&self.write)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.strip_prefix(REPLACED)?.strip_prefix(&name))
            .filter_map(|rest| rest.strip_prefix(' ').map(str::to_owned))
            .collect();
        for file in self.read.iter().chain([&self.write]) {
            let content = match fs::read(file) {
                Ok(content) => content,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    return Err(KnownHostsError {
                        file: file.clone(),
                        source,
                    });
                }
            };
            for (index, line) in String::from_utf8_lossy(&content).lines().enumerate() {
                if let Some((revoked, written, key)) = parse(line, &name) {
                    // A revocation is never set aside.
                    if !revoked && replaced.contains(&written) {
                        continue;
                    }
                    entries.push(Entry {
                        written,
                        file: file.clone(),
                        line: index + 1,
                        revoked,
                        key,
                    });
                }
            }
        }
        Ok(entries)
    }

    /// Judges the key a server presents.
    pub fn check(
        &self,
        host: &str,
        port: u16,
        presented: &PublicKey,
    ) -> Result<HostKeyVerdict, KnownHostsError> {
        let entries = self.entries(host, port)?;
        let is_presented = |entry: &&Entry| {
            entry
                .key
                .as_ref()
                .is_some_and(|key| key.key_data() == presented.key_data())
        };
        let (revoked, recorded): (Vec<&Entry>, Vec<&Entry>) =
            entries.iter().partition(|entry| entry.revoked);
        Ok(
            if let Some(entry) = revoked.into_iter().find(is_presented) {
                HostKeyVerdict::Revoked {
                    file: entry.file.clone(),
                    line: entry.line,
                }
            } else if recorded.iter().any(is_presented) {
                HostKeyVerdict::Trusted
            } else if let Some(entry) = recorded.first() {
                HostKeyVerdict::Changed {
                    file: entry.file.clone(),
                    line: entry.line,
                }
            } else {
                HostKeyVerdict::Unknown
            },
        )
    }

    /// Algorithms of the keys recorded for a server, in the order of the files.
    pub fn algorithms(&self, host: &str, port: u16) -> Result<Vec<Algorithm>, KnownHostsError> {
        let mut algorithms = Vec::new();
        for entry in self.entries(host, port)? {
            if let Some(key) = entry.key.filter(|_| !entry.revoked)
                && !algorithms.contains(&key.algorithm())
            {
                algorithms.push(key.algorithm());
            }
        }
        Ok(algorithms)
    }

    /// The keys recorded for a server, revoked ones apart.
    pub fn recorded(&self, host: &str, port: u16) -> Result<Vec<PublicKey>, KnownHostsError> {
        let entries = self.entries(host, port)?.into_iter();
        Ok(entries
            .filter(|entry| !entry.revoked)
            .filter_map(|entry| entry.key)
            .collect())
    }

    /// Records the key of a server in place of those it had. They are set aside
    /// in the file of SGKterm: the files of OpenSSH are left as they are.
    pub fn replace(&self, host: &str, port: u16, key: &PublicKey) -> Result<(), KnownHostsError> {
        let failed = |source| KnownHostsError {
            file: self.write.clone(),
            source,
        };
        let name = name(host, port);
        let bare = PublicKey::new(key.key_data().clone(), "");
        let new = bare
            .to_openssh()
            .map_err(io::Error::other)
            .map_err(failed)?;
        let former = self.entries(host, port)?;
        let content = match fs::read_to_string(&self.write) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(failed(error)),
        };
        // The new key may be one set aside before.
        let revived = format!("{REPLACED}{name} {new}");
        let mut lines: Vec<String> = content
            .lines()
            .filter(|line| *line != revived)
            .map(str::to_owned)
            .collect();
        for entry in former {
            let line = format!("{REPLACED}{name} {}", entry.written);
            if !entry.revoked && entry.written != new && !lines.contains(&line) {
                lines.push(line);
            }
        }
        lines.push(format!("{name} {new}"));
        lines.push(String::new());
        rewrite(&self.write, &lines.join("\n")).map_err(failed)
    }

    /// Records the key of a server in the file of SGKterm.
    pub fn record(&self, host: &str, port: u16, key: &PublicKey) -> Result<(), KnownHostsError> {
        let bare = PublicKey::new(key.key_data().clone(), "");
        bare.to_openssh()
            .map_err(io::Error::other)
            .and_then(|key| append(&self.write, &format!("{} {key}\n", name(host, port))))
            .map_err(|source| KnownHostsError {
                file: self.write.clone(),
                source,
            })
    }
}

/// Adds a line to a file readable by its owner only.
fn append(file: &Path, line: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let unfinished =
        fs::read(file).is_ok_and(|content| !content.is_empty() && !content.ends_with(b"\n"));
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(file)?;
    if unfinished {
        file.write_all(b"\n")?;
    }
    file.write_all(line.as_bytes())
}

/// Puts a whole new content in a file readable by its owner only, which is
/// never seen half written.
fn rewrite(file: &Path, content: &str) -> io::Result<()> {
    let unfinished = file.with_extension("new");
    match fs::remove_file(&unfinished) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    append(&unfinished, content)?;
    fs::rename(&unfinished, file)
}

/// Reads a line naming the server: whether it revokes, and its key, as written
/// and as understood.
fn parse(line: &str, name: &str) -> Option<(bool, String, Option<PublicKey>)> {
    let mut words = line.split_whitespace();
    let mut first = words.next()?;
    if first.starts_with('#') {
        return None;
    }
    let revoked = match first {
        "@revoked" => true,
        // Certificates are not supported: their authorities are not host keys.
        marker if marker.starts_with('@') => return None,
        _ => false,
    };
    if revoked {
        first = words.next()?;
    }
    if !names(first, name) {
        return None;
    }
    let (kind, encoded) = (words.next()?, words.next()?);
    let written = format!("{kind} {encoded}");
    let key = PublicKey::from_openssh(&written).ok();
    Some((revoked, written, key))
}

/// Whether the first field of a line designates a server.
fn names(field: &str, name: &str) -> bool {
    let mut named = false;
    for pattern in field.split(',') {
        if let Some(hashed) = pattern.strip_prefix("|1|") {
            named |= matches_hash(hashed, name);
        } else if let Some(excluded) = pattern.strip_prefix('!') {
            if matches_pattern(&excluded.to_lowercase(), name) {
                return false;
            }
        } else {
            named |= matches_pattern(&pattern.to_lowercase(), name);
        }
    }
    named
}

/// A name hashed as `salt|HMAC-SHA1`, both in base 64.
fn matches_hash(hashed: &str, name: &str) -> bool {
    let decode = |text: &str| BASE64.decode(text.as_bytes()).ok();
    let Some((salt, expected)) = hashed.split_once('|') else {
        return false;
    };
    let (Some(salt), Some(expected)) = (decode(salt), decode(expected)) else {
        return false;
    };
    Hmac::<Sha1>::new_from_slice(&salt)
        .is_ok_and(|mac| mac.chain_update(name).verify_slice(&expected).is_ok())
}

/// Matches `*`, any characters, and `?`, one character.
pub(crate) fn matches_pattern(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0, 0);
    // Where to resume after the last `*` when what follows it fails.
    let mut retry = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                retry = Some((p + 1, n));
                p += 1;
            }
            Some(&c) if c == '?' || c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some((after, from)) = retry else {
                    return false;
                };
                retry = Some((after, from + 1));
                p = after;
                n = from + 1;
            }
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}
