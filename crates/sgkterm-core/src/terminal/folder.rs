// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the shell of a server says it is. Nothing is asked of the server: only
//! what the shell writes of itself is read, the title it gives its window as
//! `account@machine: folder`, or the sequence made to say the folder. A server
//! writes what it likes there, so a folder found is only ever listed, when the
//! user asks.

use std::{io::BufRead, net::IpAddr};

/// The longest path taken, in bytes.
const LONGEST: usize = 4096;
/// The longest address read: a path of which every sign is written `%xx`, and
/// the name of a machine.
const LONGEST_ADDRESS: usize = 3 * LONGEST + 300;
/// The sign beginning every sequence.
const ESCAPE: u8 = 0x1b;
/// What begins the sequence saying a folder, after that sign.
const OPENING: &[u8] = b"]7;";

/// The folder the shell of a server says it is in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ShellFolder {
    /// It said nothing that can be used.
    #[default]
    Unsaid,
    /// It speaks from another machine, whose name is here.
    Elsewhere(String),
    /// A folder as a server is asked for it: a whole path, or one starting at
    /// the folder of the account, written `.`.
    At(Vec<u8>),
}

/// The accounts the shell of a server says it has. Only titles name one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellAccounts {
    /// The account of the connection: the first one named.
    pub login: Option<String>,
    /// The account the shell is under now, `sudo` and `su` included.
    pub shell: Option<String>,
}

/// What a shell wrote of where it is.
struct Said {
    account: Option<String>,
    /// The machine, when named.
    machine: Option<String>,
    path: Vec<u8>,
}

/// What the shell said, as the output goes by. Its first words tell which
/// machine and which account are those of the server: the shell the session
/// opened speaks before any other.
#[derive(Default)]
struct Heard {
    machine: Option<String>,
    account: Option<String>,
    /// The account named last, on this machine.
    shell: Option<String>,
    folder: ShellFolder,
}

impl Heard {
    fn take(&mut self, said: Said) {
        if let Some(account) = &said.account
            && self.account.is_none()
        {
            self.account = Some(account.clone());
        }
        if let Some(machine) = &said.machine {
            let own = self.machine.get_or_insert_with(|| machine.clone());
            if !same_machine(own, machine) {
                self.folder = ShellFolder::Elsewhere(machine.clone());
                return;
            }
        }
        if said.account.is_some() {
            self.shell.clone_from(&said.account);
        }
        let own_account = match (&self.account, &said.account) {
            (Some(own), Some(other)) => {
                short_account(own).eq_ignore_ascii_case(short_account(other))
            }
            _ => true,
        };
        // What starts at the folder of another account cannot be reached by
        // that of this one.
        self.folder = if own_account || said.path.starts_with(b"/") {
            ShellFolder::At(said.path)
        } else {
            ShellFolder::Unsaid
        };
    }
}

/// The name of an account without its domain.
fn short_account(account: &str) -> &str {
    account.split('@').next().unwrap_or(account)
}

/// Whether two names are of one machine: one may be written with its domain.
fn same_machine(one: &str, other: &str) -> bool {
    fn short(name: &str) -> &str {
        if name.parse::<IpAddr>().is_ok() {
            return name;
        }
        name.split('.').next().unwrap_or(name)
    }
    short(one).eq_ignore_ascii_case(short(other))
}

fn is_a_path(path: &[u8]) -> bool {
    path.len() <= LONGEST && !path.iter().any(u8::is_ascii_control)
}

/// Reads a title written as shells write theirs. Any other is that of a
/// program.
fn in_a_title(title: &str) -> Option<Said> {
    let (who, path) = title.split_once(':')?;
    let (account, machine) = who.rsplit_once('@')?;
    let named = |name: &str| !name.is_empty() && !name.contains(char::is_whitespace);
    if !named(account) || !named(machine) || machine.contains('/') {
        return None;
    }
    let path = path.trim_start_matches(' ');
    let path = if path == "~" {
        ".".to_owned()
    } else if let Some(under) = path.strip_prefix("~/") {
        format!("./{under}")
    } else if path.starts_with('/') {
        path.to_owned()
    } else {
        return None;
    };
    let path = path.into_bytes();
    is_a_path(&path).then(|| Said {
        account: Some(account.to_owned()),
        machine: Some(machine.to_owned()),
        path,
    })
}

