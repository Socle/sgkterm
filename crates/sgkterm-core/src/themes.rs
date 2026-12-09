// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The themes the user chooses among: those SGKterm ships, and those imported
//! from `.itermcolors` files.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use plist::{Dictionary, Value};
use serde::{Deserialize, Serialize};

use crate::{
    ssh::printable,
    theme::{LEAST_OPACITY, Rgb, Theme, palette},
};

/// A theme file is a few kilobytes: anything far larger is something else.
const LARGEST: u64 = 256 * 1024;
const EXTENSION: &str = "itermcolors";
/// What a theme of SGKterm adds to the colours of a terminal: the bar around it.
const CHROME: &str = "SGKterm Chrome Color";
/// How much of the background is shown, from 0 to 1.
const OPACITY: &str = "SGKterm Opacity";
/// Longest name of an imported theme, in characters.
const LONGEST_NAME: usize = 80;
const DEFAULT_LIGHT: &str = "SGKterm Light";
const DEFAULT_DARK: &str = "SGKterm Dark";

/// A theme and the name the user knows it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedTheme {
    /// Its name, unique among the themes.
    pub name: String,
    /// Its colours.
    pub theme: Theme,
    /// Whether the user imported it.
    pub imported: bool,
}

/// Why a file is not a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeError {
    /// The file cannot be read or kept.
    Unreadable(String),
    /// The file is too large to be a theme.
    TooLarge,
    /// The file is not a property list of colours.
    Malformed,
    /// A colour every theme needs is absent.
    Missing(String),
    /// The name cannot be that of a theme: empty, too long, or not fit for a file.
    BadName,
    /// Another theme already bears the name.
    Taken(String),
    /// A colour is not written as hexadecimal, such as `#1a2b3c`.
    BadColour(String),
    /// The opacity is not a percentage within bounds.
    BadOpacity,
    /// The theme to change is not there.
    NoSuchTheme,
}

/// The themes SGKterm ships. Their contrast is tested.
pub fn builtin() -> Vec<NamedTheme> {
    let midnight = Theme {
        is_dark: true,
        foreground: Rgb::hex(0x00e8_eaf0),
        background: Rgb::hex(0x000b_0e14),
        cursor: Rgb::hex(0x00ff_cc66),
        selection: Rgb::hex(0x0026_4f78),
        chrome: Rgb::hex(0x001f_2430),
        opacity: 100,
        ansi: palette([
            0x003a_3f4b,
            0x00ff_8080,
            0x008b_d96f,
            0x00ff_d166,
            0x0082_aaff,
            0x00d5_a6ff,
            0x0066_d9e8,
            0x00cf_d3dc,
            0x009a_a1ad,
            0x00ff_a3a3,
            0x00b0_eb98,
            0x00ff_e099,
            0x00ad_c8ff,
            0x00e6_c8ff,
            0x0099_e9f2,
            0x00ff_ffff,
        ]),
    };
    let black = Theme {
        is_dark: true,
        foreground: Rgb::hex(0x00ff_ffff),
        background: Rgb::hex(0x0000_0000),
        cursor: Rgb::hex(0x00ff_ff00),
        selection: Rgb::hex(0x0000_44aa),
        chrome: Rgb::hex(0x0026_2626),
        opacity: 100,
        ansi: palette([
            0x0040_4040,
            0x00ff_6b6b,
            0x005f_ff5f,
            0x00ff_ff5f,
            0x006c_b6ff,
            0x00ff_87ff,
            0x005f_ffff,
            0x00e0_e0e0,
            0x00a0_a0a0,
            0x00ff_9b9b,
            0x00a6_ffa6,
            0x00ff_ffaf,
            0x00a8_d4ff,
            0x00ff_bfff,
            0x00af_ffff,
            0x00ff_ffff,
        ]),
    };
    let paper = Theme {
        is_dark: false,
        foreground: Rgb::hex(0x002b_2620),
        background: Rgb::hex(0x00fb_f7ef),
        cursor: Rgb::hex(0x002b_2620),
        selection: Rgb::hex(0x00e8_d3a8),
        chrome: Rgb::hex(0x00e6_ded0),
        opacity: 100,
        ansi: palette([
            0x002b_2620,
            0x009f_1d20,
            0x002f_5e1e,
            0x007a_4a00,
            0x001d_4f91,
            0x006b_2f8a,
            0x000f_5c63,
            0x005c_554b,
            0x0055_504a,
            0x007f_1215,
            0x0023_4a15,
            0x005e_3900,
            0x0024_609f,
            0x007e_3fa0,
            0x0014_6a72,
            0x00d9_d2c5,
        ]),
    };
    let white = Theme {
        is_dark: false,
        foreground: Rgb::hex(0x0000_0000),
        background: Rgb::hex(0x00ff_ffff),
        cursor: Rgb::hex(0x0000_0000),
        selection: Rgb::hex(0x00b3_d4ff),
        chrome: Rgb::hex(0x00dd_dddd),
        opacity: 100,
        ansi: palette([
            0x0000_0000,
            0x008b_0000,
            0x0000_5200,
            0x005c_4000,
            0x0000_308f,
            0x005b_0a7a,
            0x0000_4f57,
            0x0040_4040,
            0x0030_3030,
            0x00a3_0000,
            0x0000_6100,
            0x006e_4d00,
            0x0000_43b3,
            0x0070_148f,
            0x0000_626b,
            0x00cc_cccc,
        ]),
    };
    [
        (DEFAULT_DARK, Theme::dark()),
        ("SGKterm Midnight", midnight),
        ("SGKterm Black", black),
        (DEFAULT_LIGHT, Theme::light()),
        ("SGKterm Paper", paper),
        ("SGKterm White", white),
    ]
    .into_iter()
    .map(|(name, theme)| NamedTheme {
        name: name.to_owned(),
        theme,
        imported: false,
    })
    .collect()
}

