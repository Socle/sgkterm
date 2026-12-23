// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a shell signals of its commands, with the sequence made for it
//! (`OSC 133`, "semantic prompts"): one begins, one ends, with its status.
//! Nothing is asked of the server and nothing is sent to it: a shell that does
//! not write them gives none, and a program may write them as well, so what is
//! read is only ever used to tell the user, never to act.

use std::io::BufRead;

use super::keyboard::Request;

/// The sign beginning every sequence.
const ESCAPE: u8 = 0x1b;
/// What follows it, up to the letter.
const OPENING: &[u8] = b"]133;";
/// The longest sequence kept, in bytes after the sign.
const LONGEST: usize = 64;
/// The same for the sequence carrying the command run.
const LONGEST_COMMAND: usize = 8192;
/// What that sequence begins with.
const COMMAND: &[u8] = b"]133;E;";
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

/// What is read of the output about the commands.
pub(super) enum Signal {
    /// A moment of a command.
    Mark(Mark),
    /// The prompt ends here: what follows is typed.
    Prompt,
    /// The prompt asking for the rest of a command ends here.
    Continuation,
    /// What follows on this row is the prompt of the right side.
    RightPrompt,
    /// The command about to run, as the shell says it.
    Command(String),
    /// What a program asks of the keyboard.
    Keyboard(Request),
    /// The terminal is reset.
    Reset,
}

/// Reads the marks as the output goes by.
#[derive(Default)]
pub(super) struct Marks {
    /// The bytes after the sign beginning a sequence, when one may be coming.
    partial: Option<Vec<u8>>,
    found: Vec<Mark>,
}

impl Marks {
    /// Reads what the program wrote, up to the end of the first signal in
    /// it.
    /// Says how many bytes were read, and the mark.
    pub(super) fn read(&mut self, bytes: &[u8]) -> (usize, Option<Signal>) {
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
            let mark = self.take(rest[0]);
            rest = &rest[1..];
            if mark.is_some() {
                return (bytes.len() - rest.len(), mark);
            }
        }
        (bytes.len(), None)
    }

    /// Reads a byte of a sequence under way.
    fn take(&mut self, byte: u8) -> Option<Signal> {
        let partial = self.partial.as_mut()?;
        // A sequence beginning `CSI` is read for the requests of the keyboard:
        // nearly all are dropped at their first parameter.
        if partial.first() == Some(&b'[') {
            return self.take_control(byte);
        }
        match byte {
            // The end of a sequence; the sign of the other way may begin the
            // next one.
            0x07 | ESCAPE => {
                let done = std::mem::take(partial);
                self.partial = (byte == ESCAPE).then(Vec::new);
                match done.as_slice() {
                    b"]133;B" => return Some(Signal::Prompt),
                    b"]133;B;k=s" => return Some(Signal::Continuation),
                    b"]133;B;k=r" => return Some(Signal::RightPrompt),
                    _ => {}
                }
                if let Some(command) = done.strip_prefix(COMMAND) {
                    return Some(Signal::Command(unescaped(command)));
                }
                let mark = mark_of(&done)?;
                if self.found.len() == MOST {
                    self.found.remove(0);
                }
                self.found.push(mark);
                return Some(Signal::Mark(mark));
            }
            // Cancelled.
            0x18 | 0x1a => self.partial = None,
            // The backslash ending a sequence, after its sign.
            b'\\' if partial.is_empty() => self.partial = None,
            b'c' if partial.is_empty() => {
                self.partial = None;
                return Some(Signal::Reset);
            }
            byte if partial.is_empty() && byte != OPENING[0] && byte != b'[' => self.partial = None,
            _ if partial.len() >= LONGEST && !partial.starts_with(COMMAND) => self.partial = None,
            _ if partial.len() >= LONGEST_COMMAND => self.partial = None,
            byte => partial.push(byte),
        }
        None
    }

    /// Reads a byte of a sequence beginning `CSI`.
    fn take_control(&mut self, byte: u8) -> Option<Signal> {
        let partial = self.partial.as_mut()?;
        let first = partial.len() == 1;
        match byte {
            ESCAPE => *partial = Vec::new(),
            b'<' | b'=' | b'>' | b'?' if first => partial.push(byte),
            b'0'..=b'9' | b';' if !first && partial.len() < 16 => partial.push(byte),
            b'u' if !first => {
                let request = Request::read(&partial[1..]);
                self.partial = None;
                return request.map(Signal::Keyboard);
            }
            _ => self.partial = None,
        }
        None
    }

    /// What was read since the last time, oldest first.
    pub(super) fn take_all(&mut self) -> Vec<Mark> {
        std::mem::take(&mut self.found)
    }
}

/// The command as typed: its line breaks and backslashes are written `\n` and
/// `\\`, and no other control character is kept.
fn unescaped(command: &[u8]) -> String {
    let text = String::from_utf8_lossy(command);
    let mut said = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => match characters.next() {
                Some('n') => said.push('\n'),
                Some(other) => said.push(other),
                None => {}
            },
            character if character.is_control() => said.push(' '),
            character => said.push(character),
        }
    }
    said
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
