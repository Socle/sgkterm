// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard protocol of kitty, at its first level: keys that could not be
//! told apart are, for the programs that ask.

use sgkterm_core::{
    input::{InputMode, Key, KeyPress, Modifiers, encode_key},
    terminal::{Terminal, TerminalEvent, TerminalSize},
    theme::Theme,
};

fn terminal() -> Terminal {
    Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark())
}

fn replies(terminal: &mut Terminal, bytes: &[u8]) -> String {
    terminal
        .advance(bytes)
        .into_iter()
        .filter_map(|event| match event {
            TerminalEvent::Reply(reply) => Some(String::from_utf8(reply).unwrap()),
            _ => None,
        })
        .collect()
}

fn asked(terminal: &Terminal) -> bool {
    terminal.mode().disambiguate_keys
}

#[test]
fn a_program_asks_for_it_and_gives_it_back() {
    let mut terminal = terminal();
    assert!(!asked(&terminal));
    assert_eq!(replies(&mut terminal, b"\x1b[?u"), "\x1b[?0u");
    terminal.advance(b"\x1b[>1u");
    assert!(asked(&terminal));
    assert_eq!(replies(&mut terminal, b"\x1b[?u"), "\x1b[?1u");
    terminal.advance(b"\x1b[<u");
    assert!(!asked(&terminal));
}

#[test]
fn only_what_is_honoured_is_said() {
    let mut terminal = terminal();
    // Every level asked at once, cut between two readings.
    terminal.advance(b"\x1b[>3");
    assert_eq!(replies(&mut terminal, b"1u\x1b[?u"), "\x1b[?1u");
    // Set, added to and taken from, as the protocol allows.
    terminal.advance(b"\x1b[=0u");
    assert!(!asked(&terminal));
    terminal.advance(b"\x1b[=1;2u");
    assert!(asked(&terminal));
    terminal.advance(b"\x1b[=1;3u");
    assert!(!asked(&terminal));
}

#[test]
fn the_reply_comes_before_those_of_what_was_asked_after() {
    let mut terminal = terminal();
    let heard = replies(&mut terminal, b"\x1b[?u\x1b[c");
    assert!(heard.starts_with("\x1b[?0u\x1b[?"), "{heard:?}");
}

