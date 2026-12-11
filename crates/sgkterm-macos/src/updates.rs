// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update engine of an application that carries one. Call it from the main
//! thread. Without an engine everything does nothing.

use std::sync::OnceLock;

use crate::system;

type Listener = Box<dyn Fn() + Send + Sync>;

static WAITS: OnceLock<Listener> = OnceLock::new();

/// What the engine calls when it puts a version off. Only macOS has one.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) extern "C" fn put_off() {
    if let Some(waits) = WAITS.get() {
        waits();
    }
}

/// Starts the engine, which searches for versions as the user set it. `waits`
/// is called each time a downloaded version waits for the application to be
/// quit. Says whether there is an engine.
pub fn start(waits: impl Fn() + Send + Sync + 'static) -> bool {
    // The first listener stays.
    let _ = WAITS.set(Box::new(waits));
    system::updates_start()
}

/// Looks for a new version now, and shows what comes of it.
pub fn check_now() {
    system::updates_check();
}

/// Whether versions are searched for at each start and twice a day.
pub fn searches_automatically() -> bool {
    system::updates_automatic()
}

/// Turns that search on or off.
pub fn set_automatic(on: bool) {
    system::updates_set_automatic(on);
}

/// Says whether restarting now would cut something short: a version ready then
/// waits for the application to be quit.
pub fn hold_restart(held: bool) {
    system::updates_hold(held);
}
