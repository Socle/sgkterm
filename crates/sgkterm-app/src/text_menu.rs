// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The menu a right click opens on a text field. The window draws it, and what
//! is chosen goes to the field, which keeps the keyboard.

use gpui::{
    Action, AnyElement, App, Global, MouseButton, Pixels, Point, Window, anchored, deferred, div,
    prelude::*, px,
};
use sgkterm_core::menu::{MenuState, TextAction, text_menu};

use crate::{
    Preferences,
    actions::{Copy, Cut, Paste, SelectAll},
    appearance,
};

/// The menu open, if one is: where, and on what.
#[derive(Default)]
pub struct TextMenu(Option<(Point<Pixels>, MenuState)>);

impl Global for TextMenu {}

/// Opens the menu of a field there.
pub fn open(position: Point<Pixels>, state: MenuState, cx: &mut App) {
    cx.set_global(TextMenu(Some((position, state))));
}

/// Closes it; says whether it was open.
pub fn close(cx: &mut App) -> bool {
    let open = cx
        .try_global::<TextMenu>()
        .is_some_and(|menu| menu.0.is_some());
    if open {
        cx.set_global(TextMenu(None));
    }
    open
}

/// What carries out an entry of the menu.
pub fn action(asked: TextAction) -> Box<dyn Action> {
    match asked {
        TextAction::Cut => Box::new(Cut),
        TextAction::Copy => Box::new(Copy),
        TextAction::Paste => Box::new(Paste),
        TextAction::SelectAll => Box::new(SelectAll),
    }
}

/// The menu, kept inside the window.
pub fn draw(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let (position, state) = cx.try_global::<TextMenu>()?.0?;
    let theme = appearance::interface(window.appearance(), cx);
    let hover = appearance::colour(theme.selection);
    let language = cx.global::<Preferences>().language;
    let entries = text_menu(language, state)
        .into_iter()
        .enumerate()
        .map(|(rank, entry)| {
            let asked = entry.action;
            div()
                .id(("text-menu", rank))
                .px_3()
                .py_1()
                .child(entry.label)
                .when(!entry.enabled, |item| item.opacity(0.4))
                .when(entry.enabled, |item| {
                    item.hover(|style| style.bg(hover))
                        .on_click(move |_, window, cx| {
                            close(cx);
                            window.dispatch_action(action(asked), cx);
                        })
                })
        });
    let list = div()
        .flex()
        .flex_col()
        .min_w(px(180.0))
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(appearance::colour(theme.chrome))
        .bg(appearance::colour(theme.background))
        .shadow_lg()
        .text_color(appearance::colour(theme.foreground))
        .text_size(px(13.0))
        // Nothing underneath hears of it, and the keyboard stays where it is.
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_mouse_down_out(|_, _, cx| {
            close(cx);
        })
        .children(entries);
    Some(
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.0))
                .child(list),
        )
        // Over the dialogs, which are drawn after it otherwise.
        .with_priority(2)
        .into_any_element(),
    )
}
