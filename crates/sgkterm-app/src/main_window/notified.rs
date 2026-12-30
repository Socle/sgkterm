// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Follows a click on a notification to the pane it was about. The system tells
//! of it on a thread of its own: the window looks from time to time.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gpui::{Context, Window};

use super::MainWindow;
use crate::Preferences;

const NONE: u64 = u64::MAX;
const LOOK: Duration = Duration::from_millis(200);

static CHOSEN: AtomicU64 = AtomicU64::new(NONE);

pub(super) fn watch(window: &mut Window, cx: &mut Context<MainWindow>) {
    sgkterm_macos::notice::start(|tag| CHOSEN.store(tag, Ordering::SeqCst));
    if cx.global::<Preferences>().settings.notifies() {
        sgkterm_macos::notice::ask_permission();
    }
    cx.spawn_in(window, async move |main, cx| {
        let mut said = false;
        loop {
            cx.background_executor().timer(LOOK).await;
            // Said once above the tabs: each command would repeat it.
            if sgkterm_macos::notice::take_refused() && !said {
                said = main
                    .update(cx, |main, cx| {
                        main.notifications_refused = true;
                        cx.notify();
                    })
                    .is_ok();
            }
            let tag = CHOSEN.swap(NONE, Ordering::SeqCst);
            if tag != NONE
                && main
                    .update_in(cx, |main, window, cx| main.show_notified(tag, window, cx))
                    .is_err()
            {
                break;
            }
        }
    })
    .detach();
}
