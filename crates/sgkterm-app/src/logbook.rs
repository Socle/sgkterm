// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing the log of the application, and showing it.

use std::{env, panic, path::PathBuf, time::SystemTime};

use gpui::App;
use sgkterm_core::journal::{Event, Journal};

use crate::preferences::EDITION;

fn journal() -> Option<Journal> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let state = env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let folder = EDITION.log_dir(env::consts::OS, &home, state.as_deref());
    Some(Journal::in_folder(&folder))
}

/// Writes what happened. A log that cannot be written stops nothing.
pub fn note(event: &Event) {
    if let Some(journal) = journal() {
        let _ = journal.note(event, SystemTime::now());
    }
}

/// Has a fault of the application written where it happened, then reported as
/// usual.
pub fn watch_faults() {
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |fault| {
        if let Some(at) = fault.location() {
            // Not the message of the fault, which may quote what it was given.
            let place = format!("{}:{}", at.file(), at.line());
            note(&Event::Crashed { place });
        }
        usual(fault);
    }));
}

/// Shows the folder of the log.
pub fn show(cx: &mut App) {
    if let Some(journal) = journal() {
        cx.reveal_path(&journal.file());
    }
}
