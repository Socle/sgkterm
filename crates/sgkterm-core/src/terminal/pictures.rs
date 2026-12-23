// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures in the output, in the way of `imgcat`: a sequence
//! (`OSC 1337 ; File=` options `:` the file in base64, then the bell) carries a
//! whole file, or several carry it in parts (`MultipartFile=` options,
//! `FilePart=` some of the base64, `FileEnd`). The program writes it where the cursor is; here it takes cells,
//! as text does, so that it goes up into the history, is cut by a resize and
//! leaves the screen as the text around it.
//!
//! The emulation never sees the sequence. What it receives instead, to give the
//! cells, is one character for each row of the picture: a character of the
//! private plane 15 which says which picture, followed by a combining mark
//! which says which row. The view draws the picture over those cells, which
//! show no text. Nothing is asked of the server and nothing is sent to it.

use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    fmt,
    io::{BufRead, Cursor},
    sync::Arc,
};

use data_encoding::BASE64;
use image::{DynamicImage, ImageReader, Limits};

/// The sign beginning every sequence of the terminal.
const ESCAPE: u8 = 0x1b;
/// What follows it, up to the options.
const START: &[u8] = b"\x1b]1337;";
/// The longest sequence taken, in bytes: more is dropped, and the output goes on.
const SEQUENCE_LIMIT: usize = 24 * 1024 * 1024;
/// The most the pictures kept may weigh, in bytes of pixels. The oldest go first.
pub const LIMIT: usize = 128 * 1024 * 1024;
/// The longest side kept of a picture, in pixels: a larger one is reduced.
const LONGEST_SIDE: u32 = 1600;
/// The largest picture decoded, in pixels of one side.
const DECODED_SIDE: u32 = 6000;
/// The most memory a decoding may take.
const DECODED_BYTES: u64 = 256 * 1024 * 1024;
/// The most rows a picture takes. The mark of a row is a character of one block
/// of combining marks, which holds 112.
const MOST_ROWS: usize = 100;
/// The first character of the plane, which names the first picture.
const FIRST: u32 = 0xF0000;
/// The number of pictures named before the first name is used again.
const NAMES: u32 = 0xFFFD;
/// The combining mark of the first row.
const FIRST_MARK: u32 = 0x300;

/// A picture, as the view draws it.
#[derive(Clone)]
pub struct Picture {
    /// Its name among the pictures kept.
    pub id: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, four bytes each (red, green, blue, alpha), row by row.
    pub rgba: Vec<u8>,
    /// Number of cells it takes across.
    pub columns: usize,
    /// Number of cells it takes down.
    pub rows: usize,
    /// How far across it is drawn, in cells: it may end within one.
    pub across: f32,
    /// How far down it is drawn, in cells.
    pub down: f32,
}

impl fmt::Debug for Picture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Picture")
            .field("id", &self.id)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Picture {}

/// One row of a picture, on a row of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureSlice {
    /// Column of its first cell.
    pub column: usize,
    /// Number of cells it takes across, as far as the screen goes.
    pub columns: usize,
    /// Which row of the picture this is, from 0.
    pub row: usize,
    /// Number of rows of the picture.
    pub rows: usize,
    /// The picture.
    pub picture: Arc<Picture>,
}

/// A piece of what the program wrote.
pub(super) enum Chunk<'a> {
    /// Bytes for the emulation.
    Plain(Cow<'a, [u8]>),
    /// The inside of a sequence of a picture, without its ends.
    File(Vec<u8>),
}

#[derive(Default)]
enum Reading {
    #[default]
    Plain,
    /// The first bytes of the sign of a picture were seen.
    Start(usize),
    /// Inside the sequence.
    Body {
        data: Vec<u8>,
        /// The sign of the other end came, and may be followed by its backslash.
        escaped: bool,
        /// Too long: what comes is skipped.
        dropped: bool,
    },
}

/// Whether the sign of a picture is in these bytes, or begins at their end.
fn may_begin_a_picture(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    // Reading a slice cannot fail; it looks for the byte a block at a time.
    while rest.skip_until(ESCAPE).unwrap_or_default() > 0 {
        // It also stops at the end of bytes holding no such byte.
        if bytes[bytes.len() - rest.len() - 1] != ESCAPE {
            return false;
        }
        let seen = rest.len().min(START.len() - 1);
        if rest[..seen] == START[1..=seen] {
            return true;
        }
    }
    false
}

