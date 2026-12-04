// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The end of a long command, as the shell signals it (`OSC 133`), and when the
//! user is told of it.

use std::time::{Duration, Instant};

use sgkterm_core::{
    command_end::{Finished, Watch},
    terminal::{Mark, Terminal, TerminalSize},
    theme::Theme,
};

fn terminal() -> Terminal {
    Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark())
}

fn marks(written: &[&[u8]]) -> Vec<Mark> {
    let mut terminal = terminal();
    for bytes in written {
        terminal.advance(bytes);
    }
    terminal.take_marks()
}

#[test]
fn a_shell_that_says_nothing_gives_no_mark() {
    assert_eq!(marks(&[b"$ sleep 5\r\nready\r\n"]), []);
}

#[test]
fn reads_the_start_and_the_end_with_its_status() {
    assert_eq!(
        marks(&[b"\x1b]133;C\x07out\r\n\x1b]133;D;3\x07"]),
        [Mark::Started, Mark::Ended(Some(3))]
    );
}

#[test]
fn reads_both_ways_to_end_a_sequence() {
    assert_eq!(
        marks(&[b"\x1b]133;C\x1b\\\x1b]133;D;0\x1b\\"]),
        [Mark::Started, Mark::Ended(Some(0))]
    );
}

#[test]
fn an_end_without_status_has_none() {
    assert_eq!(marks(&[b"\x1b]133;D\x07"]), [Mark::Ended(None)]);
    assert_eq!(marks(&[b"\x1b]133;D;oops\x07"]), [Mark::Ended(None)]);
}

#[test]
fn reads_a_sequence_cut_between_two_chunks() {
    assert_eq!(marks(&[b"\x1b]13", b"3;", b"C", b"\x07"]), [Mark::Started]);
}

#[test]
fn the_other_marks_and_other_sequences_are_passed_over() {
    assert_eq!(
        marks(&[b"\x1b]133;A\x07\x1b]133;B\x07\x1b]7;file://m/tmp\x07\x1b]0;t\x07\x1b[1m"]),
        []
    );
}

#[test]
fn what_follows_a_string_terminator_is_not_swallowed() {
    assert_eq!(
        marks(&[b"\x1b]0;title\x1b\\text \x1b]133;C\x07"]),
        [Mark::Started]
    );
}

#[test]
fn a_cancelled_or_endless_sequence_gives_nothing() {
    assert_eq!(marks(&[b"\x1b]133;C\x18\x07"]), []);
    let mut long = b"\x1b]133;C;".to_vec();
    long.extend(std::iter::repeat_n(b'x', 10_000));
    long.push(0x07);
    assert_eq!(marks(&[&long]), []);
}

#[test]
fn marks_are_taken_once_and_kept_few() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b]133;C\x07");
    assert_eq!(terminal.take_marks(), [Mark::Started]);
    assert_eq!(terminal.take_marks(), []);
    for _ in 0..10_000 {
        terminal.advance(b"\x1b]133;C\x07");
    }
    assert!(terminal.take_marks().len() <= 64);
}

fn watch() -> (Watch, Instant) {
    (Watch::default(), Instant::now())
}

const AFTER: Duration = Duration::from_secs(10);

#[test]
fn tells_of_a_command_that_took_long_enough() {
    let (mut watch, start) = watch();
    let late = start + Duration::from_secs(65);
    let told = watch.feed(&[Mark::Started], start, AFTER);
    assert_eq!(told, None);
    let told = watch.feed(&[Mark::Ended(Some(1))], late, AFTER);
    assert_eq!(
        told,
        Some(Finished {
            took: Duration::from_secs(65),
            status: Some(1)
        })
    );
}

#[test]
fn a_short_command_is_not_told() {
    let (mut watch, start) = watch();
    watch.feed(&[Mark::Started], start, AFTER);
    let end = start + Duration::from_secs(9);
    assert_eq!(watch.feed(&[Mark::Ended(Some(0))], end, AFTER), None);
}

#[test]
fn an_end_without_a_start_is_not_told() {
    let (mut watch, start) = watch();
    assert_eq!(
        watch.feed(
            &[Mark::Ended(Some(0))],
            start + Duration::from_secs(99),
            AFTER
        ),
        None
    );
}

#[test]
fn a_start_and_an_end_in_one_batch_took_no_time() {
    let (mut watch, start) = watch();
    assert_eq!(
        watch.feed(&[Mark::Started, Mark::Ended(Some(0))], start, AFTER),
        None
    );
}

#[test]
fn one_end_tells_once() {
    let (mut watch, start) = watch();
    watch.feed(&[Mark::Started], start, AFTER);
    let end = start + Duration::from_secs(30);
    assert!(watch.feed(&[Mark::Ended(None)], end, AFTER).is_some());
    assert_eq!(watch.feed(&[Mark::Ended(None)], end, AFTER), None);
}

#[test]
fn a_new_start_replaces_one_never_ended() {
    let (mut watch, start) = watch();
    watch.feed(&[Mark::Started], start, AFTER);
    let again = start + Duration::from_secs(100);
    watch.feed(&[Mark::Started], again, AFTER);
    let end = again + Duration::from_secs(2);
    assert_eq!(watch.feed(&[Mark::Ended(Some(0))], end, AFTER), None);
}

#[test]
fn says_how_long_and_with_which_status_in_each_language() {
    use sgkterm_core::i18n::Language;
    let said = |language: Language, secs, status| {
        language.command_finished(&Finished {
            took: Duration::from_secs(secs),
            status,
        })
    };
    assert_eq!(
        said(Language::English, 65, Some(0)),
        "Finished after 1 min 5 s"
    );
    assert_eq!(
        said(Language::English, 12, Some(2)),
        "Failed with status 2 after 12 s"
    );
    assert_eq!(
        said(Language::French, 3_700, None),
        "Terminée après 1 h 1 min"
    );
    assert_eq!(
        said(Language::French, 12, Some(2)),
        "Échec, code 2, après 12 s"
    );
    assert_eq!(
        said(Language::Spanish, 90, Some(0)),
        "Terminado tras 1 min 30 s"
    );
}

#[test]
fn a_command_runs_from_its_start_to_its_end() {
    let (mut watch, start) = watch();
    assert!(!watch.running());
    watch.feed(&[Mark::Started], start, AFTER);
    assert!(watch.running());
    watch.feed(&[Mark::Ended(Some(0))], start, AFTER);
    assert!(!watch.running());
}
