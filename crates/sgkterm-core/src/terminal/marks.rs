// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a shell signals of its commands, with the sequence made for it
//! (`OSC 133`, "semantic prompts"): one begins, one ends, with its status.
//! Nothing is asked of the server and nothing is sent to it: a shell that does
//! not write them gives none, and a program may write them as well, so what is
//! read is only ever used to tell the user, never to act.

use std::io::BufRead;

/// The sign beginning every sequence.
const ESCAPE: u8 = 0x1b;
/// What follows it, up to the letter.
const OPENING: &[u8] = b"]133;";
/// The longest sequence kept, in bytes after the sign.
const LONGEST: usize = 64;
/// The marks kept while nobody takes them.
const MOST: usize = 64;

/// A moment of a command, as the shell says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A command began to run.
    Started,
    /// It ended, with its status when the shell gave one.
    Ended(Option<i32>),
}

/// Reads the marks as the output goes by.
#[derive(Default)]
pub(super) struct Marks {
    /// The bytes after the sign beginning a sequence, when one may be coming.
    partial: Option<Vec<u8>>,
    found: Vec<Mark>,
}

impl Marks {
    /// Reads what the program wrote.
    pub(super) fn read(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            if self.partial.is_none() {
                // Outside a sequence, which is nearly always: the next sign is
                // looked for a block at a time. Reading a slice cannot fail.
                let passed = rest.skip_until(ESCAPE).unwrap_or_default();
                if passed > 0 && bytes[bytes.len() - rest.len() - 1] == ESCAPE {
                    self.partial = Some(Vec::new());
                }
                continue;
            }
            self.take(rest[0]);
            rest = &rest[1..];
        }
    }

    /// Reads a byte of a sequence under way.
    fn take(&mut self, byte: u8) {
        let Some(partial) = &mut self.partial else {
            return;
        };
        match byte {
            // The end of a sequence; the sign of the other way may begin the
            // next one.
            0x07 | ESCAPE => {
                let done = std::mem::take(partial);
                self.partial = (byte == ESCAPE).then(Vec::new);
                if let Some(mark) = mark_of(&done) {
                    if self.found.len() == MOST {
                        self.found.remove(0);
                    }
                    self.found.push(mark);
                }
            }
            // Cancelled.
            0x18 | 0x1a => self.partial = None,
            // The backslash ending a sequence, after its sign.
            b'\\' if partial.is_empty() => self.partial = None,
            byte if partial.is_empty() && byte != OPENING[0] => self.partial = None,
            _ if partial.len() >= LONGEST => self.partial = None,
            byte => partial.push(byte),
        }
    }

    /// What was read since the last time, oldest first.
    pub(super) fn take_all(&mut self) -> Vec<Mark> {
        std::mem::take(&mut self.found)
    }
}

/// The mark a sequence says, without its sign nor its end.
fn mark_of(sequence: &[u8]) -> Option<Mark> {
    let rest = sequence.strip_prefix(OPENING)?;
    match rest {
        [b'C'] | [b'C', b';', ..] => Some(Mark::Started),
        [b'D'] => Some(Mark::Ended(None)),
        [b'D', b';', params @ ..] => {
            let status = params
                .split(|&byte| byte == b';')
                .next()
                .unwrap_or_default();
            Some(Mark::Ended(
                std::str::from_utf8(status)
                    .ok()
                    .and_then(|status| status.parse().ok()),
            ))
        }
        _ => None,
    }
}
