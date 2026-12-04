// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the panels at the side of the terminals have in common: their frame,
//! their header and their buttons.

use gpui::{Div, ElementId, SharedString, Stateful, div, prelude::*, px};
use sgkterm_core::theme::Theme;

use crate::{
    appearance,
    icons::{self, Icon},
};

/// A button of a panel, drawn as an icon and named when pointed at. An armed one
/// does what cannot be undone when pressed again.
pub fn button(
    id: impl Into<ElementId>,
    drawing: Icon,
    tooltip: String,
    armed: bool,
    theme: Theme,
) -> Stateful<Div> {
    let hover = appearance::colour(theme.selection);
    let danger = appearance::colour(theme.ansi[1]);
    let colour = if armed {
        theme.background
    } else {
        theme.muted()
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded_md()
        .map(|button| {
            if armed {
                button.bg(danger)
            } else {
                button.hover(|style| style.bg(hover))
            }
        })
        .child(icons::icon(drawing, 14.0, colour))
        .tooltip(icons::tip(tooltip))
}

/// The name of a panel, with its buttons at the right.
pub fn header(title: &'static str, buttons: [Stateful<Div>; 2], theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .pl_3()
        .pr_2()
        .py_1p5()
        .border_b_1()
        .border_color(appearance::colour(theme.border()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::BOLD)
                .child(title),
        )
        .children(buttons)
}

/// The words under a list saying its keys.
pub fn keys(words: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .flex_none()
        .px_3()
        .py_1p5()
        .border_t_1()
        .border_color(appearance::colour(theme.border()))
        .text_size(px(11.0))
        .text_color(appearance::colour(theme.muted()))
        .child(words.into())
}

/// A panel, filling the column given to it.
pub fn frame(theme: Theme) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .bg(appearance::colour(theme.background))
        .border_l_1()
        .border_color(appearance::colour(theme.border()))
        .text_color(appearance::colour(theme.foreground))
        .text_size(px(13.0))
}