#[test]
fn a_full_screen_program_has_its_own() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[?1049h\x1b[>1u");
    assert!(asked(&terminal));
    terminal.advance(b"\x1b[?1049l");
    assert!(!asked(&terminal));
}

#[test]
fn a_reset_or_a_command_ended_forgets_it() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[>1u\x1bc");
    assert!(!asked(&terminal));
    // A program that died without giving it back leaves the shell usable.
    terminal.advance(b"$ x\r\n\x1b]133;C\x07\x1b[>1u\x1b]133;D;130\x07");
    assert!(!asked(&terminal));
}

/// A server asking without end must neither crash nor fill the memory.
#[test]
fn asking_without_end_is_bounded() {
    let mut terminal = terminal();
    terminal.advance(&b"\x1b[>1u".repeat(100_000));
    terminal.advance(b"\x1b[<99999u");
    assert!(!asked(&terminal));
}

fn sent(key: Key, held: &str) -> Option<String> {
    let modifiers = Modifiers {
        shift: held.contains('s'),
        alt: held.contains('a'),
        control: held.contains('c'),
        command: false,
    };
    let mode = InputMode {
        disambiguate_keys: true,
        ..InputMode::default()
    };
    let press = KeyPress { key, modifiers };
    encode_key(press, &mode, true).map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn keys_that_looked_alike_are_told_apart() {
    for (key, held, wanted) in [
        (Key::Escape, "", "\x1b[27u"),
        (Key::Enter, "", "\r"),
        (Key::Enter, "s", "\x1b[13;2u"),
        (Key::Enter, "c", "\x1b[13;5u"),
        (Key::Tab, "", "\t"),
        (Key::Tab, "s", "\x1b[9;2u"),
        (Key::Backspace, "", "\x7f"),
        (Key::Backspace, "c", "\x1b[127;5u"),
        (Key::Character('i'), "c", "\x1b[105;5u"),
        (Key::Character('I'), "cs", "\x1b[105;6u"),
        (Key::Character('a'), "a", "\x1b[97;3u"),
        (Key::Character(' '), "c", "\x1b[32;5u"),
        // Keys that had their own sequence keep it.
        (Key::Up, "", "\x1b[A"),
        (Key::Left, "c", "\x1b[1;5D"),
        (Key::Delete, "", "\x1b[3~"),
        (Key::Function(1), "", "\x1b[P"),
        (Key::Function(3), "", "\x1b[13~"),
        (Key::Function(4), "c", "\x1b[1;5S"),
        // F3 would be taken for a report of the cursor.
        (Key::Function(3), "s", "\x1b[13;2~"),
    ] {
        assert_eq!(sent(key, held).as_deref(), Some(wanted), "{key:?} {held}");
    }
    // Plain text stays the business of the input method.
    assert_eq!(sent(Key::Character('a'), ""), None);
    assert_eq!(sent(Key::Character('a'), "s"), None);
}

/// Ctrl+C, Ctrl+D and Ctrl+Z are what they always were unless asked otherwise.
#[test]
fn without_asking_the_control_keys_are_the_usual_ones() {
    let mut terminal = terminal();
    for (character, wanted) in [('c', 3), ('d', 4), ('z', 26)] {
        let press = KeyPress {
            key: Key::Character(character),
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
        };
        assert_eq!(
            encode_key(press, &terminal.mode(), true),
            Some(vec![wanted])
        );
        terminal.advance(b"\x1b[>1u\x1b[<u");
        assert_eq!(
            encode_key(press, &terminal.mode(), true),
            Some(vec![wanted])
        );
    }
}

/// The arrows of a program in application mode are told apart too.
#[test]
fn asked_the_cursor_keys_have_one_form() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[?1h\x1b[>1u");
    let press = KeyPress {
        key: Key::Up,
        modifiers: Modifiers::default(),
    };
    assert_eq!(
        encode_key(press, &terminal.mode(), true),
        Some(b"\x1b[A".to_vec())
    );
}

#[test]
fn one_terminal_says_nothing_to_another() {
    let (mut first, second) = (terminal(), terminal());
    first.advance(b"\x1b[>1u");
    assert!(asked(&first) && !asked(&second));
}

/// A command that asks, then ends without giving back, leaves what was there
/// before it: not less.
#[test]
fn a_command_ended_restores_what_was_there_before_it() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b[>1u$ x\r\n\x1b]133;C\x07\x1b[>0u\x1b]133;D;1\x07");
    assert!(asked(&terminal));
}

#[test]
fn leaving_a_session_forgets_what_it_asked() {
    for before in [&b"\x1b[>1u"[..], b"\x1b[?1049h\x1b[>1u"] {
        let mut terminal = terminal();
        terminal.advance(before);
        terminal.leave_session();
        assert!(!asked(&terminal));
        terminal.advance(b"\x1b[?1049h");
        assert!(!asked(&terminal));
    }
}

#[test]
fn what_is_ill_formed_changes_nothing() {
    let mut terminal = terminal();
    for sequence in [
        &b"\x1b[>1;;;;;;;;;;;;;;;;;;;;u"[..],
        b"\x1b[>1:2u",
        b"\x1b[>>1u",
        b"\x1b[>1\x18u",
        b"\x1b[>\xff1u",
        b"\x1b[?5u",
        b"\x1b[1u",
        b"\x1b[>1",
    ] {
        terminal.advance(sequence);
        assert!(!asked(&terminal), "{sequence:?}");
    }
    // A number too large is taken as large, and pops everything.
    terminal.advance(b"\x1b[>1u\x1b[<999999999u");
    assert!(!asked(&terminal));
}
