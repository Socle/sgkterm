// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Recording what a session shows: text to read, or a recording to replay.
//! Only the output is written, never what the user types.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::recording::{Kind, Recorder, Size, Status, open};

const SIZE: Size = Size {
    columns: 80,
    rows: 24,
};
const START: u64 = 1_790_000_000;

fn at() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(START)
}

fn text_of(chunks: &[&[u8]]) -> String {
    let mut recorder = Recorder::new(Kind::Text, Vec::new(), SIZE, "web", at(), u64::MAX).unwrap();
    for chunk in chunks {
        recorder.output(chunk, Duration::ZERO).unwrap();
    }
    let written = String::from_utf8(recorder.finish().unwrap()).unwrap();
    // Without the line saying what this is.
    written.split_once('\n').unwrap().1.to_owned()
}

#[test]
fn a_text_file_begins_with_what_it_holds() {
    let recorder = Recorder::new(Kind::Text, Vec::new(), SIZE, "web", at(), u64::MAX).unwrap();
    let written = String::from_utf8(recorder.finish().unwrap()).unwrap();
    assert_eq!(written, "# SGKterm: web, 2026-09-21T14:13:20Z\n");
}

#[test]
fn text_keeps_the_words_and_lines() {
    assert_eq!(text_of(&[b"hello\r\nworld\r\n"]), "hello\nworld\n");
    assert_eq!(text_of(&[b"caf\xc3\xa9\t\xe2\x82\xac\n"]), "café\t€\n");
}

#[test]
fn text_drops_colours_titles_and_other_sequences() {
    assert_eq!(text_of(&[b"\x1b[1;31mred\x1b[0m ok"]), "red ok");
    assert_eq!(text_of(&[b"\x1b]0;title\x07x"]), "x");
    assert_eq!(text_of(&[b"\x1b]7;file://m/tmp\x1b\\y"]), "y");
    assert_eq!(text_of(&[b"a\x1b(Bb\x1b=c\x1b7d"]), "abcd");
}

#[test]
fn text_drops_what_only_a_terminal_understands() {
    assert_eq!(text_of(&[b"a\x07b\x00c\x08d\x7fe"]), "abcde");
}

#[test]
fn text_reads_a_sequence_cut_between_chunks() {
    assert_eq!(
        text_of(&[b"a\x1b", b"[3", b"1mb\x1b]0;ti", b"tle\x07c"]),
        "abc"
    );
    assert_eq!(text_of(&[b"a\r", b"\nb"]), "a\nb");
}

#[test]
fn a_lone_carriage_return_starts_a_new_line() {
    assert_eq!(text_of(&[b"10%\r20%\r30%\n"]), "10%\n20%\n30%\n");
}

#[test]
fn an_unfinished_sequence_never_swallows_the_rest() {
    let mut endless = b"\x1b]0;".to_vec();
    endless.extend(std::iter::repeat_n(b'x', 5_000));
    endless.extend_from_slice(b"\nvisible\n");
    assert!(text_of(&[&endless]).contains("visible"));
}

#[test]
fn recording_stops_at_its_limit_and_says_so_once() {
    let mut recorder = Recorder::new(Kind::Text, Vec::new(), SIZE, "web", at(), 100).unwrap();
    let mut status = Status::Recording;
    for _ in 0..50 {
        status = recorder.output(b"0123456789\n", Duration::ZERO).unwrap();
    }
    assert_eq!(status, Status::Full);
    let written = String::from_utf8(recorder.finish().unwrap()).unwrap();
    assert!(written.len() < 100 + 200, "{}", written.len());
    assert_eq!(written.matches("size limit").count(), 1, "{written}");
}

fn cast_of(chunks: &[(&[u8], f64)]) -> Vec<String> {
    let mut recorder =
        Recorder::new(Kind::Replay, Vec::new(), SIZE, "web", at(), u64::MAX).unwrap();
    for (chunk, seconds) in chunks {
        recorder
            .output(chunk, Duration::from_secs_f64(*seconds))
            .unwrap();
    }
    String::from_utf8(recorder.finish().unwrap())
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_recording_to_replay_is_an_asciicast_file() {
    let lines = cast_of(&[(b"hi\r\n", 0.5), (b"\x1b[31mx\x1b[0m", 1.25)]);
    assert_eq!(
        lines[0],
        r#"{"version":2,"width":80,"height":24,"timestamp":1790000000,"title":"web"}"#
    );
    assert_eq!(lines[1], r#"[0.500000,"o","hi\r\n"]"#);
    assert_eq!(lines[2], r#"[1.250000,"o","\u001b[31mx\u001b[0m"]"#);
    assert_eq!(lines.len(), 3);
}

#[test]
fn what_is_written_in_json_cannot_break_out_of_its_string() {
    let lines = cast_of(&[(b"a\"b\\c\x00\x7f", 0.0)]);
    assert_eq!(lines[1], r#"[0.000000,"o","a\"b\\c\u0000\u007f"]"#);
    let title = {
        let mut recorder =
            Recorder::new(Kind::Replay, Vec::new(), SIZE, "we\"b\n{", at(), u64::MAX).unwrap();
        recorder.output(b"", Duration::ZERO).unwrap();
        String::from_utf8(recorder.finish().unwrap()).unwrap()
    };
    assert_eq!(title.lines().count(), 1, "{title}");
    assert!(title.contains(r#""title":"we\"b\n{""#), "{title}");
}

#[test]
fn a_character_cut_between_chunks_is_written_whole() {
    let lines = cast_of(&[(b"\xc3", 0.1), (b"\xa9!", 0.2)]);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[1], "[0.200000,\"o\",\"é!\"]");
    // What is not text is replaced, never written as it came.
    let lines = cast_of(&[(b"a\xffb", 0.0)]);
    assert_eq!(lines[1], "[0.000000,\"o\",\"a\u{fffd}b\"]");
}

#[test]
fn an_empty_chunk_writes_nothing() {
    assert_eq!(cast_of(&[(b"", 1.0)]).len(), 1);
}

#[test]
fn a_file_is_made_for_the_user_alone_and_never_replaces_another() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("recordings");
    let (first, _) = open(&root, "web/../1", Kind::Text, SIZE, at()).unwrap();
    let (second, path) = open(&root, "web/../1", Kind::Text, SIZE, at()).unwrap();
    assert!(path.starts_with(&root));
    let (replay, _) = open(&root, "web", Kind::Replay, SIZE, at()).unwrap();
    let mut names: Vec<String> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    drop((first, second, replay));
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.iter().all(|name| !name.contains('/')), "{names:?}");
    assert!(names.iter().any(|name| name.ends_with(".txt")));
    assert!(names.iter().any(|name| name.ends_with(".cast")));
    assert!(
        names
            .iter()
            .all(|name| name.contains("2026-09-21T14-13-20Z"))
    );
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&root), 0o700);
    for name in &names {
        assert_eq!(mode(&root.join(name)), 0o600, "{name}");
    }
}
