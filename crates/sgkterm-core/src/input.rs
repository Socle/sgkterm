// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the terminal program receives when the user types, pastes or clicks.
//!
//! The sequences are those of xterm, and those of kitty for the programs that
//! ask for keys to be told apart.

/// What the program asked of the keyboard, the clipboard and the mouse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputMode {
    /// Cursor keys send their application sequences.
    pub application_cursor: bool,
    /// Pasted text is announced as such.
    pub bracketed_paste: bool,
    /// Which mouse events are reported.
    pub mouse: MouseTracking,
    /// Mouse reports use the SGR form, without a limit of position.
    pub sgr_mouse: bool,
    /// A full screen program is running.
    pub alternate_screen: bool,
    /// The wheel moves the cursor on the alternate screen.
    pub alternate_scroll: bool,
    /// The program is told when the terminal gains or loses the focus.
    pub focus_reporting: bool,
    /// Keys that could be taken for others are told apart, as kitty does.
    pub disambiguate_keys: bool,
}

/// Mouse events a program wants.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseTracking {
    /// None: the mouse selects text.
    #[default]
    Off,
    /// Buttons and wheel.
    Click,
    /// Also movements while a button is held.
    Drag,
    /// Every movement.
    Motion,
}

/// Modifier keys held down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Alt, or Option.
    pub alt: bool,
    /// Control.
    pub control: bool,
    /// Command, which belongs to the application.
    pub command: bool,
}

/// A key of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Return.
    Enter,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Escape.
    Escape,
    /// Forward delete.
    Delete,
    /// Insert.
    Insert,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// A function key, numbered from 1.
    Function(u8),
    /// A key that types a character.
    Character(char),
}

/// A key pressed with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// The key.
    pub key: Key,
    /// The modifiers.
    pub modifiers: Modifiers,
}

const ESCAPE: u8 = 0x1b;

/// The bytes a key sends, or `None` when it sends nothing by itself: typed text
/// comes from the input method, and Command belongs to the application.
pub fn encode_key(press: KeyPress, mode: &InputMode, option_as_meta: bool) -> Option<Vec<u8>> {
    let KeyPress { key, modifiers } = press;
    if modifiers.command {
        return None;
    }
    let meta = |bytes: &[u8]| {
        let mut sent = Vec::with_capacity(bytes.len() + 1);
        if modifiers.alt {
            sent.push(ESCAPE);
        }
        sent.extend_from_slice(bytes);
        sent
    };
    // Number of the modifiers in a sequence, absent when there is none.
    let code = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    let code = (code > 1).then_some(code);

    // `CSI letter`, `SS3 letter` or `CSI 1 ; code letter`.
    let letter = |letter: char, application: bool| match code {
        Some(code) => format!("\x1b[1;{code}{letter}").into_bytes(),
        None if application => format!("\x1bO{letter}").into_bytes(),
        None => format!("\x1b[{letter}").into_bytes(),
    };
    // `CSI number ~` or `CSI number ; code ~`.
    let tilde = |number: u8| match code {
        Some(code) => format!("\x1b[{number};{code}~").into_bytes(),
        None => format!("\x1b[{number}~").into_bytes(),
    };
    // Told apart, the cursor keys have one form, whatever the program set.
    let cursor = mode.application_cursor && !mode.disambiguate_keys;
    if mode.disambiguate_keys
        && let Some(sent) = distinct(key, modifiers, code, option_as_meta)
    {
        return Some(sent);
    }

    Some(match key {
        Key::Enter => meta(b"\r"),
        Key::Tab if modifiers.shift => b"\x1b[Z".to_vec(),
        Key::Tab => meta(b"\t"),
        Key::Backspace if modifiers.control => meta(b"\x08"),
        Key::Backspace => meta(b"\x7f"),
        Key::Escape => meta(b"\x1b"),
        Key::Up => letter('A', cursor),
        Key::Down => letter('B', cursor),
        Key::Right => letter('C', cursor),
        Key::Left => letter('D', cursor),
        Key::Home => letter('H', cursor),
        Key::End => letter('F', cursor),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Function(number @ 1..=4) => letter(char::from(b'P' + number - 1), true),
        Key::Function(number @ 5..=12) => {
            const NUMBERS: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            tilde(NUMBERS[usize::from(number - 5)])
        }
        Key::Function(_) => return None,
        Key::Character(character) if modifiers.control => meta(&[control(character)?]),
        Key::Character(character) if modifiers.alt && option_as_meta => {
            let character = if modifiers.shift {
                character.to_ascii_uppercase()
            } else {
                character
            };
            meta(character.encode_utf8(&mut [0; 4]).as_bytes())
        }
        Key::Character(_) => return None,
    })
}

