// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Words the user wants coloured in the output of a terminal. Only the display
//! changes: what the program wrote, what is copied and what is searched stay as
//! they were. The words are plain text, not expressions, so that no pattern can
//! make the display slow: the cost is the length of the visible screen times
//! the number of patterns, which is few and bounded.

use serde::Deserialize;

/// The most patterns kept.
pub const MOST: usize = 32;
/// The longest pattern, in characters.
pub const LONGEST: usize = 128;

/// A colour a pattern may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colour {
    /// Red.
    Red,
    /// Green.
    Green,
    /// Yellow.
    Yellow,
    /// Blue.
    Blue,
    /// Magenta.
    Magenta,
    /// Cyan.
    Cyan,
}

impl Colour {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Blue,
        Self::Magenta,
        Self::Cyan,
    ];

    /// Its name in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Green => "green",
            Self::Yellow => "yellow",
            Self::Blue => "blue",
            Self::Magenta => "magenta",
            Self::Cyan => "cyan",
        }
    }

    /// The place of its bright variant among the sixteen colours of a theme.
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Red => 9,
            Self::Green => 10,
            Self::Yellow => 11,
            Self::Blue => 12,
            Self::Magenta => 13,
            Self::Cyan => 14,
        }
    }
}

/// A word and the colour it takes. A word written in lower case is found
/// whatever its case; one with a capital is found as written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    /// The word.
    pub text: String,
    /// Its colour.
    pub colour: Colour,
}

/// Why patterns cannot be used.
pub fn check(patterns: &[Pattern]) -> Result<(), String> {
    if patterns.len() > MOST {
        return Err(format!("at most {MOST} highlighted words"));
    }
    for pattern in patterns {
        let length = pattern.text.chars().count();
        if length == 0 || length > LONGEST || pattern.text.chars().any(char::is_control) {
            return Err(format!(
                "a highlighted word is 1 to {LONGEST} characters, without line breaks or controls"
            ));
        }
    }
    Ok(())
}
