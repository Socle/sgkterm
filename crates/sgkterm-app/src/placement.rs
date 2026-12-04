// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opens the window where it was left, and remembers where it is. What fits the
//! screens is decided by the core.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gpui::{
    App, Bounds, Context, DisplayId, Pixels, PlatformDisplay, Size, Window, WindowBounds, point,
    px, size,
};
use sgkterm_core::placement::{Frame, Placement, Screen};

use crate::preferences;

/// Height of the title bar, which stands above what a window is measured by: its
/// tallest among the systems supported.
const TITLE_BAR: f32 = 32.0;

fn file() -> Option<PathBuf> {
    Some(preferences::folder()?.join("window.toml"))
}

fn name(display: &Rc<dyn PlatformDisplay>) -> String {
    display
        .uuid()
        .map_or_else(|_| String::new(), |uuid| uuid.to_string())
}

fn frame(bounds: Bounds<Pixels>) -> Frame {
    Frame {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
    }
}

/// The displays, the main one first, with what a window can occupy of each.
fn screens(cx: &App) -> (Vec<DisplayId>, Vec<Screen>) {
    let main = cx.primary_display().map(|display| display.id());
    let mut displays = cx.displays();
    displays.sort_by_key(|display| Some(display.id()) != main);
    displays
        .iter()
        .map(|display| {
            let mut usable = frame(display.visible_bounds());
            usable.height -= TITLE_BAR;
            let screen = Screen {
                name: name(display),
                usable,
            };
            (display.id(), screen)
        })
        .unzip()
}

/// How to open the window, and on which display: as it was left, or `usual` in
/// the middle of the main one.
pub fn opening(
    usual: Size<Pixels>,
    smallest: Size<Pixels>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    let left = file().and_then(|file| Placement::load(&file));
    let (ids, screens) = screens(cx);
    let smallest = (smallest.width.into(), smallest.height.into());
    let fitted = left.and_then(|left| {
        let (rank, frame) = left.fitted(&screens, smallest)?;
        let bounds = Bounds::new(
            point(px(frame.x), px(frame.y)),
            size(px(frame.width), px(frame.height)),
        );
        let bounds = if left.fullscreen {
            WindowBounds::Fullscreen(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        Some((bounds, ids.get(rank).copied()))
    });
    fitted.unwrap_or_else(|| (WindowBounds::centered(None, usual, cx), None))
}

/// Where a window is now.
fn seen(window: &Window, cx: &App) -> Option<Placement> {
    let display = window.display(cx)?;
    let content = window.viewport_size();
    Some(Placement {
        screen: name(&display),
        fullscreen: matches!(window.window_bounds(), WindowBounds::Fullscreen(_)),
        frame: frame(Bounds::new(window.bounds().origin, content)),
    })
}

/// Follows where the window of a view is, and writes it when the application
/// quits, however the window was closed.
pub fn remember<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    let kept = Rc::new(RefCell::new(seen(window, cx)));
    let following = Rc::clone(&kept);
    cx.observe_window_bounds(window, move |_, window, cx| {
        if let Some(now) = seen(window, cx) {
            let mut following = following.borrow_mut();
            match following.as_mut() {
                Some(kept) => kept.seen(now),
                None => *following = Some(now),
            }
        }
    })
    .detach();
    // The window may be gone by then: what was seen of it is not.
    App::on_app_quit(cx, move |_| {
        if let (Some(file), Some(kept)) = (file(), kept.borrow().as_ref()) {
            // A habit that cannot be written is only lost.
            let _ = kept.save(&file);
        }
        async {}
    })
    .detach();
}