/// Reads the colours of an `.itermcolors` file. A file holding a dark and a
/// light variant gives the dark one.
pub fn parse_itermcolors(content: &[u8]) -> Result<Theme, ThemeError> {
    if content.len() as u64 > LARGEST {
        return Err(ThemeError::TooLarge);
    }
    let value: Value = plist::from_bytes(content).map_err(|_| ThemeError::Malformed)?;
    let colours = value.as_dictionary().ok_or(ThemeError::Malformed)?;
    let background = "Background Color";
    let suffix = [" (Dark)"]
        .into_iter()
        .find(|suffix| {
            !colours.contains_key(background)
                && colours.contains_key(&format!("{background}{suffix}"))
        })
        .unwrap_or_default();
    let optional = |name: &str| colour(colours, &format!("{name}{suffix}"));
    let required = |name: &str| optional(name).ok_or_else(|| ThemeError::Missing(name.to_owned()));

    let mut ansi = [Rgb::default(); 16];
    for (index, entry) in ansi.iter_mut().enumerate() {
        *entry = required(&format!("Ansi {index} Color"))?;
    }
    let mut theme = Theme::derived(
        required(background)?,
        required("Foreground Color")?,
        ansi,
        optional("Cursor Color"),
        optional("Selection Color"),
    );
    // The bar around the terminals, when a file of SGKterm says it.
    if let Some(chrome) = optional(CHROME) {
        theme.chrome = chrome;
    }
    // Between 0 and 1 in the file, in percent here, and never out of bounds.
    let opacity = match colours.get(OPACITY) {
        Some(Value::Real(value)) => Some(*value),
        Some(Value::Integer(value)) => value.as_signed().map(|value| value as f64),
        _ => None,
    };
    if let Some(opacity) = opacity.filter(|value| value.is_finite()) {
        // Rounding to a percent is the intent.
        theme.opacity =
            ((opacity * 100.0).round() as i64).clamp(i64::from(LEAST_OPACITY), 100) as u8;
    }
    Ok(theme)
}

/// A colour typed as hexadecimal, `#rrggbb` or `#rgb`, the `#` being optional.
pub fn parse_hex(text: &str) -> Option<Rgb> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(Rgb::hex(value)),
        3 => {
            let nibble = |shift: u32| ((value >> shift) & 0xf) * 0x11;
            Some(Rgb::hex(nibble(8) << 16 | nibble(4) << 8 | nibble(0)))
        }
        _ => None,
    }
}

/// A colour as hue (0 to 360), saturation and value (0 to 1), which is how it is
/// chosen on a square and a slider.
pub fn rgb_to_hsv(colour: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(colour.r) / 255.0,
        f64::from(colour.g) / 255.0,
        f64::from(colour.b) / 255.0,
    );
    let top = r.max(g).max(b);
    let spread = top - r.min(g).min(b);
    let hue = if spread == 0.0 {
        0.0
    } else if top == r {
        60.0 * (((g - b) / spread) % 6.0)
    } else if top == g {
        60.0 * ((b - r) / spread + 2.0)
    } else {
        60.0 * ((r - g) / spread + 4.0)
    };
    let saturation = if top == 0.0 { 0.0 } else { spread / top };
    (hue.rem_euclid(360.0), saturation, top)
}

