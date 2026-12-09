// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Colours of the terminal, light and dark, readable against their background.

use crate::dialog::TagOrigin;
use crate::highlight::Token;
use crate::inventory::AlertColour;

/// A colour in red, green and blue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// A colour from its three components.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// A colour written `0xRRGGBB`.
    pub const fn hex(value: u32) -> Self {
        let [_, r, g, b] = value.to_be_bytes();
        Self { r, g, b }
    }

    /// The colour written `0xRRGGBB`.
    pub fn value(self) -> u32 {
        u32::from_be_bytes([0, self.r, self.g, self.b])
    }

    /// Contrast ratio with another colour, from 1 to 21, as the Web Content
    /// Accessibility Guidelines define it.
    pub fn contrast(self, other: Self) -> f64 {
        let luminance = |colour: Self| {
            let channel = |value: u8| {
                let value = f64::from(value) / 255.0;
                if value <= 0.040_45 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(colour.r) + 0.7152 * channel(colour.g) + 0.0722 * channel(colour.b)
        };
        let (a, b) = (luminance(self), luminance(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// This colour moved `percent` of the way towards another.
    fn mixed(self, other: Self, percent: u16) -> Self {
        let mix = |a: u8, b: u8| {
            let sum = u16::from(a) * (100 - percent) + u16::from(b) * percent;
            (sum / 100) as u8
        };
        Self::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
        )
    }

    /// Two thirds of this colour and one third of another.
    pub(crate) fn faded_towards(self, other: Self) -> Self {
        let mix = |a: u8, b: u8| ((u16::from(a) * 2 + u16::from(b)) / 3) as u8;
        Self::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
        )
    }
}

/// The colours a warning is drawn with, its background then its text, readable
/// and visible on light themes as on dark ones; none for no warning.
pub const fn alert_colours(colour: AlertColour) -> Option<(Rgb, Rgb)> {
    let background = match colour {
        AlertColour::Off => return None,
        AlertColour::Red => 0x00e0_524a,
        AlertColour::Orange => 0x00c9_6a00,
        AlertColour::Yellow => 0x009a_8200,
        AlertColour::Green => 0x002f_9447,
        AlertColour::Blue => 0x003f_87e0,
        AlertColour::Violet => 0x00a8_74d6,
    };
    Some((Rgb::hex(background), Rgb::hex(0)))
}

/// The colour of a tag by where it comes from, readable on light themes as on
/// dark ones; none for a group of the directory, which stays grey.
pub const fn tag_colour(origin: TagOrigin) -> Option<Rgb> {
    match origin {
        TagOrigin::Server => Some(Rgb::hex(0x003f_87e0)),
        TagOrigin::Folder => Some(Rgb::hex(0x00a8_74d6)),
        TagOrigin::Rule => Some(Rgb::hex(0x002f_9447)),
        TagOrigin::Group => None,
    }
}

/// The colours of a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Whether the background is dark.
    pub is_dark: bool,
    /// Text without a colour of its own.
    pub foreground: Rgb,
    /// Background of the terminal.
    pub background: Rgb,
    /// The cursor.
    pub cursor: Rgb,
    /// Background of selected text.
    pub selection: Rgb,
    /// Background of what surrounds the terminal, such as the tab bar.
    pub chrome: Rgb,
    /// The eight ANSI colours, then their bright variants.
    pub ansi: [Rgb; 16],
    /// How much of the background of the terminals is shown, in percent: less
    /// lets what is behind the window be seen.
    pub opacity: u8,
}

/// The least opacity of a theme, in percent: below, text could not be read.
pub const LEAST_OPACITY: u8 = 10;

pub(crate) const fn palette(values: [u32; 16]) -> [Rgb; 16] {
    let mut colours = [Rgb::hex(0); 16];
    let mut index = 0;
    while index < 16 {
        colours[index] = Rgb::hex(values[index]);
        index += 1;
    }
    colours
}

impl Theme {
    /// A theme from the colours of a terminal, completing those left unsaid.
    pub(crate) fn derived(
        background: Rgb,
        foreground: Rgb,
        ansi: [Rgb; 16],
        cursor: Option<Rgb>,
        selection: Option<Rgb>,
    ) -> Self {
        let white = Rgb::hex(0x00ff_ffff);
        Self {
            is_dark: background.contrast(white) > background.contrast(Rgb::hex(0)),
            foreground,
            background,
            cursor: cursor.unwrap_or(foreground),
            selection: selection.unwrap_or_else(|| background.mixed(foreground, 25)),
            chrome: background.mixed(foreground, 12),
            ansi,
            opacity: 100,
        }
    }

    /// The outline of what surrounds the terminals: quiet, and of no accent.
    pub fn border(self) -> Rgb {
        self.background.mixed(self.foreground, 22)
    }