/// Reads the address of a folder, `file://machine/path`.
fn in_an_address(address: &[u8]) -> Option<Said> {
    let rest = address.strip_prefix(b"file://")?;
    let slash = rest.iter().position(|&byte| byte == b'/')?;
    let (machine, path) = rest.split_at(slash);
    let machine = std::str::from_utf8(machine).ok()?;
    let path = decoded(path);
    // A name every machine gives itself says nothing.
    let named = !machine.is_empty() && !machine.eq_ignore_ascii_case("localhost");
    is_a_path(&path).then(|| Said {
        account: None,
        machine: named.then(|| machine.to_owned()),
        path,
    })
}

/// A path with its signs written `%xx` read back.
fn decoded(path: &[u8]) -> Vec<u8> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let mut decoded = Vec::with_capacity(path.len());
    let mut rest = path;
    while let Some((&first, after)) = rest.split_first() {
        rest = after;
        if first == b'%'
            && let [high, low, after @ ..] = rest
            && let (Some(high), Some(low)) = (digit(*high), digit(*low))
        {
            decoded.push((high * 16 + low) as u8);
            rest = after;
        } else {
            decoded.push(first);
        }
    }
    decoded
}

/// How far into the sequence saying a folder the output is.
#[derive(Clone, Copy, Default)]
enum Place {
    /// Outside any.
    #[default]
    Outside,
    /// That many bytes of its opening came, after the sign beginning it.
    Opening(usize),
    /// Its address is coming.
    Address,
}

/// Follows what the shell says of where it is. The emulator tells titles; the
/// sequence made to say the folder is none it knows, and is looked for here.
/// The rest of the output is passed over without being read again.
#[derive(Default)]
pub(super) struct Whereabouts {
    place: Place,
    address: Vec<u8>,
    heard: Heard,
}

impl Whereabouts {
    /// Reads what the program wrote.
    pub(super) fn read(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            if matches!(self.place, Place::Outside) {
                // On to the sign beginning a sequence; nothing fails in memory.
                let passed = rest.skip_until(ESCAPE).unwrap_or_default();
                if passed > 0 && bytes[bytes.len() - rest.len() - 1] == ESCAPE {
                    self.place = Place::Opening(0);
                }
                continue;
            }
            let byte = rest[0];
            rest = &rest[1..];
            self.take(byte);
        }
    }

    /// Takes a byte of what may be the sequence.
    fn take(&mut self, byte: u8) {
        self.place = match (self.place, byte) {
            (Place::Address, 0x07 | ESCAPE) => {
                if let Some(said) = in_an_address(&self.address) {
                    self.heard.take(said);
                }
                // An escape may begin the following one.
                if byte == ESCAPE {
                    Place::Opening(0)
                } else {
                    Place::Outside
                }
            }
            (_, ESCAPE) => Place::Opening(0),
            (Place::Opening(came), byte) if OPENING.get(came) == Some(&byte) => {
                if came + 1 == OPENING.len() {
                    self.address.clear();
                    Place::Address
                } else {
                    Place::Opening(came + 1)
                }
            }
            // Cancelled, or too long to be a folder.
            (Place::Address, 0x18 | 0x1a) => Place::Outside,
            (Place::Address, byte) if self.address.len() < LONGEST_ADDRESS => {
                self.address.push(byte);
                Place::Address
            }
            _ => Place::Outside,
        };
    }

    /// Takes a title the program gave its window.
    pub(super) fn titled(&mut self, title: &str) {
        if let Some(said) = in_a_title(title) {
            self.heard.take(said);
        }
    }

    pub(super) fn folder(&self) -> ShellFolder {
        self.heard.folder.clone()
    }

    pub(super) fn accounts(&self) -> ShellAccounts {
        ShellAccounts {
            login: self.heard.account.clone(),
            shell: self.heard.shell.clone(),
        }
    }
}
