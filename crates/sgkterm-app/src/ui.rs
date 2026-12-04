// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shapes shared by the screens over the window: their buttons, as on the
//! home page.

use gpui::{Div, ElementId, SharedString, Stateful, div, prelude::*, px};
use sgkterm_core::theme::Theme;

use crate::appearance;

/// How a button stands among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one most wanted, filled with the colour of the logo.
    Main,
    /// Any other.
    Plain,
}

/// A button saying `label`; a `pointed` one is where the keyboard is.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: Look,
    pointed: bool,
    theme: Theme,
) -> Stateful<Div> {
    let hover = appearance::colour(theme.selection);
    let ring = appearance::colour(theme.focus_ring());
    let behind = appearance::colour(match look {
        Look::Main => theme.accent(),
        Look::Plain => theme.chrome,
    });
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .px_3()
        .rounded_lg()
        .border_2()
        .border_color(if pointed { ring } else { behind })
        .bg(behind)
        .map(|button| match look {
            Look::Main => button
                .text_color(appearance::colour(theme.background))
                .font_weight(gpui::FontWeight::MEDIUM)
                .hover(|style| style.opacity(0.9)),
            Look::Plain => button.hover(|style| style.bg(hover)),
        })
        .child(label.into())
}