    /// The outline of what has the keyboard: as quiet in hue, and seen.
    pub fn focus_ring(self) -> Rgb {
        self.background.mixed(self.foreground, 55)
    }

    /// The background and text of a banner that no warning colour can be taken
    /// for: the theme, reversed.
    pub fn banner(self) -> (Rgb, Rgb) {
        (self.foreground, self.background)
    }

    /// The colour of what is chosen or switched on: a teal of the logo.
    pub fn accent(self) -> Rgb {
        let teal = if self.is_dark {
            0x0036_d4bc
        } else {
            0x0004_7781
        };
        self.seen_on_chrome(Rgb::hex(teal))
    }

    /// The colour of a part of a command, read on the bar and on cards.
    pub fn syntax(self, token: Token) -> Rgb {
        let colour = match token {
            Token::Plain => self.foreground,
            Token::Command => self.ansi[4],
            Token::Option => self.ansi[3],
            Token::Text => self.ansi[2],
            Token::Variable => self.ansi[5],
            Token::Comment => self.muted(),
        };
        (0..=10)
            .map(|step| colour.mixed(self.foreground, step * 10))
            .find(|moved| moved.contrast(self.chrome) >= 4.5)
            .unwrap_or(self.foreground)
    }

    /// Text of less weight on the bar, as faded as it can be and still read.
    pub fn muted(self) -> Rgb {
        [35, 30, 25, 20, 15, 10, 5]
            .into_iter()
            .map(|percent| self.foreground.mixed(self.chrome, percent))
            .find(|faded| faded.contrast(self.chrome) >= 4.5)
            .unwrap_or(self.foreground)
    }

    /// A shape of the bar in `colour`, moved towards the text when it would not
    /// be seen there; black or white when even the text would not.
    fn seen_on_chrome(self, colour: Rgb) -> Rgb {
        // What is not text needs a contrast of three to one.
        let seen = |candidate: &Rgb| candidate.contrast(self.chrome) >= 3.0;
        (0..=10)
            .map(|step| colour.mixed(self.foreground, step * 10))
            .find(seen)
            .unwrap_or_else(|| {
                let (white, black) = (Rgb::hex(0x00ff_ffff), Rgb::hex(0));
                if self.chrome.contrast(white) > self.chrome.contrast(black) {
                    white
                } else {
                    black
                }
            })
    }

    /// Whether its text can be read comfortably.
    pub fn is_legible(&self) -> bool {
        self.foreground.contrast(self.background) >= 4.5
    }

    /// The colours of the dialogs and the tab bar: this theme, or the default of
    /// the same darkness when its text would be hard to read.
    pub fn interface(self) -> Self {
        if self.is_legible() {
            self
        } else if self.is_dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Light text on a dark background.
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            foreground: Rgb::hex(0x00e6_e6e6),
            background: Rgb::hex(0x001b_1d23),
            cursor: Rgb::hex(0x00e6_e6e6),
            selection: Rgb::hex(0x0033_467c),
            chrome: Rgb::hex(0x002c_3039),
            opacity: 100,
            ansi: palette([
                0x003b_3f4a,
                0x00ff_7b72,
                0x007e_e787,
                0x00e3_b341,
                0x0079_c0ff,
                0x00d2_a8ff,
                0x0056_d4dd,
                0x00c9_d1d9,
                0x008b_949e,
                0x00ff_a198,
                0x00a5_f0ab,
                0x00f2_cc60,
                0x00a5_d6ff,
                0x00e2_c5ff,
                0x0076_e3ea,
                0x00ff_ffff,
            ]),
        }
    }

    /// Dark text on a light background.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            foreground: Rgb::hex(0x001f_2328),
            background: Rgb::hex(0x00ff_ffff),
            cursor: Rgb::hex(0x001f_2328),
            selection: Rgb::hex(0x00ad_d6ff),
            chrome: Rgb::hex(0x00e4_e7eb),
            opacity: 100,
            ansi: palette([
                0x0024_292f,
                0x00b3_1d28,
                0x0011_6329,
                0x007d_4e00,
                0x0005_50ae,
                0x006f_42c1,
                0x000a_6373,
                0x0057_606a,
                0x004b_535d,
                0x008e_1519,
                0x000f_5323,
                0x0063_3c00,
                0x0009_69da,
                0x0082_50df,
                0x0014_636b,
                0x00d0_d7de,
            ]),
        }
    }

    /// A colour of the 256-colour table: the sixteen of the theme, a cube of
    /// 216 colours, then 24 greys.
    pub(crate) fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..16 => self.ansi[usize::from(index)],
            16..232 => {
                let step = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                let offset = index - 16;
                Rgb::new(step(offset / 36), step(offset / 6 % 6), step(offset % 6))
            }
            232.. => {
                let level = 8 + (index - 232) * 10;
                Rgb::new(level, level, level)
            }
        }
    }
}
