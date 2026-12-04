// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Translation of GPUI key presses into the keys of the core.

use gpui::Keystroke;
use sgkterm_core::{
    input::{Key, KeyPress, Modifiers},
    shortcuts::System,
    text_edit::{Edit, Held, edit_of},
};

/// The modifiers of a GPUI event.
pub fn modifiers(modifiers: gpui::Modifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        control: modifiers.control,
        command: modifiers.platform,
    }
}

/// What a key does to a text field, by the habits of the system.
pub fn field_edit(keystroke: &Keystroke) -> Option<Edit> {
    let modifiers = keystroke.modifiers;
    let held = Held {
        command: modifiers.platform,
        control: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
    };
    edit_of(System::here(), &keystroke.key, held)
}

/// The key press of a keystroke, unless the core has no such key.
pub fn key_press(keystroke: &Keystroke) -> Option<KeyPress> {
    let name = keystroke.key.as_str();
    let key = match name {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Character(' '),
        _ => {
            let mut characters = name.chars();
            match (characters.next()?, characters.as_str()) {
                (character, "") => Key::Character(character),
                ('f', number) => Key::Function(number.parse().ok()?),
                _ => return None,
            }
        }
    };
    Some(KeyPress {
        key,
        modifiers: modifiers(keystroke.modifiers),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &'static str) -> Option<Key> {
        key_press(&Keystroke::parse(text).unwrap()).map(|press| press.key)
    }

    #[test]
    fn names_become_keys() {
        assert_eq!(key("enter"), Some(Key::Enter));
        assert_eq!(key("pagedown"), Some(Key::PageDown));
        assert_eq!(key("space"), Some(Key::Character(' ')));
        assert_eq!(key("f"), Some(Key::Character('f')));
        assert_eq!(key("f11"), Some(Key::Function(11)));
        assert_eq!(key("capslock"), None);
    }

    #[test]
    fn the_platform_key_is_command() {
        let press = key_press(&Keystroke::parse("cmd-ctrl-c").unwrap()).unwrap();
        assert!(press.modifiers.command && press.modifiers.control);
    }
}
