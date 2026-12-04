// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What keys, pastes and the mouse send.

use sgkterm_core::input::{
    InputMode, Key, KeyPress, Modifiers, MouseAction, MouseButton, MouseEvent, MouseTracking,
    encode_key, encode_mouse, encode_paste, encode_wheel_as_keys,
};

const NONE: Modifiers = Modifiers {
    shift: false,
    alt: false,
    control: false,
    command: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};
const ALT: Modifiers = Modifiers { alt: true, ..NONE };
const CONTROL: Modifiers = Modifiers {
    control: true,
    ..NONE
};
const COMMAND: Modifiers = Modifiers {
    command: true,
    ..NONE
};

fn press(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    encode_key(KeyPress { key, modifiers }, &InputMode::default(), false)
}

fn sent(key: Key, modifiers: Modifiers) -> Vec<u8> {
    press(key, modifiers).expect("a key sent to the program")
}

#[test]
fn editing_keys() {
    assert_eq!(sent(Key::Enter, NONE), b"\r");
    assert_eq!(sent(Key::Enter, ALT), b"\x1b\r");
    assert_eq!(sent(Key::Tab, NONE), b"\t");
    assert_eq!(sent(Key::Tab, SHIFT), b"\x1b[Z");
    assert_eq!(sent(Key::Backspace, NONE), b"\x7f");
    assert_eq!(sent(Key::Backspace, CONTROL), b"\x08");
    assert_eq!(sent(Key::Backspace, ALT), b"\x1b\x7f");
    assert_eq!(sent(Key::Escape, NONE), b"\x1b");
}

#[test]
fn cursor_keys_follow_the_cursor_mode() {
    assert_eq!(sent(Key::Up, NONE), b"\x1b[A");
    assert_eq!(sent(Key::Home, NONE), b"\x1b[H");
    let application = InputMode {
        application_cursor: true,
        ..InputMode::default()
    };
    let up = KeyPress {
        key: Key::Up,
        modifiers: NONE,
    };
    assert_eq!(encode_key(up, &application, false).unwrap(), b"\x1bOA");
}

#[test]
fn modified_cursor_keys_carry_the_modifiers() {
    assert_eq!(sent(Key::Left, CONTROL), b"\x1b[1;5D");
    assert_eq!(sent(Key::Right, ALT), b"\x1b[1;3C");
    assert_eq!(sent(Key::Down, SHIFT), b"\x1b[1;2B");
    assert_eq!(sent(Key::End, SHIFT), b"\x1b[1;2F");
}

#[test]
fn paging_and_function_keys() {
    assert_eq!(sent(Key::Insert, NONE), b"\x1b[2~");
    assert_eq!(sent(Key::Delete, NONE), b"\x1b[3~");
    assert_eq!(sent(Key::PageUp, NONE), b"\x1b[5~");
    assert_eq!(sent(Key::PageDown, CONTROL), b"\x1b[6;5~");
    assert_eq!(sent(Key::Function(1), NONE), b"\x1bOP");
    assert_eq!(sent(Key::Function(4), SHIFT), b"\x1b[1;2S");
    assert_eq!(sent(Key::Function(5), NONE), b"\x1b[15~");
    assert_eq!(sent(Key::Function(12), NONE), b"\x1b[24~");
    assert_eq!(press(Key::Function(30), NONE), None);
}

#[test]
fn control_characters() {
    assert_eq!(sent(Key::Character('c'), CONTROL), [3]);
    assert_eq!(sent(Key::Character('Z'), CONTROL), [26]);
    assert_eq!(sent(Key::Character(' '), CONTROL), [0]);
    assert_eq!(sent(Key::Character('['), CONTROL), [27]);
    assert_eq!(sent(Key::Character('\\'), CONTROL), [28]);
    assert_eq!(sent(Key::Character(']'), CONTROL), [29]);
    assert_eq!(sent(Key::Character('6'), CONTROL), [30]);
    assert_eq!(sent(Key::Character('/'), CONTROL), [31]);
    let both = Modifiers {
        alt: true,
        ..CONTROL
    };
    assert_eq!(sent(Key::Character('b'), both), [0x1b, 2]);
    assert_eq!(press(Key::Character('é'), CONTROL), None);
}

#[test]
fn typed_text_is_left_to_the_input_method() {
    assert_eq!(press(Key::Character('a'), NONE), None);
    assert_eq!(press(Key::Character('A'), SHIFT), None);
    // On many layouts, Option types brackets and braces.
    assert_eq!(press(Key::Character('{'), ALT), None);
}

