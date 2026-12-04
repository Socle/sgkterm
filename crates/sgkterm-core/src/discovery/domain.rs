// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading the computers of an Active Directory, Samba included.
//!
//! A domain publishes no rule saying who may open which of its computers over
//! SSH: all those that are listed are unverified, and a reading of all of them
//! is complete.

use std::collections::{BTreeMap, BTreeSet};

use super::{Access, DirectoryKind, DiscoveredServer, Discovery, Entry, Gap, Records};

/// The bit of `userAccountControl` of a disabled account.
const DISABLED: u64 = 0x2;

/// The name of a computer, when it is one a connection can be opened to.
fn host_name(entry: &Entry) -> Option<String> {
    let name = entry.first("dNSHostName")?.trim_end_matches('.');
    let sound = !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte));
    // The domain does not tell names apart by their case.
    sound.then(|| name.to_ascii_lowercase())
}

/// The name of a group: the value of the first part of its distinguished name,
/// without the escapes protecting its punctuation.
fn group_name(dn: &str) -> Option<String> {
    let (_, rest) = dn.split_once('=')?;
    let mut name = Vec::new();
    let mut bytes = rest.bytes().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b',' => break,
            // Either two hexadecimal digits, or the character itself.
            b'\\' => {
                let first = bytes.next()?;
                let digit = |byte: u8| char::from(byte).to_digit(16);
                match digit(first).zip(bytes.peek().copied().and_then(digit)) {
                    Some((high, low)) => {
                        bytes.next();
                        name.push((high * 16 + low) as u8);
                    }
                    None => name.push(first),
                }
            }
            byte => name.push(byte),
        }
    }
    let name = String::from_utf8_lossy(&name).into_owned();
    Some(name).filter(|name| !name.is_empty())
}

/// Reads the computer accounts of `records.hosts` into servers: the enabled
/// ones, those running Windows only when `windows` asks for them.
pub fn computers(records: &Records, windows: bool) -> Discovery {
    let mut gaps: Vec<Gap> = records.cut.iter().copied().map(Gap::Cut).collect();
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for computer in &records.hosts {
        let disabled = computer
            .first("userAccountControl")
            .and_then(|flags| flags.parse::<u64>().ok())
            .is_some_and(|flags| flags & DISABLED != 0);
        let system = computer.first("operatingSystem").unwrap_or_default();
        let runs_windows = system.to_ascii_lowercase().starts_with("windows");
        if disabled || (runs_windows && !windows) {
            continue;
        }
        let Some(name) = host_name(computer) else {
            // An account made ahead of its machine says nothing of itself yet.
            if computer.first("dNSHostName").is_some() || !system.is_empty() {
                gaps.push(Gap::NamelessHost(computer.dn.clone()));
            }
            continue;
        };
        let groups = computer.values("memberOf").iter();
        found
            .entry(name)
            .or_default()
            .extend(groups.filter_map(|dn| group_name(dn)));
    }
    let servers = found
        .into_iter()
        .map(|(name, groups)| DiscoveredServer {
            name,
            keys: Vec::new(),
            groups: groups.into_iter().collect(),
            access: Access::Unverified,
        })
        .collect();
    Discovery {
        servers,
        rules_read: false,
        gaps,
        kind: DirectoryKind::ActiveDirectory,
    }
}
