// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel at the side of the terminals: the snippets, the tunnels or the
//! files. The core says when it opens, takes the keyboard and closes, and where
//! it stands.

use gpui::{AnyElement, App, Context, Entity, FocusHandle, Focusable, Window, div, prelude::*, px};
use sgkterm_core::side::{Asked, Side, WIDTH, asked, beside, offers_files, toggled};

use super::MainWindow;
use crate::{
    dialog_view::DialogView, files_view::FilesView, snippets_view::SnippetsView,
    tunnels_view::TunnelsView,
};

/// Width of a cell assumed before any terminal is drawn.
const CELL_WIDTH: f32 = 8.4;

/// What the panel shows.
pub(super) enum SidePanel {
    Snippets(Entity<SnippetsView>),
    Files(Entity<FilesView>),
    Tunnels {
        view: Entity<TunnelsView>,
        /// What the connection of a tunnel asks, over the list.
        question: Option<(sgkterm_core::tunnels::TunnelKey, Entity<DialogView>)>,
    },
}

impl SidePanel {
    fn side(&self) -> Side {
        match self {
            Self::Snippets(_) => Side::Snippets,
            Self::Tunnels { .. } => Side::Tunnels,
            Self::Files(_) => Side::Files,
        }
    }

    /// What takes the keyboard in it: its question first.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Snippets(view) => view.focus_handle(cx),
            Self::Files(view) => view.focus_handle(cx),
            Self::Tunnels {
                question: Some((_, dialog)),
                ..
            } => dialog.focus_handle(cx),
            Self::Tunnels { view, .. } => view.focus_handle(cx),
        }
    }
}

impl MainWindow {
    /// What the panel shows, when it is there.
    pub(super) fn open_side(&self) -> Option<Side> {
        self.side.as_ref().map(SidePanel::side)
    }

    /// How many panes the tab in front holds: none while there is no tab.
    pub(super) fn front_panes(&self) -> usize {
        self.tabs.active().map_or(0, |tab| tab.panes.len())
    }

    pub(super) fn side_has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.side
            .as_ref()
            .is_some_and(|panel| panel.focus_handle(cx).contains_focused(window, cx))
    }

    /// What the shortcut of a panel, or its menu entry, asks.
    pub(super) fn ask_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let has = self.side_has_keyboard(window, cx);
        self.do_side(asked(self.open_side(), side, has), side, window, cx);
    }

    /// What the button of a panel in the bar asks.
    pub(super) fn toggle_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.do_side(toggled(self.open_side(), side), side, window, cx);
    }

    fn do_side(&mut self, what: Asked, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        match (what, side) {
            (Asked::Close, _) => self.close_side(window, cx),
            (_, Side::Snippets) => self.show_snippets(None, window, cx),
            (_, Side::Tunnels) => self.show_tunnels(None, None, window, cx),
            (_, Side::Files) => self.show_files(window, cx),
        }
    }

    pub(super) fn close_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side = None;
        self.focus_active(window, cx);
    }

    /// Gives the keyboard to the panel just shown or changed, in sight of the
    /// terminals it acts on.
    pub(super) fn focus_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        // What it sends goes to a terminal: the one left for the home page
        // comes back into sight.
        if self.at_home && !self.tabs.is_empty() {
            self.at_home = false;
            self.focus_active(window, cx);
        }
        if let Some(panel) = &self.side {
            window.focus(&panel.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// The column of the panel: beside the terminals, or over them when they
    /// would be too narrow.
    pub(super) fn side_column(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        // The files wait, out of sight, for a tab of one pane.
        let panel = self
            .side
            .as_ref()
            .filter(|panel| panel.side() != Side::Files || offers_files(self.front_panes()))?;
        let cell = self
            .active_view()
            .and_then(|view| view.read(cx).cell_width())
            .unwrap_or(CELL_WIDTH);
        let room = f32::from(window.viewport_size().width);
        let column = div()
            .flex_none()
            .h_full()
            .w(px(WIDTH))
            .max_w_full()
            .map(|column| {
                if beside(room, cell) {
                    column.relative()
                } else {
                    column.absolute().top_0().right_0().shadow_lg()
                }
            });
        Some(
            match panel {
                SidePanel::Snippets(view) => column.child(view.clone()),
                SidePanel::Files(view) => column.child(view.clone()),
                SidePanel::Tunnels { view, question } => column
                    .child(view.clone())
                    .children(question.as_ref().map(|(_, dialog)| dialog.clone())),
            }
            .into_any_element(),
        )
    }
}