/// Cuts the sequences of pictures out of the output as it goes by.
#[derive(Default)]
pub(super) struct Splitter {
    reading: Reading,
    /// The picture being sent in parts: its options, `:`, then what came of it.
    parts: Option<Vec<u8>>,
}

impl Splitter {
    /// What the program wrote, in order, without the sequences of pictures. Bytes
    /// that may begin one are kept until the next call says which they were.
    pub(super) fn split<'a>(&mut self, bytes: &'a [u8]) -> Vec<Chunk<'a>> {
        // Nearly always, there is nothing to cut: coloured output is full of
        // sequences, and almost none is that of a picture.
        if matches!(self.reading, Reading::Plain) && !may_begin_a_picture(bytes) {
            return vec![Chunk::Plain(Cow::Borrowed(bytes))];
        }
        let mut out = Vec::new();
        let mut plain = Vec::new();
        for &byte in bytes {
            self.take(byte, &mut plain, &mut out);
        }
        if !plain.is_empty() {
            out.push(Chunk::Plain(Cow::Owned(plain)));
        }
        out
    }

    fn take<'a>(&mut self, byte: u8, plain: &mut Vec<u8>, out: &mut Vec<Chunk<'a>>) {
        match &mut self.reading {
            Reading::Plain => {
                if byte == ESCAPE {
                    self.reading = Reading::Start(1);
                } else {
                    plain.push(byte);
                }
            }
            Reading::Start(seen) => {
                let seen = *seen;
                if START[seen] == byte {
                    self.reading = if seen + 1 == START.len() {
                        Reading::Body {
                            data: Vec::new(),
                            escaped: false,
                            dropped: false,
                        }
                    } else {
                        Reading::Start(seen + 1)
                    };
                } else {
                    // Another sequence: what was held goes on, and this byte
                    // may begin one.
                    plain.extend_from_slice(&START[..seen]);
                    self.reading = Reading::Plain;
                    self.take(byte, plain, out);
                }
            }
            Reading::Body {
                data,
                escaped,
                dropped,
            } => match byte {
                0x07 => self.end(plain, out),
                b'\\' if *escaped => self.end(plain, out),
                // Cancelled.
                0x18 | 0x1a => self.reading = Reading::Plain,
                ESCAPE => {
                    if *escaped {
                        // Two signs: the first ended nothing, the second may
                        // begin a sequence.
                        self.reading = Reading::Start(1);
                    } else {
                        *escaped = true;
                    }
                }
                byte => {
                    if *escaped {
                        // A sequence cut short by another. The picture is lost
                        // and what follows is the program's to say.
                        self.reading = Reading::Plain;
                        self.take(ESCAPE, plain, out);
                        self.take(byte, plain, out);
                    } else if !*dropped {
                        if data.len() >= SEQUENCE_LIMIT {
                            *dropped = true;
                            *data = Vec::new();
                        } else {
                            data.push(byte);
                        }
                    }
                }
            },
        }
    }

    fn end<'a>(&mut self, plain: &mut Vec<u8>, out: &mut Vec<Chunk<'a>>) {
        let Reading::Body { data, dropped, .. } = std::mem::take(&mut self.reading) else {
            return;
        };
        if dropped {
            return;
        }
        let file = if let Some(file) = data.strip_prefix(b"File=") {
            file.to_vec()
        } else if let Some(options) = data.strip_prefix(b"MultipartFile=") {
            self.parts = Some([options, b":"].concat());
            return;
        } else if let Some(part) = data.strip_prefix(b"FilePart=") {
            if let Some(parts) = &mut self.parts {
                if parts.len() + part.len() > SEQUENCE_LIMIT {
                    self.parts = None;
                } else {
                    parts.extend_from_slice(part);
                }
            }
            return;
        } else if data == b"FileEnd" {
            match self.parts.take() {
                Some(file) => file,
                None => return,
            }
        } else {
            // Another sequence of the same number: it goes on to its reader.
            plain.extend_from_slice(START);
            plain.extend_from_slice(&data);
            plain.push(0x07);
            return;
        };
        if !plain.is_empty() {
            out.push(Chunk::Plain(Cow::Owned(std::mem::take(plain))));
        }
        out.push(Chunk::File(file));
    }
}

