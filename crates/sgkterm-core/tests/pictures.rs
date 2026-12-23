// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pictures in the output of a terminal, written the way `imgcat` does: one
//! sequence carrying a whole file. They take cells of the screen, as text does,
//! and go up into the history with it.

use std::io::Cursor;

use data_encoding::BASE64;
use image::{ImageFormat, Rgba, RgbaImage};
use sgkterm_core::{
    terminal::{CellPoint, SelectionKind, Terminal, TerminalSize},
    theme::Theme,
};

/// A picture of one colour, as a PNG file.
fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbaImage::from_pixel(width, height, Rgba([200, 30, 30, 255]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// What a program writes to show a file, ended by the bell.
fn show(options: &str, file: &[u8]) -> Vec<u8> {
    let mut bytes = format!("\x1b]1337;File=inline=1;{options}:").into_bytes();
    bytes.extend(BASE64.encode(file).into_bytes());
    bytes.push(0x07);
    bytes
}

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(TerminalSize::new(40, 10), 100, Theme::dark());
    terminal.set_cell_pixels(8.0, 16.0);
    terminal
}

#[test]
fn a_picture_takes_the_cells_it_is_told() {
    let mut terminal = terminal();
    terminal.advance(&show("width=4;height=2", &png(40, 40)));
    let screen = terminal.screen();
    for (row, expected) in [(0, 0), (1, 1)] {
        let slices = &screen.rows[row].pictures;
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].column, 0);
        assert_eq!(slices[0].columns, 4);
        assert_eq!(slices[0].row, expected);
        assert_eq!(slices[0].rows, 2);
    }
    assert!(screen.rows[2].pictures.is_empty());
    // What the program writes next goes under it.
    let cursor = screen.cursor.unwrap();
    assert_eq!(cursor.row, 1);
}

#[test]
fn the_cells_of_a_picture_show_no_text() {
    let mut terminal = terminal();
    terminal.advance(b"ab");
    terminal.advance(&show("width=3;height=2", &png(30, 30)));
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].text(), "ab");
    assert_eq!(screen.rows[1].text(), "");
    // It starts where the cursor was.
    assert_eq!(screen.rows[0].pictures[0].column, 2);
    assert_eq!(screen.rows[1].pictures[0].column, 2);
}

#[test]
fn text_goes_on_after_a_picture() {
    let mut terminal = terminal();
    terminal.advance(b"before\r\n");
    terminal.advance(&show("width=2;height=1", &png(8, 8)));
    terminal.advance(b"\r\nafter");
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].text(), "before");
    assert_eq!(screen.rows[1].pictures.len(), 1);
    assert_eq!(screen.rows[2].text(), "after");
}

#[test]
fn without_a_size_a_picture_has_that_of_its_pixels() {
    let mut terminal = terminal();
    // 80 by 32 pixels in cells of 8 by 16.
    terminal.advance(&show("", &png(80, 32)));
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].pictures[0].columns, 10);
    assert_eq!(screen.rows[0].pictures[0].rows, 2);
    assert_eq!(screen.rows[1].pictures[0].row, 1);
}

#[test]
fn a_wide_picture_is_narrowed_to_the_screen_and_keeps_its_shape() {
    let mut terminal = terminal();
    // 800 by 160 pixels would take 100 columns: 40 are there, which make 320
    // pixels of width and so 64 of height, 4 rows.
    terminal.advance(&show("", &png(800, 160)));
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].pictures[0].columns, 40);
    assert_eq!(screen.rows[0].pictures[0].rows, 4);
}

