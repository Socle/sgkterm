// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The turning sign of the tabs where a command runs. The window is only drawn
//! again for it while one does.

use std::time::Duration;

use gpui::{Context, Task};
use sgkterm_core::unseen;

use super::MainWindow;

/// The time each shape stays.
const SHAPE: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(super) struct Spinner {
    step: usize,
    turning: Option<Task<()>>,
}

impl Spinner {
    /// The sign of a running command, as it is now.
    pub(super) fn mark(&self) -> &'static str {
        unseen::turning(self.step)
    }
}

impl MainWindow {
    /// Turns the signs as long as a tab has one to turn.
    pub(super) fn turn_signs(&mut self, cx: &mut Context<Self>) {
        let working = self.tabs.iter().any(|tab| tab.is_working(cx));
        if !working {
            self.spinner.turning = None;
        } else if self.spinner.turning.is_none() {
            self.spinner.turning = Some(cx.spawn(async move |main, cx| {
                loop {
                    cx.background_executor().timer(SHAPE).await;
                    let turned = main.update(cx, |main, cx| {
                        main.spinner.step = main.spinner.step.wrapping_add(1);
                        cx.notify();
                    });
                    if turned.is_err() {
                        break;
                    }
                }
            }));
        }
    }
}