/// The colour of a hue (0 to 360), a saturation and a value (0 to 1).
pub fn hsv_to_rgb(hue: f64, saturation: f64, value: f64) -> Rgb {
    let (saturation, value) = (saturation.clamp(0.0, 1.0), value.clamp(0.0, 1.0));
    let chroma = value * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let slope = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, slope, 0.0),
        1 => (slope, chroma, 0.0),
        2 => (0.0, chroma, slope),
        3 => (0.0, slope, chroma),
        4 => (slope, 0.0, chroma),
        _ => (chroma, 0.0, slope),
    };
    let base = value - chroma;
    // Rounding to a byte is the intent.
    let byte = |part: f64| ((part + base).clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb::new(byte(r), byte(g), byte(b))
}

/// The file of a theme, in sRGB: the colours a theme is made of, and nothing
/// more.
pub fn write_itermcolors(theme: &Theme) -> Vec<u8> {
    let mut colours = Dictionary::new();
    let mut put = |name: String, colour: Rgb| {
        let mut parts = Dictionary::new();
        for (key, value) in [
            ("Red Component", colour.r),
            ("Green Component", colour.g),
            ("Blue Component", colour.b),
        ] {
            parts.insert(key.to_owned(), Value::Real(f64::from(value) / 255.0));
        }
        parts.insert("Alpha Component".to_owned(), Value::Real(1.0));
        parts.insert("Color Space".to_owned(), Value::String("sRGB".to_owned()));
        colours.insert(name, Value::Dictionary(parts));
    };
    for (index, colour) in theme.ansi.iter().enumerate() {
        put(format!("Ansi {index} Color"), *colour);
    }
    put("Background Color".to_owned(), theme.background);
    put("Foreground Color".to_owned(), theme.foreground);
    put("Cursor Color".to_owned(), theme.cursor);
    put("Selection Color".to_owned(), theme.selection);
    put(CHROME.to_owned(), theme.chrome);
    colours.insert(
        OPACITY.to_owned(),
        Value::Real(f64::from(theme.opacity) / 100.0),
    );
    let mut content = Vec::new();
    // Writing into memory cannot fail.
    let _ = plist::to_writer_xml(&mut content, &Value::Dictionary(colours));
    content
}

/// What a theme may be called: something a file can bear, and a person read.
fn valid_name(name: &str) -> Result<String, ThemeError> {
    let name = name.trim();
    let forbidden = |c: char| matches!(c, '/' | '\\' | ':') || c.is_control();
    if name.is_empty()
        || name.starts_with('.')
        || name.chars().count() > LONGEST_NAME
        || name.chars().any(forbidden)
    {
        return Err(ThemeError::BadName);
    }
    Ok(name.to_owned())
}

/// A colour written as three components between 0 and 1, in the colour space
/// the file names. What iTerm shows is what the screen shows of that space, so
/// the colour is brought to sRGB, the space of the terminals here: a Display P3
/// colour read as if it were sRGB would not look the same.
fn colour(colours: &Dictionary, name: &str) -> Option<Rgb> {
    let parts = colours.get(name)?.as_dictionary()?;
    let component = |name| {
        let value = parts.get(name)?;
        let value = value
            .as_real()
            .or_else(|| value.as_signed_integer().map(|whole| whole as f64))?;
        Some(value.clamp(0.0, 1.0))
    };
    let (r, g, b) = (
        component("Red Component")?,
        component("Green Component")?,
        component("Blue Component")?,
    );
    let space = parts.get("Color Space").and_then(Value::as_string);
    let (r, g, b) = match space {
        Some(space) if space.eq_ignore_ascii_case("P3") => display_p3_to_srgb(r, g, b),
        Some(space) if space.eq_ignore_ascii_case("Calibrated") => generic_rgb_to_srgb(r, g, b),
        _ => (r, g, b),
    };
    // Rounding to a byte is the intent.
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(Rgb::new(byte(r), byte(g), byte(b)))
}

