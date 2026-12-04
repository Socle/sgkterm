// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame of the window where the desktop draws none: its buttons on the bar,
//! and the places of its edges that resize it. Which of them there are is said by
//! the core.

use gpui::{
    AnyElement, App, Context, CursorStyle, Decorations, Div, MouseButton, ResizeEdge, Stateful,
    Window, WindowButton, div, prelude::*, px,
};
use sgkterm_core::{
    frame::{self, Control, Edge, Placed, Placement, Standing},
    theme::Theme,
};

use super::{MainWindow, title_bar};
use crate::{
    Preferences, appearance,
    icons::{self, Icon},
};

/// The room a button takes on the bar, with what separates it.
pub(super) const BUTTON: f32 = 32.0;
/// How far in a side answers.
const SIDE: f32 = 5.0;
/// The same of a corner.
const CORNER: f32 = 12.0;

/// How the window stands, when its frame is to be drawn here.
pub(super) fn standing(window: &Window) -> Option<Standing> {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return None;
    };
    let can = window.window_controls();
    Some(Standing {
        can_minimize: can.minimize,
        can_maximize: can.maximize,
        maximized: window.is_maximized(),
        full_screen: window.is_fullscreen(),
        tiled_top: tiling.top,
        tiled_right: tiling.right,
        tiled_bottom: tiling.bottom,
        tiled_left: tiling.left,
    })
}

/// Where the desktop places its buttons.
fn placement(cx: &App) -> Placement {
    let placed = |side: &[Option<WindowButton>]| {
        side.iter()
            .flatten()
            .map(|button| match button {
                WindowButton::Minimize => Placed::Minimize,
                WindowButton::Maximize => Placed::Maximize,
                WindowButton::Close => Placed::Close,
            })
            .collect()
    };
    cx.button_layout()
        .map_or_else(Placement::default, |layout| Placement {
            left: placed(&layout.left),
            right: placed(&layout.right),
        })
}

/// The buttons of the window for each end of the bar.
pub(super) fn controls(window: &Window, cx: &App) -> (Vec<Control>, Vec<Control>) {
    standing(window).map_or_else(Default::default, |standing| {
        frame::controls(&placement(cx), standing)
    })
}

/// One of them.
pub(super) fn button(control: Control, theme: Theme, cx: &Context<MainWindow>) -> AnyElement {
    let (id, drawing) = match control {
        Control::Minimize => ("window-minimize", Icon::Minimize),
        Control::Maximize => ("window-maximize", Icon::Maximize),
        Control::Restore => ("window-restore", Icon::Copy),
        Control::Close => ("window-close", Icon::Close),
    };
    let words = cx.global::<Preferences>().language.text(control.label());
    title_bar::square(id, theme)
        .child(icons::icon(drawing, 14.0, theme.muted()))
        .tooltip(icons::tip(words.to_owned()))
        .on_click(cx.listener(move |main, _, window, cx| match control {
            Control::Minimize => window.minimize_window(),
            Control::Maximize | Control::Restore => window.zoom_window(),
            Control::Close => {
                if main.may_close(window, cx) {
                    window.remove_window();
                }
            }
        }))
        .into_any_element()
}

/// One place that resizes the window, over what the window shows.
fn grip(edge: Edge) -> Stateful<Div> {
    let place = div().absolute().occlude();
    let (id, place, cursor, towards) = match edge {
        Edge::Top => (
            "edge-top",
            place.top_0().left_0().right_0().h(px(SIDE)),
            CursorStyle::ResizeUpDown,
            ResizeEdge::Top,
        ),
        Edge::Right => (
            "edge-right",
            place.top_0().right_0().bottom_0().w(px(SIDE)),
            CursorStyle::ResizeLeftRight,
            ResizeEdge::Right,
        ),
        Edge::Bottom => (
            "edge-bottom",
            place.bottom_0().left_0().right_0().h(px(SIDE)),
            CursorStyle::ResizeUpDown,
            ResizeEdge::Bottom,
        ),
        Edge::Left => (
            "edge-left",
            place.top_0().left_0().bottom_0().w(px(SIDE)),
            CursorStyle::ResizeLeftRight,
            ResizeEdge::Left,
        ),
        Edge::TopLeft => (
            "corner-top-left",
            place.top_0().left_0().size(px(CORNER)),
            CursorStyle::ResizeUpLeftDownRight,
            ResizeEdge::TopLeft,
        ),
        // Small, not to take the button that closes.
        Edge::TopRight => (
            "corner-top-right",
            place.top_0().right_0().size(px(SIDE + 2.0)),
            CursorStyle::ResizeUpRightDownLeft,
            ResizeEdge::TopRight,
        ),
        Edge::BottomRight => (
            "corner-bottom-right",
            place.bottom_0().right_0().size(px(CORNER)),
            CursorStyle::ResizeUpLeftDownRight,
            ResizeEdge::BottomRight,
        ),
        Edge::BottomLeft => (
            "corner-bottom-left",
            place.bottom_0().left_0().size(px(CORNER)),
            CursorStyle::ResizeUpRightDownLeft,
            ResizeEdge::BottomLeft,
        ),
    };
    place
        .id(id)
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            window.start_window_resize(towards);
        })
}

/// Draws around `content` what the desktop leaves to the application: a line
/// where the window ends, and the places that resize it.
pub(super) fn around(content: Div, window: &Window, theme: Theme) -> Div {
    let Some(standing) = standing(window) else {
        return content;
    };
    let framed = !(standing.maximized || standing.full_screen);
    content
        .relative()
        .when(framed, |content| {
            content
                .border_1()
                .border_color(appearance::colour(theme.selection))
        })
        .children(frame::edges(standing).into_iter().map(grip))
}
