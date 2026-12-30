// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A terminal: what a program writes, kept as a screen and its history.
//!
//! The emulation is that of `alacritty_terminal`.

mod commands;
mod folder;
mod keyboard;
mod lines;
mod marks;
mod pictures;
mod settle;

pub use folder::{ShellAccounts, ShellFolder};
pub use marks::Mark;
pub use pictures::{LIMIT as PICTURES_LIMIT, Picture, PictureSlice};
pub use settle::{LEAST_COLUMNS, Resizing, SETTLED};

pub use commands::{CommandRecord, Followed, Readiness};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    grid::Grid,
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionRange, SelectionType},
    term::{Config, Term, TermMode, cell::Cell, cell::Flags, viewport_to_point},
    vte::ansi::{Color, CursorShape as Shape, NamedColor, Processor},
};

use folder::Whereabouts;
use marks::Marks;
use pictures::{Chunk, Pictures, Splitter};

use crate::{
    input::{InputMode, MouseTracking},
    patterns::Pattern,
    ssh::printable,
    theme::{Rgb, Theme},
};

/// The lines of history a search for an agent goes through.
const SEARCHED: usize = 10_000;

/// Size of a terminal, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    /// Number of columns.
    pub columns: u16,
    /// Number of rows.
    pub rows: u16,
}

impl TerminalSize {
    /// A size raised to the smallest a terminal can have: two columns, so that
    /// a wide character fits, and one row.
    pub fn new(columns: u16, rows: u16) -> Self {
        Self {
            columns: columns.max(2),
            rows: rows.max(1),
        }
    }
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.columns)
    }
}

/// Something the terminal asks of its surroundings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Bytes to send back to the program.
    Reply(Vec<u8>),
    /// The program named the terminal, or gave up the name.
    Title(Option<String>),
    /// The program rang the bell.
    Bell,
    /// The program put a text on the clipboard.
    CopyToClipboard(String),
}

/// A position on the visible screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPoint {
    /// Column, from 0.
    pub column: u16,
    /// Row of the visible screen, from 0.
    pub row: u16,
    /// Whether the position is in the right half of the cell.
    pub right_half: bool,
}

impl CellPoint {
    /// The left half of a cell.
    pub fn left(column: u16, row: u16) -> Self {
        Self {
            column,
            row,
            right_half: false,
        }
    }

    /// The right half of a cell.
    pub fn right(column: u16, row: u16) -> Self {
        Self {
            column,
            row,
            right_half: true,
        }
    }
}

/// How a selection grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionKind {
    /// Character by character.
    Characters,
    /// By whole words.
    Word,
    /// By whole lines.
    Line,
}

/// Where a search goes from the occurrence reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// No further than needed, while the text looked for is typed.
    Stay,
    /// Up, to what was written before.
    Older,
    /// Down, to what was written after.
    Newer,
}

/// The occurrence a search reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its rank, 1 being the newest.
    pub rank: usize,
    /// Number of occurrences.
    pub total: usize,
}

/// Characters of one row drawn with the same style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    /// Column of the first character.
    pub column: usize,
    /// The characters, one per column except for a wide or composed character,
    /// which is alone in its run.
    pub text: String,
    /// Colour of the characters.
    pub foreground: Rgb,
    /// Bold type.
    pub bold: bool,
    /// Italic type.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strikeout: bool,
    /// A lone wide or composed character, drawn at its natural width rather than
    /// one character per column.
    pub single: bool,
}

/// Cells of one row filled with a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Background {
    /// First column.
    pub column: usize,
    /// Number of columns.
    pub width: usize,
    /// The colour.
    pub colour: Rgb,
}

/// One row of the visible screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenRow {
    /// The text, from left to right.
    pub runs: Vec<TextRun>,
    /// The pictures, one row of each, over cells which show no text.
    pub pictures: Vec<PictureSlice>,
    /// The cells whose background differs from that of the terminal.
    pub backgrounds: Vec<Background>,
}

