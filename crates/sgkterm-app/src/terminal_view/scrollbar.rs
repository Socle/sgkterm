// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pointer on the bar of the history.

use gpui::{Context, Pixels, Point, px};
use sgkterm_core::scrollbar::Scrollbar;

use super::TerminalView;

/// The width, from the right edge of the terminal, where the bar is seized.
const REACH: f32 = 12.0;

impl TerminalView {
    /// The bar beside the terminal, as it stands now.
    pub(crate) fn scrollbar(&self, track: f32) -> Option<Scrollbar> {
        let history = self.terminal.history();
        let rows = usize::from(self.terminal.size().rows);
        Scrollbar::new(history, rows, self.terminal.scrolled_back(), track)
    }

    /// Whether the pointer is on the bar or holds it, to draw it stronger.
    pub(crate) fn bar_is_sought(&self) -> bool {
        self.bar_grip.is_some() || self.pointer.is_some_and(|at| self.on_bar(at).is_some())
    }

    pub(crate) fn holds_bar(&self) -> bool {
        self.bar_grip.is_some()
    }

    /// The bar under `position`, and how far down it that is.
    fn on_bar(&self, position: Point<Pixels>) -> Option<(Scrollbar, f32)> {
        let bounds = self.placement?.bounds;
        // The margin beyond the cells counts: the edge is where one aims.
        let beside = position.y >= bounds.top() && position.y <= bounds.bottom();
        if !beside || position.x < bounds.right() - px(REACH) {
            return None;
        }
        let bar = self.scrollbar(f32::from(bounds.size.height))?;
        Some((bar, f32::from(position.y - bounds.origin.y)))
    }

    /// Takes the thumb, after bringing it under the pointer when pressed
    /// beside it. Says whether the press was for the bar.
    pub(super) fn seize_bar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some((bar, at)) = self.on_bar(position) else {
            return false;
        };
        let grip = if (bar.top..=bar.top + bar.height).contains(&at) {
            at - bar.top
        } else {
            bar.height / 2.0
        };
        self.bar_grip = Some(grip);
        self.drag_bar(position, cx);
        true
    }

    /// Follows the pointer holding the thumb, beyond the terminal too.
    pub(crate) fn drag_bar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(grip), Some(placement)) = (self.bar_grip, self.placement) else {
            return;
        };
        if let Some(bar) = self.scrollbar(f32::from(placement.bounds.size.height)) {
            let at = f32::from(position.y - placement.bounds.origin.y);
            self.terminal.scroll_back_to(bar.back_at(at - grip));
            cx.notify();
        }
    }
}