/// What a key sends once told apart from the others, for those whose usual
/// bytes could be taken for another: `CSI code ; modifiers u`.
fn distinct(
    key: Key,
    modifiers: Modifiers,
    code: Option<u8>,
    option_as_meta: bool,
) -> Option<Vec<u8>> {
    let numbered = |number: u32| match code {
        Some(code) => format!("\x1b[{number};{code}u").into_bytes(),
        None => format!("\x1b[{number}u").into_bytes(),
    };
    Some(match key {
        Key::Escape => numbered(27),
        // Unmodified, these three stay what a shell understands.
        Key::Enter if code.is_some() => numbered(13),
        Key::Tab if code.is_some() => numbered(9),
        Key::Backspace if code.is_some() => numbered(127),
        // The four first lose their old form; F3 would be taken for a report
        // of the cursor.
        Key::Function(number @ (1 | 2 | 4)) if code.is_none() => {
            vec![0x1b, b'[', b'P' + number - 1]
        }
        Key::Function(3) => match code {
            Some(code) => format!("\x1b[13;{code}~").into_bytes(),
            None => b"\x1b[13~".to_vec(),
        },
        Key::Character(character) if modifiers.control || (modifiers.alt && option_as_meta) => {
            numbered(character.to_lowercase().next()?.into())
        }
        _ => return None,
    })
}

/// The control character typed with a key.
fn control(character: char) -> Option<u8> {
    Some(match character {
        'a'..='z' | 'A'..='Z' => character.to_ascii_uppercase() as u8 - b'@',
        ' ' | '@' | '2' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' => 30,
        '_' | '/' | '7' => 31,
        '?' | '8' => 127,
        _ => return None,
    })
}

/// The bytes of a paste. A bracketed paste loses its escape characters, so that
/// its content cannot close the bracket and run as typed commands.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let safe = text.replace('\x1b', "");
        format!("\x1b[200~{safe}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// What tells the program that the terminal gained or lost the focus.
pub fn encode_focus(focused: bool, mode: &InputMode) -> Option<&'static [u8]> {
    mode.focus_reporting
        .then_some(if focused { b"\x1b[I" } else { b"\x1b[O" })
}

/// What happened to the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    /// A button went down, or the wheel turned.
    Press,
    /// A button went up.
    Release,
    /// The pointer moved to another cell.
    Move,
}

/// A button of the mouse, or a direction of its wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// Main button.
    Left,
    /// Middle button.
    Middle,
    /// Secondary button.
    Right,
    /// No button held.
    None,
    /// Wheel away from the user.
    WheelUp,
    /// Wheel towards the user.
    WheelDown,
}

/// A mouse event on a cell of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseEvent {
    /// What happened.
    pub action: MouseAction,
    /// With which button.
    pub button: MouseButton,
    /// Column, from 0.
    pub column: u16,
    /// Row, from 0.
    pub row: u16,
    /// The modifiers.
    pub modifiers: Modifiers,
}

/// The report of a mouse event, or `None` when the program does not want it or
/// its position cannot be written.
pub fn encode_mouse(event: MouseEvent, mode: &InputMode) -> Option<Vec<u8>> {
    let moved = event.action == MouseAction::Move;
    let wanted = match mode.mouse {
        MouseTracking::Off => false,
        MouseTracking::Click => !moved,
        MouseTracking::Drag => !moved || event.button != MouseButton::None,
        MouseTracking::Motion => true,
    };
    if !wanted {
        return None;
    }
    let button: u8 = match event.button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    let modifiers = event.modifiers;
    let extra = 4 * u8::from(modifiers.shift)
        + 8 * u8::from(modifiers.alt)
        + 16 * u8::from(modifiers.control)
        + 32 * u8::from(moved);
    let release = event.action == MouseAction::Release;
    if mode.sgr_mouse {
        let end = if release { 'm' } else { 'M' };
        let (column, row) = (u32::from(event.column) + 1, u32::from(event.row) + 1);
        Some(format!("\x1b[<{};{column};{row}{end}", button + extra).into_bytes())
    } else {
        // This form cannot tell which button was released.
        let button = if release { 3 } else { button };
        let byte = |value: u16| u8::try_from(value.checked_add(33)?).ok();
        Some(vec![
            ESCAPE,
            b'[',
            b'M',
            32 + button + extra,
            byte(event.column)?,
            byte(event.row)?,
        ])
    }
}

/// The cursor keys a turn of the wheel types in a full screen program that does
/// not follow the mouse. Positive lines go up.
pub fn encode_wheel_as_keys(lines: i32, mode: &InputMode) -> Option<Vec<u8>> {
    if !(mode.alternate_screen && mode.alternate_scroll && mode.mouse == MouseTracking::Off) {
        return None;
    }
    let key = KeyPress {
        key: if lines > 0 { Key::Up } else { Key::Down },
        modifiers: Modifiers::default(),
    };
    let one = encode_key(key, mode, false)?;
    Some(one.repeat(lines.unsigned_abs() as usize))
}