/// The value of a colour of sRGB or Display P3, without its curve.
fn linear(value: f64) -> f64 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// The value of a colour of sRGB or Display P3, with its curve.
fn curved(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// A colour of the generic RGB space of macOS, which iTerm names "Calibrated",
/// as sRGB. The space has a curve of 1.8, and primaries of its own; the matrix
/// goes from its colorants to those of sRGB, both read in the colour profiles
/// macOS ships.
fn generic_rgb_to_srgb(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    const CURVE: f64 = 1.800_781_25;
    let (r, g, b) = (r.powf(CURVE), g.powf(CURVE), b.powf(CURVE));
    (
        curved(1.025_252_119 * r - 0.026_561_771 * g + 0.001_300_629 * b),
        curved(0.019_407_870 * r + 0.948_042_885 * g + 0.032_593_301 * b),
        curved(-0.001_762_918 * r - 0.001_436_452 * g + 1.003_214_924 * b),
    )
}

/// A Display P3 colour as sRGB. Both share their curve and white point, only
/// the primaries differ; what sRGB cannot show is brought to its edge.
fn display_p3_to_srgb(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (linear(r), linear(g), linear(b));
    // Each row sums to one, so that a grey stays a grey.
    (
        curved((1.0 + 0.224_940_176_3) * r - 0.224_940_176_3 * g),
        curved(-0.042_056_954_7 * r + (1.0 + 0.042_056_954_7) * g),
        curved(-0.019_637_554_6 * r - 0.078_636_045_6 * g + (1.0 + 0.098_273_600_2) * b),
    )
}

fn unreadable(error: io::Error) -> ThemeError {
    ThemeError::Unreadable(error.to_string())
}

/// Reads a theme file, without ever taking more than a theme file may hold.
fn read(path: &Path) -> Result<Vec<u8>, ThemeError> {
    let mut content = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(LARGEST + 1).read_to_end(&mut content))
        .map_err(unreadable)?;
    Ok(content)
}

/// Every theme at the disposal of the user.
#[derive(Debug, Clone)]
pub struct Library {
    folder: PathBuf,
    themes: Vec<NamedTheme>,
    /// The kept file of each imported theme, by its name.
    files: HashMap<String, PathBuf>,
    problems: Vec<(String, ThemeError)>,
}