#[test]
fn a_size_in_pixels_or_in_percent_is_understood() {
    let mut terminal = terminal();
    // A square keeps its shape in the box: 32 pixels, 4 columns by 2 rows.
    terminal.advance(&show("width=64px;height=32px", &png(10, 10)));
    assert_eq!(terminal.screen().rows[0].pictures[0].columns, 4);
    assert_eq!(terminal.screen().rows[0].pictures[0].rows, 2);

    let mut terminal = self::terminal();
    terminal.advance(&show(
        "width=50%;preserveAspectRatio=0;height=1",
        &png(10, 10),
    ));
    assert_eq!(terminal.screen().rows[0].pictures[0].columns, 20);
    assert_eq!(terminal.screen().rows[0].pictures[0].rows, 1);
}

#[test]
fn the_shape_is_kept_unless_the_program_says_not() {
    let mut terminal = terminal();
    // A square, asked in a box of 10 columns by 1 row: it keeps its shape and
    // fits the row.
    terminal.advance(&show("width=10;height=1", &png(100, 100)));
    let slice = &terminal.screen().rows[0].pictures[0];
    assert_eq!((slice.columns, slice.rows), (2, 1));

    let mut terminal = self::terminal();
    terminal.advance(&show(
        "width=10;height=1;preserveAspectRatio=0",
        &png(100, 100),
    ));
    let slice = &terminal.screen().rows[0].pictures[0];
    assert_eq!((slice.columns, slice.rows), (10, 1));
}

#[test]
fn a_sequence_cut_in_pieces_is_read_as_one() {
    let mut terminal = terminal();
    let bytes = show("width=3;height=1", &png(24, 16));
    for piece in bytes.chunks(7) {
        terminal.advance(piece);
    }
    assert_eq!(terminal.screen().rows[0].pictures.len(), 1);
    assert_eq!(terminal.screen().rows[0].pictures[0].columns, 3);
}

#[test]
fn the_other_end_of_a_sequence_ends_it_as_well() {
    let mut terminal = terminal();
    let mut bytes = show("width=3;height=1", &png(24, 16));
    bytes.pop();
    bytes.extend(b"\x1b\\ok");
    terminal.advance(&bytes);
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].pictures.len(), 1);
    // The text goes on to the right of the picture, which took 3 cells.
    assert_eq!(screen.rows[0].text(), "   ok");
}

#[test]
fn what_is_not_a_picture_draws_nothing_and_stops_nothing() {
    let mut terminal = terminal();
    terminal.advance(&show("width=3;height=1", b"not an image at all"));
    terminal.advance(b"\x1b]1337;File=inline=1:!!! not base64 !!!\x07");
    terminal.advance(b"still here");
    let screen = terminal.screen();
    assert!(screen.rows.iter().all(|row| row.pictures.is_empty()));
    assert_eq!(screen.rows[0].text(), "still here");
}

#[test]
fn a_file_offered_for_download_is_not_drawn() {
    let mut terminal = terminal();
    let mut bytes = b"\x1b]1337;File=name=YQ==;inline=0:".to_vec();
    bytes.extend(BASE64.encode(&png(8, 8)).into_bytes());
    bytes.push(0x07);
    terminal.advance(&bytes);
    terminal.advance(b"x");
    let screen = terminal.screen();
    assert!(screen.rows[0].pictures.is_empty());
    assert_eq!(screen.rows[0].text(), "x");
}

#[test]
fn other_sequences_pass_untouched() {
    let mut terminal = terminal();
    // A title, then something near the sign of the pictures.
    let events = terminal.advance(b"\x1b]0;a title\x07\x1b]1337;SetMark\x07\x1b[31mred");
    assert!(events.iter().any(|event| matches!(
        event,
        sgkterm_core::terminal::TerminalEvent::Title(Some(title)) if title == "a title"
    )));
    assert_eq!(terminal.screen().rows[0].text(), "red");
}

#[test]
fn a_sequence_too_long_is_dropped_and_the_output_goes_on() {
    let mut terminal = terminal();
    let mut bytes = b"\x1b]1337;File=inline=1:".to_vec();
    bytes.resize(bytes.len() + 40 * 1024 * 1024, b'A');
    bytes.push(0x07);
    bytes.extend(b"after");
    terminal.advance(&bytes);
    let screen = terminal.screen();
    assert!(screen.rows[0].pictures.is_empty());
    assert_eq!(screen.rows[0].text(), "after");
}

