// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Addresses written in a terminal, and what may be opened.

use std::{fmt::Write, ops::Range};

/// Longest address looked for in the text, in characters: a program writing
/// endless ones must not stall the window.
const LONGEST: usize = 4096;
/// Longest server name, with its port, of an address that may be opened.
const SERVER: usize = 261;
/// Characters of an address shown at once: always beyond its server name.
const SHOWN: usize = 400;
/// What starts an address looked for in the text.
const SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// An address met in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The address as it is shown, and as it is opened: nothing else.
    pub shown: String,
    /// Whether it may be opened: web and mail addresses only.
    pub openable: bool,
}

impl Address {
    /// The address, cut when it is too long to be read, never within the server
    /// name of one that may be opened.
    pub fn brief(&self) -> String {
        match self.shown.char_indices().nth(SHOWN) {
            Some((end, _)) => format!("{}…", &self.shown[..end]),
            None => self.shown.clone(),
        }
    }
}

/// Prepares an address to be shown and opened. Whatever could mislead the eye,
/// such as spaces, controls and letters outside ASCII, is written in percent
/// form.
pub fn address(raw: &str) -> Address {
    let mut shown = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        // Addresses have no use for these, and programs read them differently.
        if byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte) {
            shown.push(char::from(byte));
        } else {
            // Writing to a string cannot fail.
            let _ = write!(shown, "%{byte:02X}");
        }
    }
    let openable = openable(&shown);
    Address { shown, openable }
}

fn openable(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        // An account before the server name is how an address passes for
        // another one.
        "http" | "https" => rest.strip_prefix("//").is_some_and(|rest| {
            let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !server.is_empty() && server.len() <= SERVER && !server.contains('@')
        }),
        "mailto" => !rest.is_empty(),
        _ => false,
    }
}

/// Whether an address may go on with a character.
fn continues(character: char) -> bool {
    !(character.is_whitespace()
        || character.is_control()
        || matches!(
            character,
            '<' | '>' | '"' | '`' | '{' | '}' | '|' | '^' | '«' | '»' | '“' | '”'
        )
        // Lines and boxes that programs draw around text.
        || ('\u{2500}'..='\u{259f}').contains(&character))
}

/// Removes the punctuation of the sentence around an address.
fn trimmed(text: &[char]) -> &[char] {
    // Closing brackets that nothing opened, counted once.
    let unopened = |open, close| {
        let count = |wanted| text.iter().filter(|c| **c == wanted).count();
        count(close).saturating_sub(count(open))
    };
    let mut round = unopened('(', ')');
    let mut square = unopened('[', ']');
    let mut text = text;
    while let [rest @ .., last] = text {
        let left = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '’' | '…' => None,
            ')' if round > 0 => Some(&mut round),
            ']' if square > 0 => Some(&mut square),
            _ => break,
        };
        if let Some(left) = left {
            *left -= 1;
        }
        text = rest;
    }
    text
}

/// Where the web and mail addresses of a text are, as ranges of characters.
pub fn detect(text: &[char]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for start in 0..text.len() {
        let inside = found.last().is_some_and(|last| start < last.end);
        let in_a_word = start > 0 && text[start - 1].is_alphanumeric();
        if inside || in_a_word {
            continue;
        }
        let rest = &text[start..];
        let begins = |scheme: &&str| {
            let head = rest.iter().take(scheme.len()).map(char::to_ascii_lowercase);
            head.eq(scheme.chars())
        };
        let Some(scheme) = SCHEMES.into_iter().find(begins) else {
            continue;
        };
        let more = rest[scheme.len()..]
            .iter()
            .take(LONGEST)
            .take_while(|c| continues(**c))
            .count();
        if scheme.len() + more > LONGEST {
            continue;
        }
        let whole = trimmed(&rest[..scheme.len() + more]);
        if whole.len() > scheme.len() && address(&whole.iter().collect::<String>()).openable {
            found.push(start..start + whole.len());
        }
    }
    found
}
