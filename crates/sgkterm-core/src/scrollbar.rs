// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the thumb of the bar of the history is, and what dragging it asks for.
//! Lengths are in the unit of the track, from its top.

/// The length under which a thumb is not made, to stay easy to seize.
pub const SHORTEST_THUMB: f32 = 24.0;

/// The bar beside a terminal that has a history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrollbar {
    /// Where the thumb begins.
    pub top: f32,
    /// How long it is.
    pub height: f32,
    track: f32,
    history: usize,
}

impl Scrollbar {
    /// The bar of a view of `rows` lines, `back` lines above the live screen
    /// of a history of `history` lines; none without a history.
    pub fn new(history: usize, rows: usize, back: usize, track: f32) -> Option<Self> {
        if history == 0 || track <= 0.0 {
            return None;
        }
        let shown = rows as f32 / (history + rows) as f32;
        let height = (track * shown).max(SHORTEST_THUMB).min(track);
        let above = history.saturating_sub(back) as f32 / history as f32;
        Some(Self {
            top: (track - height) * above,
            height,
            track,
            history,
        })
    }

    /// The lines above the live screen to show for a thumb beginning at `top`.
    pub fn back_at(&self, top: f32) -> usize {
        let free = self.track - self.height;
        if free <= 0.0 {
            return 0;
        }
        let above = (top / free).clamp(0.0, 1.0);
        self.history - (above * self.history as f32).round() as usize
    }
}
