// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mark of urgency of the icon in a Linux dock, as the "launcher entry"
//! signal of Unity says it, which Ubuntu's dock and KDE understand. Others
//! ignore it.

use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use zbus::{blocking::Connection, zvariant::Value};

const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
const PATH: &str = "/com/sgkterm/launcher";

/// Marks the icon of the application of that desktop file, or unmarks it. What
/// fails is not told: a session without a bus has no dock to tell.
pub(crate) fn urgent(application: &str, on: bool) {
    static MARKED: AtomicBool = AtomicBool::new(false);
    // Kept: a dock forgets what a gone sender said.
    static BUS: OnceLock<Option<Connection>> = OnceLock::new();
    if MARKED.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if let Some(bus) = BUS.get_or_init(|| Connection::session().ok()) {
        let entry = format!("application://{application}.desktop");
        let said = HashMap::from([("urgent", Value::from(on))]);
        let _ = bus.emit_signal(None::<&str>, PATH, INTERFACE, "Update", &(entry, said));
    }
}