#[test]
fn a_large_picture_is_reduced_in_memory() {
    let mut terminal = terminal();
    terminal.advance(&show("width=10;height=1", &png(4000, 100)));
    let slice = &terminal.screen().rows[0].pictures[0];
    assert!(slice.picture.width <= 1600);
    assert_eq!(
        slice.picture.rgba.len(),
        slice.picture.width as usize * slice.picture.height as usize * 4
    );
}

#[test]
fn a_picture_goes_into_the_history_with_the_text() {
    let mut terminal = terminal();
    terminal.advance(&show("width=2;height=1", &png(16, 16)));
    for _ in 0..12 {
        terminal.advance(b"\r\nline");
    }
    assert!(
        terminal
            .screen()
            .rows
            .iter()
            .all(|row| row.pictures.is_empty())
    );
    terminal.scroll(20);
    let screen = terminal.screen();
    assert!(screen.rows.iter().any(|row| !row.pictures.is_empty()));
}

#[test]
fn copying_gives_no_trace_of_a_picture() {
    let mut terminal = terminal();
    terminal.advance(b"ab");
    terminal.advance(&show("width=3;height=1", &png(24, 16)));
    terminal.advance(b"cd");
    terminal.start_selection(CellPoint::left(0, 0), SelectionKind::Line);
    let text = terminal.selected_text().unwrap();
    assert!(text.contains("ab"));
    assert!(text.contains("cd"));
    assert!(
        text.chars()
            .all(|c| !('\u{f0000}'..='\u{ffffd}').contains(&c))
    );
    assert!(text.chars().all(|c| !('\u{300}'..='\u{36f}').contains(&c)));
}

#[test]
fn the_pictures_kept_have_a_limit() {
    let mut terminal = terminal();
    // About 4 MB each, in the screen as well as in the history.
    for _ in 0..40 {
        terminal.advance(&show("width=1;height=1", &png(1000, 1000)));
        terminal.advance(b"\r\n");
    }
    let kept = terminal.pictures_kept();
    assert!(kept <= sgkterm_core::terminal::PICTURES_LIMIT);
    assert!(kept >= 4_000_000);
    // The newest is still drawn.
    let drawn = terminal
        .screen()
        .rows
        .iter()
        .filter(|row| !row.pictures.is_empty())
        .count();
    assert!(drawn >= 1);
}

#[test]
fn a_picture_evicted_leaves_its_cells_blank() {
    let mut terminal = terminal();
    for _ in 0..40 {
        terminal.advance(&show("width=1;height=1", &png(1000, 1000)));
        terminal.advance(b"\r\n");
    }
    terminal.scroll(100);
    let screen = terminal.screen();
    // The oldest are far in the history; whatever the view shows has no stray
    // character where a picture was.
    for row in &screen.rows {
        assert!(row.text().chars().all(|c| c == ' ' || !c.is_control()));
        assert!(
            !row.text()
                .chars()
                .any(|c| ('\u{f0000}'..='\u{ffffd}').contains(&c))
        );
    }
}

/// The output comes in the pieces the system gives, cut anywhere.
#[test]
fn an_output_cut_anywhere_reads_the_same() {
    let mut bytes = b"\x1b[31mred\x1b[0m \x1b]133;C\x07\x1b]13x\x1b".to_vec();
    bytes.extend(b"\x1b]1337;SetMark\x07");
    bytes.extend(show("width=3;height=1", &png(24, 16)));
    bytes.extend(b"after\x1b]133;D;2\x1b\\ \x1b]7;file://alpha/srv\x07end");
    let read = |pieces: &[&[u8]]| {
        let mut terminal = terminal();
        for piece in pieces {
            terminal.advance(piece);
        }
        let screen = terminal.screen();
        let text: Vec<String> = screen.rows.iter().map(|row| row.text()).collect();
        let pictures: Vec<usize> = screen.rows.iter().map(|row| row.pictures.len()).collect();
        (text, pictures, terminal.take_marks(), terminal.folder())
    };
    let whole = read(&[&bytes]);
    for cut in 1..bytes.len() {
        let (head, tail) = bytes.split_at(cut);
        assert_eq!(read(&[head, tail]), whole, "cut at {cut}");
    }
    let each: Vec<&[u8]> = bytes.chunks(1).collect();
    assert_eq!(read(&each), whole);
}