impl Library {
    /// The shipped themes, then those kept in a folder, which may be absent.
    pub fn load(folder: &Path) -> Self {
        let mut library = Self {
            folder: folder.to_path_buf(),
            themes: builtin(),
            files: HashMap::new(),
            problems: Vec::new(),
        };
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let hidden = path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'));
                let themed = path
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION));
                themed && !hidden
            })
            .collect();
        files.sort();
        for file in files {
            match read(&file).and_then(|content| parse_itermcolors(&content)) {
                Ok(theme) => {
                    let name = library.free_name(&stem(&file));
                    library.keep(name, theme, file);
                }
                Err(error) => {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    library.problems.push((name.into_owned(), error));
                }
            }
        }
        library
    }

    /// The themes, the shipped ones first.
    pub fn themes(&self) -> &[NamedTheme] {
        &self.themes
    }

    /// The kept files that could not be read, with the reason.
    pub fn problems(&self) -> &[(String, ThemeError)] {
        &self.problems
    }

    /// The colours of a theme.
    pub fn theme(&self, name: &str) -> Option<Theme> {
        self.themes
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.theme)
    }

    /// Copies a theme file into the folder and gives the name it is known by.
    pub fn import(&mut self, source: &Path) -> Result<String, ThemeError> {
        let content = read(source)?;
        let theme = parse_itermcolors(&content)?;
        let name = self.free_name(&stem(source));
        fs::create_dir_all(&self.folder).map_err(unreadable)?;
        let kept = self.file(&name);
        fs::File::create_new(&kept)
            .and_then(|mut file| file.write_all(&content))
            .map_err(unreadable)?;
        self.keep(name.clone(), theme, kept);
        Ok(name)
    }

    fn keep(&mut self, name: String, theme: Theme, file: PathBuf) {
        self.files.insert(name.clone(), file);
        self.themes.push(NamedTheme {
            name,
            theme,
            imported: true,
        });
    }

    /// Keeps a theme under a name: an imported one is changed where it stands,
    /// its file following its name; a shipped one, which stays as it is, gives
    /// a new theme. Nothing changes when it fails. Gives the name it is known
    /// by.
    pub fn save(&mut self, from: &str, name: &str, theme: Theme) -> Result<String, ThemeError> {
        let source = self
            .themes
            .iter()
            .position(|entry| entry.name == from)
            .ok_or(ThemeError::NoSuchTheme)?;
        let name = valid_name(name)?;
        let in_place = self.themes[source].imported;
        let taken = self
            .themes
            .iter()
            .enumerate()
            .any(|(rank, entry)| entry.name == name && !(in_place && rank == source));
        let target = self.file(&name);
        if taken || (target.exists() && !(in_place && name == from)) {
            return Err(ThemeError::Taken(name));
        }
        // What is kept is what will be read back: whether it is dark follows from
        // the background, the bar is the one given.
        let theme = Theme {
            chrome: theme.chrome,
            opacity: theme.opacity.clamp(LEAST_OPACITY, 100),
            ..Theme::derived(
                theme.background,
                theme.foreground,
                theme.ansi,
                Some(theme.cursor),
                Some(theme.selection),
            )
        };
        let content = write_itermcolors(&theme);
        fs::create_dir_all(&self.folder).map_err(unreadable)?;
        if in_place {
            crate::files::replace(&target, &content).map_err(unreadable)?;
            let old = self.files.remove(from);
            if let Some(old) = old.filter(|old| *old != target) {
                match fs::remove_file(old) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(unreadable(error));
                    }
                    _ => {}
                }
            }
            self.files.insert(name.clone(), target);
            self.themes[source] = NamedTheme {
                name: name.clone(),
                theme,
                imported: true,
            };
        } else {
            fs::File::create_new(&target)
                .and_then(|mut file| file.write_all(&content))
                .map_err(unreadable)?;
            self.keep(name.clone(), theme, target);
        }
        Ok(name)
    }

    /// Removes an imported theme and its kept file. Other names are left alone.
    pub fn remove(&mut self, name: &str) -> Result<(), ThemeError> {
        let Some(file) = self.files.get(name) else {
            return Ok(());
        };
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(unreadable(error));
            }
            _ => {}
        }
        self.files.remove(name);
        self.themes.retain(|entry| entry.name != name);
        Ok(())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }

    /// A name no theme bears yet, from the one wanted, numbered when needed.
    pub fn free_theme_name(&self, wanted: &str) -> String {
        self.free_name(wanted)
    }

    /// A name no theme bears yet, numbered when needed. A kept file of that name
    /// counts as taken, even if it could not be read, unless it is being loaded.
    fn free_name(&self, wanted: &str) -> String {
        let taken = |name: &str| self.themes.iter().any(|entry| entry.name == name);
        if !taken(wanted) {
            return wanted.to_owned();
        }
        (2..)
            .map(|number| format!("{wanted} ({number})"))
            .find(|name| !taken(name) && !self.file(name).exists())
            .unwrap_or_else(|| wanted.to_owned())
    }
}

/// The name a theme takes from its file.
fn stem(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let name: String = printable(stem.trim_start_matches('.'))
        .chars()
        .take(LONGEST_NAME)
        .collect();
    if name.trim().is_empty() {
        "Theme".to_owned()
    } else {
        name
    }
}

/// When a theme is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Whatever the appearance of the system.
    Always,
    /// While the system shows its light appearance.
    Light,
    /// While the system shows its dark appearance.
    Dark,
}

/// The themes the user chose, kept in a file of SGKterm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// Whether the theme changes with the appearance of the system.
    pub follow_system: bool,
    /// The theme used when the system is not followed.
    pub theme: String,
    /// Theme of the light appearance, when it is.
    pub light: String,
    /// Theme of the dark appearance, when it is.
    pub dark: String,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            follow_system: false,
            theme: DEFAULT_DARK.to_owned(),
            light: DEFAULT_LIGHT.to_owned(),
            dark: DEFAULT_DARK.to_owned(),
        }
    }
}

impl Choice {
    /// The remembered choice, or else the default one.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Remembers the choice.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        crate::files::replace(path, text.as_bytes())
    }

    /// Gives back the default theme to the appearances that had a removed one.
    pub fn forget(&mut self, name: &str) {
        let default = Self::default();
        if self.theme == name {
            self.theme = default.theme;
        }
        if self.light == name {
            self.light = default.light;
        }
        if self.dark == name {
            self.dark = default.dark;
        }
    }

    /// The colours to show, given whether the system is dark. A theme that is
    /// gone gives way to a default one.
    pub fn theme(&self, library: &Library, dark: bool) -> Theme {
        let (name, fallback) = match (self.follow_system, dark) {
            (false, _) => (&self.theme, Theme::dark()),
            (true, false) => (&self.light, Theme::light()),
            (true, true) => (&self.dark, Theme::dark()),
        };
        library.theme(name).unwrap_or(fallback)
    }
}