impl ScreenRow {
    /// The characters of the row, without their styles.
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// The character, with its marks, that starts at a column.
    pub fn character_at(&self, column: usize) -> Option<String> {
        self.runs.iter().find_map(|run| {
            let offset = column.checked_sub(run.column)?;
            if run.single {
                (offset == 0).then(|| run.text.clone())
            } else {
                run.text.chars().nth(offset).map(String::from)
            }
        })
    }
}

/// Shape of the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// Covers the cell.
    Block,
    /// A line under the cell.
    Underline,
    /// A line before the cell.
    Beam,
}

/// The cursor on the visible screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Column, from 0.
    pub column: usize,
    /// Row, from 0.
    pub row: usize,
    /// Shape.
    pub shape: CursorShape,
    /// Colour.
    pub colour: Rgb,
}

/// What a terminal shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The visible rows, from the top.
    pub rows: Vec<ScreenRow>,
    /// The cursor, unless hidden or out of view.
    pub cursor: Option<Cursor>,
    /// Colour behind the cells.
    pub background: Rgb,
    /// Lines of history between the view and the live screen.
    pub scrolled_back: usize,
    /// The rows of the command the user went to: the first, and how many.
    pub chosen: Option<(usize, usize)>,
}

#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<Event>>>);

impl EventListener for Collector {
    fn send_event(&self, event: Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }
}

/// A terminal emulator.
pub struct Terminal {
    term: Term<Collector>,
    parser: Processor,
    events: Collector,
    size: TerminalSize,
    theme: Theme,
    /// The text being searched.
    query: Option<String>,
    /// Where the pointer asks about links.
    hovered: Option<CellPoint>,
    /// The rows above and below that of the cursor which were of its line when
    /// it was last kept from being rewrapped, while nothing was written since.
    pinned: (i32, i32),
    /// Where the shell says it is.
    whereabouts: Whereabouts,
    /// What the shell signals of its commands.
    marks: Marks,
    /// Whether a mark was ever left on a line: without, none is looked for.
    marked: bool,
    /// Whether the shell ever said where a prompt or a command is.
    heard: bool,
    /// The command the shell said it is about to run.
    saying: Option<String>,
    /// Whether the last thing said is that a prompt waits.
    at_prompt: bool,
    /// What programs ask of the keyboard.
    keyboard: keyboard::Keyboard,
    /// The command the user went to, counted from the newest.
    chosen: Option<usize>,
    /// The words coloured in the output.
    patterns: Vec<Pattern>,
    /// Cuts the pictures out of the output.
    splitter: Splitter,
    /// The pictures the output showed.
    pictures: Pictures,
    /// Size of a cell in pixels, which gives a picture its cells.
    cell_pixels: (f32, f32),
}

/// Cells drawn differently from what the program asked.
struct Highlights {
    selection: Option<SelectionRange>,
    searched: BTreeSet<Point>,
    patterned: BTreeMap<Point, usize>,
    hovered: BTreeSet<Point>,
}

impl Terminal {
    /// An empty terminal keeping `history` lines above its screen.
    pub fn new(size: TerminalSize, history: usize, theme: Theme) -> Self {
        let events = Collector::default();
        let config = Config {
            scrolling_history: history,
            ..Config::default()
        };
        Self {
            term: Term::new(config, &size, events.clone()),
            parser: Processor::new(),
            events,
            size,
            theme,
            query: None,
            hovered: None,
            pinned: (0, 0),
            whereabouts: Whereabouts::default(),
            marks: Marks::default(),
            marked: false,
            heard: false,
            saying: None,
            at_prompt: false,
            keyboard: keyboard::Keyboard::default(),
            chosen: None,
            patterns: Vec::new(),
            splitter: Splitter::default(),
            pictures: Pictures::default(),
            cell_pixels: (8.0, 16.0),
        }
    }

