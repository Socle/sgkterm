// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Recording what a session shows, in a file: text to read, or an asciicast
//! recording to replay. Only the output of the program is written, never what
//! the user types, so that a password typed at a prompt which does not echo it
//! is not in the file. The output may still hold secrets: the files are made
//! for their owner alone, a recording is off unless asked, and its size is
//! bounded.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::journal::moment;

/// The most a recording holds, in bytes.
pub const LARGEST: u64 = 256 * 1024 * 1024;
/// The longest part of a name kept in the name of a file.
const LONGEST_LABEL: usize = 64;
/// The files tried before giving up on finding a free name.
const TRIES: u32 = 100;

/// What a server or folder asks to be recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Record {
    /// Nothing; cuts what a folder above asks.
    Off,
    /// A text file, without colours nor control sequences.
    Text,
    /// An asciicast file, replayed with the time between outputs.
    Replay,
}

impl Record {
    /// The kind of file this asks for, if any.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Self::Off => None,
            Self::Text => Some(Kind::Text),
            Self::Replay => Some(Kind::Replay),
        }
    }
}

/// A kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What can be read.
    Text,
    /// What can be replayed.
    Replay,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Replay => "cast",
        }
    }
}

/// The size of the screen when a recording begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Columns.
    pub columns: u16,
    /// Rows.
    pub rows: u16,
}

/// Whether a recording takes more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// It does.
    Recording,
    /// Its limit was reached: nothing more is written.
    Full,
}

/// Where the cleaning of text is in a control sequence.
#[derive(Clone, Copy)]
enum Place {
    Text,
    Escape,
    Csi,
    /// A string ended by the bell or `ESC \`.
    Str,
    StringEscape,
    /// A sign after which one more is part of the sequence.
    Charset,
}

/// Writes a recording.
pub struct Recorder<W: Write> {
    writer: W,
    kind: Kind,
    limit: u64,
    written: u64,
    full: bool,
    place: Place,
    /// A carriage return waits to know whether a line feed follows.
    cr: bool,
    /// The start of a character cut between two outputs.
    cut: Vec<u8>,
}

