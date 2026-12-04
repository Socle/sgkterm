// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names under which the files of a server may be written on this disk.

use std::ffi::OsString;

/// The longest name the disks of macOS and Linux take, in bytes.
pub(super) const LONGEST: usize = 255;
/// The longest ending kept whole when a name is shortened, in bytes.
const ENDING: usize = 16;
/// What a name of which nothing is left becomes.
const NAMELESS: &str = "file";

/// Whether a character would not show, or would change how its neighbours do.
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The name `name` of a server as it may be written here, unchanged: one file of
/// one folder, which the disk takes and a screen shows for what it is.
pub fn kept_name(name: &[u8]) -> Option<OsString> {
    let alone = !name.is_empty() && name != b"." && name != b".." && name.len() <= LONGEST;
    if !alone || name.iter().any(|&b| b == b'/' || b.is_ascii_control()) {
        return None;
    }
    match std::str::from_utf8(name) {
        Ok(text) => (!text.chars().any(hidden)).then(|| text.into()),
        Err(_) => untold(name),
    }
}

/// A name that is not text: the disks of Linux take it, those of macOS do not.
#[cfg(all(unix, not(target_os = "macos")))]
fn untold(name: &[u8]) -> Option<OsString> {
    Some(std::os::unix::ffi::OsStringExt::from_vec(name.to_vec()))
}

#[cfg(any(not(unix), target_os = "macos"))]
fn untold(_: &[u8]) -> Option<OsString> {
    None
}

/// A name close to `name` that the disk takes, to propose where it cannot be
/// kept.
pub fn adapted_name(name: &[u8]) -> String {
    let text: String = String::from_utf8_lossy(name)
        .chars()
        .map(|c| if c == '/' || hidden(c) { '_' } else { c })
        .collect();
    if matches!(text.as_str(), "" | "." | "..") {
        return NAMELESS.to_owned();
    }
    if text.len() <= LONGEST {
        return text;
    }
    // The ending says what a file is: it stays.
    let ending = text
        .rfind('.')
        .filter(|&at| at > 0 && text.len() - at <= ENDING)
        .map_or("", |at| &text[at..]);
    let start = &text[..text.floor_char_boundary(LONGEST - ending.len())];
    format!("{start}{ending}")
}
