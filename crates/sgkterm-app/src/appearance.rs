// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fonts and colours of the application.

use std::{borrow::Cow, path::PathBuf};

use gpui::{App, Div, Global, Hsla, SharedString, WindowAppearance, div, prelude::*, px, rgb};
use sgkterm_core::{
    fonts,
    inventory::Alert,
    theme::{Rgb, Theme, alert_colours},
    themes::{Choice, Library},
};

use crate::{Preferences, preferences};

/// Family of the font shipped with the application: JetBrains Mono without
/// ligatures, which would break the grid of a terminal.
pub const FONT_FAMILY: &str = fonts::SHIPPED;
/// Height of a terminal row for the usual size of the text: a row is this
/// much higher than the text, whatever its size.
const LINE_RATIO: f32 = 18.0 / 14.0;

/// The font of the terminals.
pub struct Fonts {
    /// The family of the settings when the computer has it, else the shipped one.
    family: SharedString,
    /// The size of the text, in points.
    size: u16,
    /// A family shown instead, while the user is choosing.
    pub preview: Option<SharedString>,
}

impl Global for Fonts {}

impl Fonts {
    /// The font the settings ask for.
    pub fn load(cx: &App) -> Self {
        Self {
            family: Self::asked(cx),
            size: cx.global::<Preferences>().settings.text_size(),
            preview: None,
        }
    }

    /// The family of the settings, if the computer has it; else the shipped one.
    fn asked(cx: &App) -> SharedString {
        let wanted = cx.global::<Preferences>().settings.font.clone();
        match wanted {
            Some(name) if cx.text_system().all_font_names().contains(&name) => name.into(),
            _ => FONT_FAMILY.into(),
        }
    }

    /// Takes the family the settings now ask for.
    pub fn reload(cx: &mut App) {
        let family = Self::asked(cx);
        let size = cx.global::<Preferences>().settings.text_size();
        let fonts = cx.global_mut::<Self>();
        fonts.family = family;
        fonts.size = size;
    }
}

/// The size of the text of the terminals.
pub fn font_size(cx: &App) -> f32 {
    f32::from(cx.global::<Fonts>().size)
}

/// The height of a row of the terminals.
pub fn line_height(cx: &App) -> f32 {
    (font_size(cx) * LINE_RATIO).round()
}

/// The family of the font of the terminals.
pub fn font_family(cx: &App) -> SharedString {
    let fonts = cx.global::<Fonts>();
    fonts
        .preview
        .clone()
        .unwrap_or_else(|| fonts.family.clone())
}

/// The fonts of the computer, apart: first those whose letters all have the same
/// width, as a terminal needs (the shipped ones are among them), then the others.
pub fn installed_fonts(cx: &App) -> (Vec<String>, Vec<String>) {
    let text = cx.text_system();
    let size = px(font_size(cx));
    text.all_font_names()
        .into_iter()
        // Fonts of the system for its own use, which no one chooses.
        .filter(|name| !name.starts_with('.'))
        .partition(|name| {
            let id = text.resolve_font(&gpui::font(name.clone()));
            // A thin, a wide and a middle letter, a digit and a dot as wide as one
            // another, and the brackets a terminal shows there at all.
            let width = |letter| {
                text.advance(id, size, letter)
                    .map(|advance| f32::from(advance.width))
            };
            let Ok(first) = width('i') else {
                return false;
            };
            "W0m.|"
                .chars()
                .chain("[]{}()".chars())
                .all(|letter| matches!(width(letter), Ok(other) if (other - first).abs() < 0.05))
        })
}

/// The themes at hand and those the user chose.
pub struct Themes {
    /// Every theme.
    pub library: Library,
    /// The theme of each appearance.
    pub choice: Choice,
    /// Colours shown instead, while the user is choosing.
    pub preview: Option<Theme>,
    /// Where the choice is remembered.
    pub file: Option<PathBuf>,
}

impl Global for Themes {}

impl Themes {
    /// Reads the themes and the choice kept in the folder of SGKterm.
    pub fn load() -> Self {
        let folder = preferences::folder();
        let file = folder.as_ref().map(|folder| folder.join("themes.toml"));
        // Without a home, only the shipped themes exist.
        let imported = folder.map_or_else(PathBuf::new, |folder| folder.join("themes"));
        Self {
            library: Library::load(&imported),
            choice: file.as_deref().map(Choice::load).unwrap_or_default(),
            preview: None,
            file,
        }
    }
}

/// Makes the fonts shipped available: JetBrains Mono, the usual one, and others
/// to choose from, all of them with the letters of a terminal's grid.
pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 24] = [
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Bold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Italic.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-BoldItalic.ttf"),
        include_bytes!("../assets/fonts/SourceCodePro-Regular.ttf"),
        include_bytes!("../assets/fonts/SourceCodePro-Bold.ttf"),
        include_bytes!("../assets/fonts/SourceCodePro-It.ttf"),
        include_bytes!("../assets/fonts/SourceCodePro-BoldIt.ttf"),
        include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
        include_bytes!("../assets/fonts/IBMPlexMono-Bold.ttf"),
        include_bytes!("../assets/fonts/IBMPlexMono-Italic.ttf"),
        include_bytes!("../assets/fonts/IBMPlexMono-BoldItalic.ttf"),
        include_bytes!("../assets/fonts/Hack-Regular.ttf"),
        include_bytes!("../assets/fonts/Hack-Bold.ttf"),
        include_bytes!("../assets/fonts/Hack-Italic.ttf"),
        include_bytes!("../assets/fonts/Hack-BoldItalic.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-Regular.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-Bold.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-Italic.ttf"),
        include_bytes!("../assets/fonts/RobotoMono-BoldItalic.ttf"),
        include_bytes!("../assets/fonts/Inconsolata-Regular.ttf"),
        include_bytes!("../assets/fonts/Inconsolata-Bold.ttf"),
        include_bytes!("../assets/fonts/FiraMono-Regular.ttf"),
        include_bytes!("../assets/fonts/FiraMono-Bold.ttf"),
    ];
    cx.text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
        .expect("a shipped font is invalid");
}

/// The theme of the terminals, following the appearance of the system.
pub fn theme(appearance: WindowAppearance, cx: &App) -> Theme {
    let themes = cx.global::<Themes>();
    themes
        .preview
        .unwrap_or_else(|| themes.choice.theme(&themes.library, is_dark(appearance)))
}

/// The colours of what surrounds the terminals, always readable.
pub fn interface(appearance: WindowAppearance, cx: &App) -> Theme {
    theme(appearance, cx).interface()
}

/// Whether an appearance of the system is a dark one.
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// A warning as a small coloured label carrying the name it goes with.
pub fn chip(alert: &Alert, cx: &App) -> Option<Div> {
    let (background, text) = alert_colours(alert.colour)?;
    let language = cx.global::<Preferences>().language;
    let label = language.alert_label(&alert.label);
    Some(
        div()
            .flex_none()
            .max_w(px(140.0))
            .truncate()
            .px_1()
            .rounded_sm()
            .bg(colour(background))
            .text_color(colour(text))
            .text_size(px(11.0))
            .child(SharedString::from(label)),
    )
}

/// A colour of the core, for GPUI.
pub fn colour(colour: Rgb) -> Hsla {
    rgb(colour.value()).into()
}

/// The background of the terminals: a colour of which `opacity` percent is shown.
pub fn translucent(colour: Rgb, opacity: u8) -> Hsla {
    let mut shown = self::colour(colour);
    shown.a = f32::from(opacity.min(100)) / 100.0;
    shown
}