/// The choice being made in the list of themes.
#[derive(Debug, Clone)]
pub struct Picker {
    choice: Choice,
    /// The appearance being chosen when the system is followed.
    side: Slot,
    /// Whether a removal waits to be confirmed.
    removing: bool,
}

impl Picker {
    /// Starts from the current choice. `system` is the appearance the system
    /// shows, [`Slot::Light`] or [`Slot::Dark`].
    pub fn new(choice: Choice, system: Slot) -> Self {
        Self {
            choice,
            side: system,
            removing: false,
        }
    }

    /// Whether the theme follows the appearance of the system.
    pub fn follows(&self) -> bool {
        self.choice.follow_system
    }

    /// Follows the appearance of the system, or stops doing so. Each way keeps
    /// the themes it had.
    pub fn toggle_follow(&mut self) {
        self.choice.follow_system = !self.choice.follow_system;
        self.removing = false;
    }

    /// What the theme being chosen is for.
    pub fn slot(&self) -> Slot {
        if self.follows() {
            self.side
        } else {
            Slot::Always
        }
    }

    /// Chooses for another appearance, when the system is followed.
    pub fn switch(&mut self, appearance: Slot) {
        if appearance != Slot::Always {
            self.side = appearance;
        }
        self.removing = false;
    }

    /// Whether the selected theme can be removed: only an imported one can.
    pub fn removable(&self, library: &Library) -> bool {
        library
            .themes
            .get(self.selected(library))
            .is_some_and(|entry| entry.imported)
    }

    /// Whether the next request removes the selected theme.
    pub fn removal_armed(&self) -> bool {
        self.removing
    }

    /// Asks to remove the selected theme. The first request only arms the
    /// removal; the second gives the name of the theme to remove.
    pub fn request_removal(&mut self, library: &Library) -> Option<String> {
        if !self.removable(library) {
            return None;
        }
        self.removing = !self.removing;
        (!self.removing)
            .then(|| library.themes.get(self.selected(library)))
            .flatten()
            .map(|entry| entry.name.clone())
    }

    /// Gives up a removal waiting to be confirmed.
    pub fn withdraw_removal(&mut self) {
        self.removing = false;
    }

    /// Drops a removed theme from what is chosen.
    pub fn forget(&mut self, name: &str) {
        self.choice.forget(name);
        self.removing = false;
    }

    /// What is chosen so far.
    pub fn choice(&self) -> &Choice {
        &self.choice
    }

    fn name(&self) -> &str {
        match self.slot() {
            Slot::Always => &self.choice.theme,
            Slot::Light => &self.choice.light,
            Slot::Dark => &self.choice.dark,
        }
    }

    /// Rank, in the library, of the theme being chosen.
    pub fn selected(&self, library: &Library) -> usize {
        let rank = |name: &str| library.themes.iter().position(|entry| entry.name == name);
        let fallback = match self.slot() {
            Slot::Light => DEFAULT_LIGHT,
            Slot::Always | Slot::Dark => DEFAULT_DARK,
        };
        rank(self.name()).or_else(|| rank(fallback)).unwrap_or(0)
    }

    /// Chooses the theme of a rank.
    pub fn select(&mut self, rank: usize, library: &Library) {
        if let Some(entry) = library.themes.get(rank) {
            self.removing = false;
            let name = match self.slot() {
                Slot::Always => &mut self.choice.theme,
                Slot::Light => &mut self.choice.light,
                Slot::Dark => &mut self.choice.dark,
            };
            name.clone_from(&entry.name);
        }
    }

    /// Selects the following theme, the first after the last.
    pub fn next(&mut self, library: &Library) {
        self.step(1, library);
    }

    /// Selects the preceding theme, the last before the first.
    pub fn previous(&mut self, library: &Library) {
        self.step(library.themes.len().saturating_sub(1), library);
    }

    fn step(&mut self, forward: usize, library: &Library) {
        let count = library.themes.len().max(1);
        self.select((self.selected(library) + forward) % count, library);
    }

    /// The colours to show while choosing.
    pub fn preview(&self, library: &Library) -> Theme {
        self.choice.theme(library, self.side == Slot::Dark)
    }
}