    /// Reads what the program wrote.
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<TerminalEvent> {
        // The program writes: what is a line is its to say again.
        self.pinned = (0, 0);
        self.whereabouts.read(bytes);
        // Cut after each mark of a command, which is about the line the cursor
        // is on once what precedes it is drawn.
        let mut rest = bytes;
        while !rest.is_empty() {
            let (read, signal) = self.marks.read(rest);
            let (now, later) = rest.split_at(read);
            for chunk in self.splitter.split(now) {
                match chunk {
                    Chunk::Plain(bytes) => self.parser.advance(&mut self.term, &bytes),
                    Chunk::File(sequence) => self.show_picture(&sequence),
                }
            }
            if let Some(signal) = signal {
                self.pin(signal);
            }
            rest = later;
        }
        self.drain_events()
    }

    /// Takes the cells of a picture the program wrote, where its cursor is.
    fn show_picture(&mut self, sequence: &[u8]) {
        let screen = (usize::from(self.size.columns), usize::from(self.size.rows));
        let column = self.term.grid().cursor.point.column.0;
        if let Some(cells) = self
            .pictures
            .show(sequence, self.cell_pixels, screen, column)
        {
            self.parser.advance(&mut self.term, &cells);
        }
    }

    /// Tells the size of a cell in pixels, from which a picture's cells come.
    pub fn set_cell_pixels(&mut self, width: f32, height: f32) {
        self.cell_pixels = (width.max(1.0), height.max(1.0));
    }

    /// Weight of the pictures kept, in bytes.
    pub fn pictures_kept(&self) -> usize {
        self.pictures.bytes()
    }

    /// The moments of commands the shell signalled since this was last asked,
    /// oldest first.
    pub fn take_marks(&mut self) -> Vec<Mark> {
        self.marks.take_all()
    }

    /// The accounts the shell says it has.
    pub fn accounts(&self) -> ShellAccounts {
        self.whereabouts.accounts()
    }

    /// The folder the shell says it is in.
    pub fn folder(&self) -> ShellFolder {
        self.whereabouts.folder()
    }