/// A size the program asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Length {
    /// What the picture has.
    Auto,
    Cells(f64),
    Pixels(f64),
    /// Of the screen.
    Percent(f64),
}

impl Length {
    fn of(text: &str) -> Self {
        let number = |text: &str| {
            text.parse::<f64>()
                .ok()
                .filter(|n| *n > 0.0 && n.is_finite())
        };
        if let Some(pixels) = text.strip_suffix("px") {
            number(pixels).map_or(Self::Auto, Self::Pixels)
        } else if let Some(percent) = text.strip_suffix('%') {
            number(percent).map_or(Self::Auto, Self::Percent)
        } else {
            number(text).map_or(Self::Auto, Self::Cells)
        }
    }

    /// In pixels, along a side of `cell` pixels per cell on a screen of `cells`.
    fn pixels(self, cell: f64, cells: f64) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Cells(count) => Some(count * cell),
            Self::Pixels(pixels) => Some(pixels),
            Self::Percent(percent) => Some(cells * cell * percent / 100.0),
        }
    }
}

/// What a sequence asks.
struct Request {
    width: Length,
    height: Length,
    keep_shape: bool,
    file: Vec<u8>,
}

/// Reads the inside of a sequence, if it shows a picture.
fn request(sequence: &[u8]) -> Option<Request> {
    let colon = sequence.iter().position(|byte| *byte == b':')?;
    let options = std::str::from_utf8(&sequence[..colon]).ok()?;
    let mut request = Request {
        width: Length::Auto,
        height: Length::Auto,
        keep_shape: true,
        file: Vec::new(),
    };
    let mut inline = false;
    for option in options.split(';') {
        let Some((key, value)) = option.split_once('=') else {
            continue;
        };
        match key {
            "inline" => inline = value == "1",
            "width" => request.width = Length::of(value),
            "height" => request.height = Length::of(value),
            "preserveAspectRatio" => request.keep_shape = value != "0",
            _ => {}
        }
    }
    // Without it, the file is sent to be saved, which nothing here does.
    if !inline {
        return None;
    }
    let text: Vec<u8> = sequence[colon + 1..]
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    request.file = BASE64.decode(&text).ok()?;
    Some(request)
}

/// The cells a picture takes, from its pixels and what was asked, on a screen
/// of `screen` cells with `room` columns left of the cursor.
fn cells(
    natural: (f64, f64),
    cell: (f64, f64),
    request: &Request,
    screen: (usize, usize),
    room: usize,
) -> (usize, usize, f32, f32) {
    let (columns, rows) = (screen.0 as f64, screen.1 as f64);
    let wanted = (
        request.width.pixels(cell.0, columns),
        request.height.pixels(cell.1, rows),
    );
    let (mut width, mut height) = match wanted {
        (None, None) => natural,
        (Some(width), None) if request.keep_shape => (width, width * natural.1 / natural.0),
        (None, Some(height)) if request.keep_shape => (height * natural.0 / natural.1, height),
        (width, height) => {
            let width = width.unwrap_or(natural.0);
            let height = height.unwrap_or(natural.1);
            if request.keep_shape && wanted.0.is_some() && wanted.1.is_some() {
                let scale = (width / natural.0).min(height / natural.1);
                (natural.0 * scale, natural.1 * scale)
            } else {
                (width, height)
            }
        }
    };
    // What the screen has: the columns after the cursor, and nearly its height.
    let most_rows = screen.1.saturating_sub(1).clamp(1, MOST_ROWS) as f64;
    let (room_width, room_height) = (room as f64 * cell.0, most_rows * cell.1);
    if request.keep_shape {
        let scale = (room_width / width).min(room_height / height).min(1.0);
        width *= scale;
        height *= scale;
    } else {
        width = width.min(room_width);
        height = height.min(room_height);
    }
    let count = |pixels: f64, cell: f64| (pixels / cell - 1e-9).ceil().max(1.0) as usize;
    let across = count(width, cell.0).min(room.max(1));
    let down = count(height, cell.1).min(most_rows as usize);
    (
        across,
        down,
        (width / cell.0).min(across as f64) as f32,
        (height / cell.1).min(down as f64) as f32,
    )
}

