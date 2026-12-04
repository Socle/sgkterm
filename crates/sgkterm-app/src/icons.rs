// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The drawings of the interface: the icons, the logo, and what names them when
//! pointed at. A drawing takes the colour it is given.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use gpui::{
    AnyView, App, Context, Image, ImageFormat, Img, SharedString, Svg, Window, div, img,
    prelude::*, px, svg,
};
use sgkterm_core::theme::{Rgb, Theme};

use crate::appearance;

/// An icon of the set kept in `assets/icons`, with its licence.
#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Close,
    Copy,
    Down,
    Fetch,
    Edit,
    File,
    FileLink,
    Folder,
    Home,
    Info,
    Maximize,
    Menu,
    Minimize,
    Next,
    Remove,
    Run,
    Server,
    Terminal,
    Typed,
    Refresh,
    Up,
    Workspace,
    New,
    Search,
    Snippets,
    Ticket,
    TicketExpired,
    TicketHeld,
    Tunnels,
}

impl Icon {
    fn drawing(self) -> &'static [u8] {
        match self {
            Self::Close => include_bytes!("../assets/icons/x.svg"),
            Self::Copy => include_bytes!("../assets/icons/copy.svg"),
            Self::Down => include_bytes!("../assets/icons/chevron-down.svg"),
            Self::Edit => include_bytes!("../assets/icons/pencil.svg"),
            Self::File => include_bytes!("../assets/icons/file.svg"),
            Self::FileLink => include_bytes!("../assets/icons/file-link.svg"),
            Self::Folder => include_bytes!("../assets/icons/folder.svg"),
            Self::Home => include_bytes!("../assets/icons/home.svg"),
            Self::Info => include_bytes!("../assets/icons/info.svg"),
            Self::Maximize => include_bytes!("../assets/icons/square.svg"),
            Self::Menu => include_bytes!("../assets/icons/menu.svg"),
            Self::Minimize => include_bytes!("../assets/icons/minus.svg"),
            Self::Next => include_bytes!("../assets/icons/chevron-right.svg"),
            Self::Remove => include_bytes!("../assets/icons/trash.svg"),
            Self::Run => include_bytes!("../assets/icons/play.svg"),
            Self::Server => include_bytes!("../assets/icons/server.svg"),
            Self::Terminal => include_bytes!("../assets/icons/square-terminal.svg"),
            Self::Typed => include_bytes!("../assets/icons/text-cursor-input.svg"),
            Self::Refresh => include_bytes!("../assets/icons/refresh.svg"),
            Self::Fetch => include_bytes!("../assets/icons/arrow-down.svg"),
            Self::Up => include_bytes!("../assets/icons/arrow-up.svg"),
            Self::Workspace => include_bytes!("../assets/icons/layout-grid.svg"),
            Self::New => include_bytes!("../assets/icons/plus.svg"),
            Self::Search => include_bytes!("../assets/icons/search.svg"),
            Self::Snippets => include_bytes!("../assets/icons/code.svg"),
            Self::Ticket => include_bytes!("../assets/icons/ticket.svg"),
            Self::TicketExpired => include_bytes!("../assets/icons/ticket-x.svg"),
            Self::TicketHeld => include_bytes!("../assets/icons/ticket-check.svg"),
            Self::Tunnels => include_bytes!("../assets/icons/arrow-left-right.svg"),
        }
    }
}

/// An icon of a side of `size`, in `colour`.
pub fn icon(icon: Icon, size: f32, colour: Rgb) -> Svg {
    svg()
        .data(icon.drawing())
        .flex_none()
        .size(px(size))
        .text_color(appearance::colour(colour))
}

/// One drawing of the logo in its own colours: that for dark themes or that for
/// light ones.
fn drawing(theme: Theme, dark: &'static [u8], light: &'static [u8]) -> Img {
    static DRAWN: LazyLock<Mutex<HashMap<usize, Arc<Image>>>> = LazyLock::new(Mutex::default);
    let bytes = if theme.is_dark { dark } else { light };
    // One image for each, which the interface then draws once.
    let mut drawn = DRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    let image = drawn
        .entry(bytes.as_ptr() as usize)
        .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec())));
    img(Arc::clone(image)).flex_none()
}

/// The mark of the logo, in a square of a side of `size`.
pub fn logo(size: f32, theme: Theme) -> Img {
    drawing(
        theme,
        include_bytes!("../assets/icon/mark-dark.svg"),
        include_bytes!("../assets/icon/mark-light.svg"),
    )
    .size(px(size))
}

/// The logo with the name, `width` wide.
pub fn wordmark(width: f32, theme: Theme) -> Img {
    // Its drawing is 1235 by 397.
    drawing(
        theme,
        include_bytes!("../assets/icon/logo-dark.svg"),
        include_bytes!("../assets/icon/logo-light.svg"),
    )
    .w(px(width))
    .h(px(width * 397.0 / 1235.0))
}

/// A few words shown beside what is pointed at.
struct Tip {
    words: SharedString,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        div()
            .mt_1()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(appearance::colour(theme.border()))
            .bg(appearance::colour(theme.chrome))
            .shadow_md()
            .text_size(px(12.0))
            .text_color(appearance::colour(theme.foreground))
            .child(self.words.clone())
    }
}

/// What builds the tip saying `words`.
pub fn tip(words: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = SharedString::from(words);
    move |_, cx| {
        let words = words.clone();
        cx.new(|_| Tip { words }).into()
    }
}