/// What `imgcat` writes unless told otherwise: the options, the file in small
/// pieces, then the end.
fn show_in_parts(options: &str, file: &[u8]) -> Vec<u8> {
    let mut bytes = format!("\x1b]1337;MultipartFile=inline=1;{options}\x07").into_bytes();
    for part in BASE64.encode(file).as_bytes().chunks(200) {
        bytes.extend_from_slice(b"\x1b]1337;FilePart=");
        bytes.extend_from_slice(part);
        bytes.push(0x07);
    }
    bytes.extend_from_slice(b"\x1b]1337;FileEnd\x07");
    bytes
}

#[test]
fn a_picture_sent_in_parts_is_shown() {
    let mut terminal = terminal();
    let sent = show_in_parts("size=1;width=4;height=2", &png(40, 40));
    // Cut anywhere, as a connection does.
    for piece in sent.chunks(7) {
        terminal.advance(piece);
    }
    let screen = terminal.screen();
    assert_eq!(screen.rows[0].pictures[0].columns, 4);
    assert_eq!(screen.rows[1].pictures[0].row, 1);
    assert_eq!(screen.rows[0].text(), "");
}

#[test]
fn parts_without_a_beginning_or_an_end_show_nothing() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b]1337;FilePart=aGVsbG8=\x07\x1b]1337;FileEnd\x07");
    let whole = show_in_parts("", &png(8, 16));
    terminal.advance(&whole[..whole.len() - b"\x1b]1337;FileEnd\x07".len()]);
    terminal.advance(b"text");
    let screen = terminal.screen();
    assert!(screen.rows.iter().all(|row| row.pictures.is_empty()));
    assert_eq!(screen.rows[0].text(), "text");
}

/// Parts without end must not fill the memory: the picture is given up.
#[test]
fn a_picture_too_long_in_parts_is_given_up() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b]1337;MultipartFile=inline=1\x07");
    let part = format!("\x1b]1337;FilePart={}\x07", "A".repeat(1024 * 1024));
    for _ in 0..30 {
        terminal.advance(part.as_bytes());
    }
    terminal.advance(b"\x1b]1337;FileEnd\x07after");
    assert_eq!(terminal.screen().rows[0].text(), "after");
}

/// The other sequences of the same number still reach their reader.
#[test]
fn what_is_not_a_picture_goes_on() {
    let mut terminal = terminal();
    terminal.advance(b"a\x1b]1337;CurrentDir=/srv\x1b\\b");
    assert_eq!(terminal.screen().rows[0].text(), "ab");
}

/// A picture rarely ends where a cell does: it is drawn at its own size in the
/// cells it takes, not stretched to fill them.
#[test]
fn a_picture_is_not_stretched_to_its_cells() {
    let mut terminal = terminal();
    terminal.set_cell_pixels(8.4, 18.0);
    terminal.resize(TerminalSize::new(80, 30));
    terminal.advance(&show("", &png(225, 225)));
    let screen = terminal.screen();
    let picture = &screen.rows[0].pictures[0].picture;
    assert_eq!((picture.columns, picture.rows), (27, 13));
    assert!(
        (picture.across * 8.4 - 225.0).abs() < 0.01,
        "{}",
        picture.across
    );
    assert!(
        (picture.down * 18.0 - 225.0).abs() < 0.01,
        "{}",
        picture.down
    );
}
