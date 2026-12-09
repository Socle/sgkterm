// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fonts and colours of the application.

use std::{borrow::Cow, path::PathBuf};

use gpui::{App, Div, Global, Hsla, SharedString, WindowAppearance, div, prelude::*, px, rgb};
use sgkterm_core::{
    inventory::Alert,
    theme::{Rgb, Theme, alert_colours},
    themes::{Choice, Library},
};

use crate::{Preferences, preferences};

/// Family of the font shipped with the application: JetBrains Mono without
/// ligatures, which would break the grid of a terminal.
pub const FONT_FAMILY: &str = "JetBrains Mono NL";
/// Size of the terminal text.
pub const FONT_SIZE: f32 = 14.0;
/// Height of a terminal row.
pub const LINE_HEIGHT: f32 = 18.0;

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

/// Makes the shipped font available.
pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 4] = [
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Bold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-Italic.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMonoNL-BoldItalic.ttf"),
    ];
    cx.text_system()
        .add_fonts(fonts.into_iter().map(Cow::Borrowed).collect())
        .expect("the shipped font is invalid");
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