impl<W: Write> Recorder<W> {
    /// Begins a recording of the session `title`, started at `start`, which
    /// stops taking more once `limit` bytes are written.
    pub fn new(
        kind: Kind,
        writer: W,
        size: Size,
        title: &str,
        start: SystemTime,
        limit: u64,
    ) -> io::Result<Self> {
        let mut recorder = Self {
            writer,
            kind,
            limit,
            written: 0,
            full: false,
            place: Place::Text,
            cr: false,
            cut: Vec::new(),
        };
        let header = match kind {
            Kind::Text => format!("# SGKterm: {}, {}\n", flat(title), moment(start)),
            Kind::Replay => format!(
                "{{\"version\":2,\"width\":{},\"height\":{},\"timestamp\":{},\"title\":{}}}\n",
                size.columns,
                size.rows,
                start
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |since| since.as_secs()),
                json(title)
            ),
        };
        recorder.put(header.as_bytes())?;
        Ok(recorder)
    }

    /// Writes what the program wrote, `elapsed` after the recording began.
    pub fn output(&mut self, bytes: &[u8], elapsed: Duration) -> io::Result<Status> {
        if self.full {
            return Ok(Status::Full);
        }
        match self.kind {
            Kind::Text => {
                let clean = self.clean(bytes);
                self.put(&clean)?;
            }
            Kind::Replay => {
                let text = self.decode(bytes);
                if !text.is_empty() {
                    let line = format!("[{:.6},\"o\",{}]\n", elapsed.as_secs_f64(), json(&text));
                    self.put(line.as_bytes())?;
                }
            }
        }
        Ok(if self.full {
            Status::Full
        } else {
            Status::Recording
        })
    }

    /// Ends the recording, giving back what it wrote to.
    pub fn finish(mut self) -> io::Result<W> {
        self.writer.flush()?;
        Ok(self.writer)
    }

    /// Writes unless the limit would be passed, in which case it says so once.
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.full {
            return Ok(());
        }
        if self.written + bytes.len() as u64 > self.limit {
            self.full = true;
            let note = match self.kind {
                Kind::Text => "# SGKterm: recording stopped, size limit reached\n",
                Kind::Replay => "[0,\"m\",\"recording stopped, size limit reached\"]\n",
            };
            return self.writer.write_all(note.as_bytes());
        }
        self.written += bytes.len() as u64;
        self.writer.write_all(bytes)
    }

    /// Text without what only a terminal understands.
    fn clean(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut clean = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            self.place = match (self.place, byte) {
                (Place::Text, 0x1b) => Place::Escape,
                (Place::Text, b'\r') => {
                    self.cr = true;
                    Place::Text
                }
                (Place::Text, b'\n') => {
                    self.cr = false;
                    clean.push(b'\n');
                    Place::Text
                }
                (Place::Text, byte) => {
                    if byte == b'\t' || (byte >= 0x20 && byte != 0x7f) {
                        if self.cr {
                            clean.push(b'\n');
                            self.cr = false;
                        }
                        clean.push(byte);
                    }
                    Place::Text
                }
                (Place::Escape, b'[') => Place::Csi,
                (Place::Escape, b']' | b'P' | b'X' | b'^' | b'_') => Place::Str,
                (Place::Escape, b'(' | b')' | b'*' | b'+' | b'#' | b'%' | b' ') => Place::Charset,
                (Place::Escape, 0x1b) => Place::Escape,
                (Place::Escape | Place::Charset, _) => Place::Text,
                (Place::Csi, 0x40..=0x7e | b'\n' | 0x18 | 0x1a) => Place::Text,
                (Place::Csi, 0x1b) => Place::Escape,
                (Place::Csi, _) => Place::Csi,
                (Place::Str, 0x07 | b'\n' | 0x18 | 0x1a) => Place::Text,
                (Place::Str, 0x1b) => Place::StringEscape,
                (Place::Str, _) => Place::Str,
                (Place::StringEscape, b'\\') => Place::Text,
                (Place::StringEscape, 0x1b) => Place::Escape,
                (Place::StringEscape, _) => Place::Str,
            };
        }
        clean
    }

    /// The text of bytes that may end in a character not yet whole.
    fn decode(&mut self, bytes: &[u8]) -> String {
        let mut pending = std::mem::take(&mut self.cut);
        pending.extend_from_slice(bytes);
        let mut text = String::new();
        let mut rest = pending.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    break;
                }
                Err(error) => {
                    let (valid, after) = rest.split_at(error.valid_up_to());
                    text.push_str(&String::from_utf8_lossy(valid));
                    match error.error_len() {
                        Some(bad) => {
                            text.push('\u{fffd}');
                            rest = &after[bad..];
                        }
                        None => {
                            self.cut = after.to_vec();
                            break;
                        }
                    }
                }
            }
        }
        text
    }
}

/// A title on one line.
fn flat(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A string as JSON writes it.
fn json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What of a name is kept in the name of a file.
fn label(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(LONGEST_LABEL)
        .collect();
    if kept.trim_matches('-').is_empty() {
        "session".to_owned()
    } else {
        kept
    }
}

/// Makes the file of a recording in `folder`, made if need be for its owner
/// alone, as is the file. An existing file is never replaced. Gives the
/// recorder and the path of its file.
pub fn open(
    folder: &Path,
    name: &str,
    kind: Kind,
    size: Size,
    start: SystemTime,
) -> io::Result<(Recorder<File>, PathBuf)> {
    make_folder(folder)?;
    let base = format!("{}-{}", label(name), moment(start).replace(':', "-"));
    for number in 1..=TRIES {
        let suffix = if number == 1 {
            String::new()
        } else {
            format!("-{number}")
        };
        let path = folder.join(format!("{base}{suffix}.{}", kind.extension()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(file) => {
                let recorder = Recorder::new(kind, file, size, name, start, LARGEST)?;
                return Ok((recorder, path));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("no free name for the recording"))
}

fn make_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}