#[test]
fn option_may_act_as_meta() {
    let key = KeyPress {
        key: Key::Character('f'),
        modifiers: ALT,
    };
    assert_eq!(
        encode_key(key, &InputMode::default(), true).unwrap(),
        b"\x1bf"
    );
}

#[test]
fn alt_with_shift_sends_the_capital() {
    let key = KeyPress {
        key: Key::Character('f'),
        modifiers: Modifiers { shift: true, ..ALT },
    };
    assert_eq!(
        encode_key(key, &InputMode::default(), true).unwrap(),
        b"\x1bF"
    );
}

#[test]
fn command_belongs_to_the_application() {
    assert_eq!(press(Key::Character('c'), COMMAND), None);
    assert_eq!(press(Key::Enter, COMMAND), None);
}

#[test]
fn pasted_lines_are_typed_as_enter() {
    assert_eq!(encode_paste("a\r\nb\nc", false), b"a\rb\rc");
}

#[test]
fn a_bracketed_paste_cannot_end_itself() {
    assert_eq!(
        encode_paste("ls\x1b[201~\nrm", true),
        b"\x1b[200~ls[201~\nrm\x1b[201~"
    );
}

fn mouse(tracking: MouseTracking, sgr: bool) -> InputMode {
    InputMode {
        mouse: tracking,
        sgr_mouse: sgr,
        ..InputMode::default()
    }
}

fn click(action: MouseAction) -> MouseEvent {
    MouseEvent {
        action,
        button: MouseButton::Left,
        column: 4,
        row: 2,
        modifiers: NONE,
    }
}

#[test]
fn the_mouse_is_silent_unless_the_program_asks() {
    let event = click(MouseAction::Press);
    assert_eq!(encode_mouse(event, &InputMode::default()), None);
}

#[test]
fn sgr_mouse_reports() {
    let mode = mouse(MouseTracking::Click, true);
    let report = |action| encode_mouse(click(action), &mode);
    assert_eq!(report(MouseAction::Press).unwrap(), b"\x1b[<0;5;3M");
    assert_eq!(report(MouseAction::Release).unwrap(), b"\x1b[<0;5;3m");
    assert_eq!(report(MouseAction::Move), None);
    let wheel = MouseEvent {
        button: MouseButton::WheelDown,
        modifiers: CONTROL,
        ..click(MouseAction::Press)
    };
    assert_eq!(encode_mouse(wheel, &mode).unwrap(), b"\x1b[<81;5;3M");
}

#[test]
fn drags_and_motion_depend_on_the_tracking() {
    let moved = click(MouseAction::Move);
    let hovered = MouseEvent {
        button: MouseButton::None,
        ..moved
    };
    let drag = mouse(MouseTracking::Drag, true);
    assert_eq!(encode_mouse(moved, &drag).unwrap(), b"\x1b[<32;5;3M");
    assert_eq!(encode_mouse(hovered, &drag), None);
    let motion = mouse(MouseTracking::Motion, true);
    assert_eq!(encode_mouse(hovered, &motion).unwrap(), b"\x1b[<35;5;3M");
}

#[test]
fn legacy_mouse_reports_stop_at_their_limit() {
    let mode = mouse(MouseTracking::Click, false);
    assert_eq!(
        encode_mouse(click(MouseAction::Press), &mode).unwrap(),
        [0x1b, b'[', b'M', 32, 37, 35]
    );
    assert_eq!(
        encode_mouse(click(MouseAction::Release), &mode).unwrap(),
        [0x1b, b'[', b'M', 35, 37, 35]
    );
    let far = MouseEvent {
        column: 300,
        ..click(MouseAction::Press)
    };
    assert_eq!(encode_mouse(far, &mode), None);
}

#[test]
fn the_wheel_moves_the_cursor_of_a_full_screen_program() {
    let full_screen = InputMode {
        alternate_screen: true,
        alternate_scroll: true,
        ..InputMode::default()
    };
    assert_eq!(
        encode_wheel_as_keys(2, &full_screen).unwrap(),
        b"\x1b[A\x1b[A"
    );
    assert_eq!(encode_wheel_as_keys(-1, &full_screen).unwrap(), b"\x1b[B");
    assert_eq!(encode_wheel_as_keys(1, &InputMode::default()), None);
}

#[test]
fn the_focus_is_reported_on_request() {
    use sgkterm_core::input::encode_focus;
    let reporting = InputMode {
        focus_reporting: true,
        ..InputMode::default()
    };
    assert_eq!(encode_focus(true, &reporting), Some(b"\x1b[I".as_slice()));
    assert_eq!(encode_focus(false, &reporting), Some(b"\x1b[O".as_slice()));
    assert_eq!(encode_focus(true, &InputMode::default()), None);
}