    /// When an update the program is still composing must be shown anyway.
    pub fn pending_update(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Shows the update the program has not finished.
    pub fn flush_pending_update(&mut self) -> Vec<TerminalEvent> {
        self.parser.stop_sync(&mut self.term);
        self.drain_events()
    }

    fn drain_events(&mut self) -> Vec<TerminalEvent> {
        let events =
            std::mem::take(&mut *self.events.0.lock().unwrap_or_else(PoisonError::into_inner));
        for event in &events {
            if let Event::Title(title) = event {
                self.whereabouts.titled(title);
            }
        }
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::PtyWrite(text) => Some(TerminalEvent::Reply(text.into_bytes())),
                Event::ColorRequest(index, format) => {
                    let Rgb { r, g, b } = self.colour_at(index);
                    let colour = alacritty_terminal::vte::ansi::Rgb { r, g, b };
                    Some(TerminalEvent::Reply(format(colour).into_bytes()))
                }
                Event::TextAreaSizeRequest(format) => {
                    let size = WindowSize {
                        num_lines: self.size.rows,
                        num_cols: self.size.columns,
                        cell_width: 0,
                        cell_height: 0,
                    };
                    Some(TerminalEvent::Reply(format(size).into_bytes()))
                }
                // A remote program chooses it: it must read as it looks.
                Event::Title(title) => Some(TerminalEvent::Title(Some(printable(&title)))),
                Event::ResetTitle => Some(TerminalEvent::Title(None)),
                Event::Bell => Some(TerminalEvent::Bell),
                Event::ClipboardStore(_, text) => Some(TerminalEvent::CopyToClipboard(text)),
                // Reading the clipboard is refused by the emulator's settings.
                _ => None,
            })
            .collect()
    }

    /// Current size.
    pub fn size(&self) -> TerminalSize {
        self.size
    }

    /// Changes the size, rewrapping the lines, but for the one the cursor is on.
    pub fn resize(&mut self, size: TerminalSize) {
        if size.columns != self.size.columns {
            self.pin_cursor_line(usize::from(size.columns));
        }
        self.size = size;
        self.term.resize(size);
    }

    /// Keeps the rows of the line of the cursor as they are in a screen of
    /// `columns`, cut at its edge. A shell told of a new size writes the line
    /// being typed again, over the rows it held: once rewrapped, they are
    /// elsewhere, which leaves pieces of prompts behind and erases what is above.
    fn pin_cursor_line(&mut self, columns: usize) {
        // A full-screen program has nothing rewrapped.
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let grid = self.term.grid_mut();
        let former = grid.columns();
        let edge = Column(former - 1);
        // A line editor cannot go back above the screen: the history is kept.
        let top = Line(0);
        let bottom = Line(grid.screen_lines() as i32 - 1);
        let cursor = grid.cursor.point.line;
        let wraps = |line: Line| grid[line][edge].flags.contains(Flags::WRAPLINE);
        // Rows kept once no longer say that they are of one line.
        let (above, below) = self.pinned;
        let mut first = (cursor - above).max(top);
        while first > top && wraps(first - 1) {
            first -= 1;
        }
        let mut last = (cursor + below).min(bottom);
        while last < bottom && wraps(last) {
            last += 1;
        }
        self.pinned = (cursor.0 - first.0, last.0 - cursor.0);
        for line in (first.0..=last.0).map(Line) {
            grid[line][edge].flags.remove(Flags::WRAPLINE);
            if columns >= former {
                continue;
            }
            // A wide character loses its second cell: it goes whole.
            let end = Column(columns - 1);
            let cut = usize::from(grid[line][end].flags.contains(Flags::WIDE_CHAR));
            for column in columns - cut..former {
                grid[line][Column(column)] = Cell::default();
            }
        }
        if columns < former && grid.cursor.point.column.0 >= columns {
            grid.cursor.point.column = Column(columns - 1);
            grid.cursor.input_needs_wrap = false;
        }
    }

    /// Sets the words to colour; the settings check them.
    pub fn set_patterns(&mut self, patterns: Vec<Pattern>) {
        self.patterns = patterns;
    }

    /// Changes the colours.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// Moves the view up into the history, or down when `lines` is negative.
    pub fn scroll(&mut self, lines: i32) {
        self.chosen = None;
        self.term.scroll_display(Scroll::Delta(lines));
    }

    /// Puts the view `lines` above the live screen, as far as the history goes.
    pub fn scroll_back_to(&mut self, lines: usize) {
        let lines = lines.min(self.history());
        let delta = i64::try_from(lines).unwrap_or(i64::MAX)
            - i64::try_from(self.scrolled_back()).unwrap_or(i64::MAX);
        self.scroll(i32::try_from(delta).unwrap_or_default());
    }

    /// Returns to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.chosen = None;
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Gives back what the session that ended left on: a program over the whole
    /// screen, the mouse, the keys it took, a hidden cursor.
    pub fn leave_session(&mut self) {
        self.advance(
            b"\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b[0m\x1b[?25h",
        );
        self.keyboard = keyboard::Keyboard::default();
    }

    /// What the program asked of the input.
    pub fn mode(&self) -> InputMode {
        let mode = *self.term.mode();
        let has = |flag| mode.contains(flag);
        InputMode {
            application_cursor: has(TermMode::APP_CURSOR),
            bracketed_paste: has(TermMode::BRACKETED_PASTE),
            mouse: if has(TermMode::MOUSE_MOTION) {
                MouseTracking::Motion
            } else if has(TermMode::MOUSE_DRAG) {
                MouseTracking::Drag
            } else if has(TermMode::MOUSE_REPORT_CLICK) {
                MouseTracking::Click
            } else {
                MouseTracking::Off
            },
            sgr_mouse: has(TermMode::SGR_MOUSE),
            alternate_screen: has(TermMode::ALT_SCREEN),
            alternate_scroll: has(TermMode::ALTERNATE_SCROLL),
            focus_reporting: has(TermMode::FOCUS_IN_OUT),
            disambiguate_keys: self.keyboard.disambiguates(has(TermMode::ALT_SCREEN)),
        }
    }

    fn grid_point(&self, point: CellPoint) -> (Point, Side) {
        let row = usize::from(point.row.min(self.size.rows - 1));
        let column = usize::from(point.column.min(self.size.columns - 1));
        let offset = self.term.grid().display_offset();
        let side = if point.right_half {
            Side::Right
        } else {
            Side::Left
        };
        (
            viewport_to_point(offset, Point::new(row, Column(column))),
            side,
        )
    }

    /// Starts selecting at a point of the screen.
    pub fn start_selection(&mut self, point: CellPoint, kind: SelectionKind) {
        let (point, side) = self.grid_point(point);
        let kind = match kind {
            SelectionKind::Characters => SelectionType::Simple,
            SelectionKind::Word => SelectionType::Semantic,
            SelectionKind::Line => SelectionType::Lines,
        };
        self.term.selection = Some(Selection::new(kind, point, side));
    }

    /// Moves the end of the selection.
    pub fn extend_selection(&mut self, point: CellPoint) {
        let (point, side) = self.grid_point(point);
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    /// The last `count` lines written, history included, wrapped lines joined.
    pub fn last_lines(&self, count: usize) -> String {
        let lines = self.term.screen_lines() as i32;
        let history = self.term.grid().history_size() as i32;
        let written = (-history..lines).rev().find(|&line| {
            let row = &self.term.grid()[Line(line)];
            (0..self.term.columns()).any(|column| row[Column(column)].c != ' ')
        });
        let Some(last) = written else {
            return String::new();
        };
        let first = self.back(Line(last), count, Line(-history));
        self.visible(first, 0, Line(last))
    }

    /// The first row of the `count` lines ending at `last`, no higher than
    /// `top`: lines as written, however many rows a narrow pane wraps them on.
    fn back(&self, last: Line, count: usize, top: Line) -> Line {
        let edge = Column(self.term.columns() - 1);
        let grid: &Grid<Cell> = self.term.grid();
        let mut left = count.max(1);
        let mut line = last;
        while line > top {
            let above: Line = line - 1;
            let goes_on = grid[above][edge].flags.contains(Flags::WRAPLINE);
            if !goes_on {
                left -= 1;
                if left == 0 {
                    break;
                }
            }
            line -= 1;
        }
        line
    }

    /// The lines holding `words`, whatever their case, among the last
    /// [`SEARCHED`] ones: at most the last `count`, the oldest first.
    pub fn matching_lines(&self, words: &str, count: usize) -> Vec<String> {
        let words = words.to_lowercase();
        let mut found: Vec<_> = self
            .last_lines(SEARCHED)
            .lines()
            .rev()
            .filter(|line| line.to_lowercase().contains(&words))
            .take(count)
            .map(str::to_owned)
            .collect();
        found.reverse();
        found
    }

    /// What shows from a column of a row to the end of another, wrapped lines
    /// joined: neither what was left on them nor what is shown hidden.
    fn visible(&self, first: Line, from: usize, last: Line) -> String {
        let edge = Column(self.term.columns() - 1);
        let mut text = String::new();
        let mut line = first;
        while line <= last {
            let row = &self.term.grid()[line];
            let from = if line == first { from } else { 0 };
            for column in from..self.term.columns() {
                let cell = &row[Column(column)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                // What the user is not shown is not read.
                let shown = !cell.flags.contains(Flags::HIDDEN) && cell.c != '\t';
                text.push(if shown { cell.c } else { ' ' });
                text.extend(cell.zerowidth().into_iter().flatten());
            }
            if !row[edge].flags.contains(Flags::WRAPLINE) {
                text.truncate(text.trim_end_matches(' ').len());
                text.push('\n');
            }
            line += 1;
        }
        commands::without_marks(&text).trim_end().to_owned()
    }

    /// The selected text, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .map(|text| commands::without_marks(&text))
            .filter(|text| !text.is_empty())
    }

    /// The colour of an entry of the colour table, as the program may have
    /// changed it.
    fn colour_at(&self, index: usize) -> Rgb {
        if let Some(colour) = self.term.colors()[index] {
            return Rgb::new(colour.r, colour.g, colour.b);
        }
        let theme = &self.theme;
        match u8::try_from(index) {
            Ok(index) => theme.indexed(index),
            Err(_) if index == NamedColor::Background as usize => theme.background,
            Err(_) if index == NamedColor::Cursor as usize => theme.cursor,
            Err(_) => {
                let dim = NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize;
                if dim.contains(&index) {
                    theme.ansi[index - NamedColor::DimBlack as usize]
                        .faded_towards(theme.background)
                } else if index == NamedColor::DimForeground as usize {
                    theme.foreground.faded_towards(theme.background)
                } else {
                    theme.foreground
                }
            }
        }
    }

    fn resolve(&self, colour: Color) -> Rgb {
        match colour {
            Color::Named(name) => self.colour_at(name as usize),
            Color::Indexed(index) => self.colour_at(usize::from(index)),
            Color::Spec(c) => Rgb::new(c.r, c.g, c.b),
        }
    }

    /// The colour behind the cells, as [`screen`](Self::screen) gives it.
    pub fn background(&self) -> Rgb {
        self.colour_at(NamedColor::Background as usize)
    }

    /// Lines of history there are, above the live screen.
    pub fn history(&self) -> usize {
        self.term.grid().history_size()
    }

    /// The colour of the text without one of its own.
    pub fn foreground(&self) -> Rgb {
        self.colour_at(NamedColor::Foreground as usize)
    }

    /// Lines of history between the view and the live screen.
    pub fn scrolled_back(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// The cursor, unless hidden or out of view.
    pub fn cursor(&self) -> Option<Cursor> {
        let content = self.term.renderable_content();
        let shape = match content.cursor.shape {
            Shape::Block | Shape::HollowBlock => CursorShape::Block,
            Shape::Underline => CursorShape::Underline,
            Shape::Beam => CursorShape::Beam,
            Shape::Hidden => return None,
        };
        let row = usize::try_from(content.cursor.point.line.0 + content.display_offset as i32)
            .ok()
            .filter(|row| *row < usize::from(self.size.rows))?;
        Some(Cursor {
            column: content.cursor.point.column.0,
            row,
            shape,
            colour: self.colour_at(NamedColor::Cursor as usize),
        })
    }

    /// The characters of the row of the cursor, when it is shown.
    pub fn cursor_line(&self) -> Option<String> {
        let cursor = self.cursor()?;
        let line = Line(cursor.row as i32) - self.scrolled_back();
        // The highlights change colours only, never a character.
        let plain = Highlights {
            selection: None,
            searched: BTreeSet::new(),
            patterned: BTreeMap::new(),
            hovered: BTreeSet::new(),
        };
        Some(self.row(line, &plain, self.background()).text())
    }

    /// What the terminal shows now.
    pub fn screen(&self) -> Screen {
        let content = self.term.renderable_content();
        let background = self.background();
        let offset = content.display_offset;
        let highlights = Highlights {
            selection: content.selection,
            searched: self.searched_cells(),
            patterned: self.patterned_cells(),
            hovered: self.hovered_cells(),
        };
        let rows = (0..self.size.rows)
            .map(|row| {
                let line = Line(i32::from(row)) - offset;
                self.row(line, &highlights, background)
            })
            .collect();
        let cursor = self.cursor();
        Screen {
            rows,
            cursor,
            background,
            scrolled_back: offset,
            chosen: self.chosen_rows(),
        }
    }

    fn row(&self, line: Line, highlights: &Highlights, background: Rgb) -> ScreenRow {
        let cells = &self.term.grid()[line];
        let mut row = ScreenRow::default();
        // Whether the last run may receive the next character.
        let mut open = false;
        for column in 0..usize::from(self.size.columns) {
            let cell: &Cell = &cells[Column(column)];
            let spacer = cell.flags.contains(Flags::WIDE_CHAR_SPACER);
            let point = Point::new(line, Column(column));
            let selected = highlights
                .selection
                .is_some_and(|range| range.contains(point));

            let mut foreground = self.resolve(cell.fg);
            let mut fill = self.resolve(cell.bg);
            if cell.flags.contains(Flags::DIM) {
                foreground = foreground.faded_towards(fill);
            }
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut foreground, &mut fill);
            }
            if let Some(&place) = highlights.patterned.get(&point) {
                foreground = self.theme.ansi[place];
            }
            if selected {
                fill = self.theme.selection;
            } else if highlights.searched.contains(&point) {
                fill = self.theme.ansi[3];
                foreground = self.theme.background;
            }
            if fill != background {
                match row.backgrounds.last_mut() {
                    Some(last) if last.colour == fill && last.column + last.width == column => {
                        last.width += 1;
                    }
                    _ => row.backgrounds.push(Background {
                        column,
                        width: 1,
                        colour: fill,
                    }),
                }
            }
            if spacer {
                continue;
            }

            let stands_for = pictures::placeholder_of(cell.c, cell.zerowidth());
            if let Some((id, picture_row)) = stands_for
                && let Some(picture) = self.pictures.get(id).filter(|p| picture_row < p.rows)
            {
                row.pictures.push(PictureSlice {
                    column,
                    columns: picture.columns.min(usize::from(self.size.columns) - column),
                    row: picture_row,
                    rows: picture.rows,
                    picture: picture.clone(),
                });
            }
            let hidden = cell.flags.contains(Flags::HIDDEN);
            let character = match cell.c {
                '\t' => ' ',
                _ if hidden || stands_for.is_some() => ' ',
                character => character,
            };
            let marks = if stands_for.is_some() {
                &[]
            } else {
                cell.zerowidth().unwrap_or_default()
            };
            // What a command left on its line shows nothing.
            let shown = || marks.iter().copied().take_while(|&m| !commands::is_mark(m));
            let alone =
                cell.flags.contains(Flags::WIDE_CHAR) || (!hidden && shown().next().is_some());
            let next = TextRun {
                column,
                text: String::new(),
                foreground,
                bold: cell.flags.contains(Flags::BOLD),
                italic: cell.flags.contains(Flags::ITALIC),
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES)
                    || highlights.hovered.contains(&point),
                strikeout: cell.flags.contains(Flags::STRIKEOUT),
                single: alone,
            };
            let joins = open
                && !alone
                && row.runs.last().is_some_and(|last| {
                    last.foreground == next.foreground
                        && last.bold == next.bold
                        && last.italic == next.italic
                        && last.underline == next.underline
                        && last.strikeout == next.strikeout
                });
            if !joins {
                row.runs.push(next);
            }
            if let Some(run) = row.runs.last_mut() {
                run.text.push(character);
                if !hidden {
                    run.text.extend(shown());
                }
            }
            open = !alone;
        }
        trim_blank_end(&mut row.runs);
        row
    }
}

/// Removes the blanks ending a row, which need no drawing.
fn trim_blank_end(runs: &mut Vec<TextRun>) {
    while let Some(run) = runs.last_mut() {
        if !run.underline && !run.strikeout {
            let kept = run.text.trim_end_matches(' ').len();
            run.text.truncate(kept);
        }
        if !run.text.is_empty() {
            break;
        }
        runs.pop();
    }
}
