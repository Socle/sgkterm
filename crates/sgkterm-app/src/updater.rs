// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The updates of an application that carries an update engine.

use gpui::{App, Global};
use sgkterm_core::i18n::Text;

use crate::{Preferences, actions};

/// The state of the updates; present only in a build that updates itself.
pub struct Updates {
    /// Whether versions are searched for without being asked.
    pub automatic: bool,
    /// Whether a downloaded version waits for the application to be quit.
    waiting: bool,
    /// What the user is to be told, until they dismiss it.
    pub notice: Option<String>,
}

impl Global for Updates {}

impl Updates {
    /// The state of an application that looks for versions without an engine to
    /// install them.
    #[cfg(target_os = "linux")]
    pub fn looking(automatic: bool) -> Self {
        Self {
            automatic,
            waiting: false,
            notice: None,
        }
    }
}

/// Starts the update engine, if the application carries one. Call it before the
/// menus are filled.
pub fn start(cx: &mut App) {
    let (told, waiting) = async_channel::unbounded();
    let started = sgkterm_macos::updates::start(move || {
        // Heard by the task below, as the application goes on.
        let _ = told.try_send(());
    });
    if !started {
        return;
    }
    cx.set_global(Updates {
        automatic: sgkterm_macos::updates::searches_automatically(),
        waiting: false,
        notice: None,
    });
    cx.on_action(|_: &actions::CheckForUpdates, cx| check(cx));
    cx.on_action(|_: &actions::AutomaticUpdates, cx| toggle(cx));
    cx.spawn(async move |cx| {
        while waiting.recv().await.is_ok() {
            cx.update(|cx| {
                cx.global_mut::<Updates>().waiting = true;
                say_it_waits(cx);
            });
        }
    })
    .detach();
}

fn say_it_waits(cx: &mut App) {
    let language = cx.global::<Preferences>().language;
    cx.global_mut::<Updates>().notice = Some(language.text(Text::UpdateWaits).to_owned());
    cx.refresh_windows();
}

/// Looks for a new version, or says again that one waits: the engine then has
/// nothing more to show.
fn check(cx: &mut App) {
    if cx.global::<Updates>().waiting {
        say_it_waits(cx);
    } else {
        sgkterm_macos::updates::check_now();
    }
}

/// Turns the search for versions on or off, and ticks the menu accordingly.
fn toggle(cx: &mut App) {
    let automatic = !cx.global::<Updates>().automatic;
    sgkterm_macos::updates::set_automatic(automatic);
    cx.global_mut::<Updates>().automatic = automatic;
    actions::refill_menus(cx);
}

/// Whether versions are searched for on their own; none in a build that cannot
/// update itself.
pub fn state(cx: &App) -> Option<bool> {
    cx.try_global::<Updates>().map(|updates| updates.automatic)
}