/// The pictures of a terminal.
#[derive(Default)]
pub(super) struct Pictures {
    next: u32,
    /// The oldest first.
    kept: VecDeque<Arc<Picture>>,
    by_id: HashMap<u32, Arc<Picture>>,
    bytes: usize,
}

impl Pictures {
    /// Weight of the pictures kept, in bytes.
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn get(&self, id: u32) -> Option<&Arc<Picture>> {
        self.by_id.get(&id)
    }

    fn forget(&mut self, id: u32) {
        if let Some(picture) = self.by_id.remove(&id) {
            self.bytes -= picture.rgba.len();
            self.kept.retain(|kept| kept.id != id);
        }
    }

    /// Decodes what a sequence carries and keeps it. The bytes to give the
    /// emulation, to take its cells, come back with the picture's name.
    pub(super) fn show(
        &mut self,
        sequence: &[u8],
        cell: (f32, f32),
        screen: (usize, usize),
        column: usize,
    ) -> Option<Vec<u8>> {
        let request = request(sequence)?;
        let image = decode(&request.file)?;
        let natural = (f64::from(image.width()), f64::from(image.height()));
        let room = screen.0.saturating_sub(column).max(1);
        let (columns, rows, across, down) = cells(
            natural,
            (f64::from(cell.0.max(1.0)), f64::from(cell.1.max(1.0))),
            &request,
            screen,
            room,
        );
        let image = if image.width() > LONGEST_SIDE || image.height() > LONGEST_SIDE {
            image.thumbnail(LONGEST_SIDE, LONGEST_SIDE)
        } else {
            image
        };
        let rgba = image.into_rgba8();
        if rgba.len() > LIMIT {
            return None;
        }
        let id = self.next;
        self.next = (self.next + 1) % NAMES;
        self.forget(id);
        let picture = Arc::new(Picture {
            id,
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
            columns,
            rows,
            across,
            down,
        });
        self.bytes += picture.rgba.len();
        self.kept.push_back(picture.clone());
        self.by_id.insert(id, picture);
        while self.bytes > LIMIT {
            let Some(oldest) = self.kept.front().map(|picture| picture.id) else {
                break;
            };
            self.forget(oldest);
        }
        Some(cells_for(id, columns, rows, column))
    }
}

/// Decodes a file, within what is reasonable.
fn decode(file: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(DECODED_SIDE);
    limits.max_image_height = Some(DECODED_SIDE);
    limits.max_alloc = Some(DECODED_BYTES);
    reader.limits(limits);
    reader.decode().ok()
}

/// What to write for the emulation to take the cells of a picture, from a
/// cursor at `column`.
fn cells_for(id: u32, columns: usize, rows: usize, column: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for row in 0..rows {
        if row > 0 {
            bytes.extend_from_slice(b"\r\n");
            if column > 0 {
                bytes.extend_from_slice(format!("\x1b[{}G", column + 1).as_bytes());
            }
        }
        let mut buffer = [0; 4];
        for character in placeholder(id, row) {
            bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
        }
        bytes.resize(bytes.len() + columns - 1, b' ');
    }
    bytes
}

/// The characters standing for a row of a picture.
fn placeholder(id: u32, row: usize) -> [char; 2] {
    let character = |code: u32| char::from_u32(code).unwrap_or(' ');
    [character(FIRST + id), character(FIRST_MARK + row as u32)]
}

/// The picture and row a cell stands for, from its character and its marks.
pub(super) fn placeholder_of(character: char, marks: Option<&[char]>) -> Option<(u32, usize)> {
    let id = (character as u32)
        .checked_sub(FIRST)
        .filter(|id| *id < NAMES)?;
    let mark = (*marks?.first()? as u32).checked_sub(FIRST_MARK)?;
    (mark < 112).then_some((id, mark as usize))
}

/// A text without what stands for pictures.
pub(super) fn without_placeholders(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if (FIRST..FIRST + NAMES).contains(&(character as u32)) {
            while characters
                .next_if(|mark| (FIRST_MARK..FIRST_MARK + 112).contains(&(*mark as u32)))
                .is_some()
            {}
        } else {
            clean.push(character);
        }
    }
    clean
}
