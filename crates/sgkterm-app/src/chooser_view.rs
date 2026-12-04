// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list a pane opened by a division shows until something is put in it.

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollHandle, SharedString,
    Window, div, prelude::*, px,
};
use sgkterm_core::{
    i18n::Text,
    pane_choice::{PaneChoice, PaneChooser},
};

use crate::{Preferences, appearance};

/// What the list tells the window.
pub enum ChooserEvent {
    /// What goes in the pane.
    Chosen(PaneChoice),
    /// Nothing does: the pane goes.
    Closed,
}

/// The list on screen.
pub struct ChooserView {
    chooser: PaneChooser,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<ChooserEvent> for ChooserView {}

impl Focusable for ChooserView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ChooserView {
    pub fn new(chooser: PaneChooser, cx: &mut Context<Self>) -> Self {
        Self {
            chooser,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    /// Follows the tabs open.
    pub fn offer(&mut self, tabs: &[(u64, String)], cx: &mut Context<Self>) {
        let before = self.chooser.list.rows.clone();
        self.chooser.offer(tabs);
        if self.chooser.list.rows != before {
            cx.notify();
        }
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        if let Some(choice) = self.chooser.chosen() {
            cx.emit(ChooserEvent::Chosen(choice));
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.chooser.list.previous(),
            "down" => self.chooser.list.next(),
            "enter" => self.choose(cx),
            "escape" => cx.emit(ChooserEvent::Closed),
            _ => {}
        }
        if let Some(rank) = self.chooser.list.selected() {
            self.scroll.scroll_to_item(rank);
        }
        // Nothing typed here is for a terminal.
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for ChooserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let focused = self.focus.is_focused(window);
        let selected = self.chooser.list.selected();

        let rows: Vec<_> = self
            .chooser
            .list
            .rows
            .iter()
            .enumerate()
            .map(|(rank, row)| {
                div()
                    .id(("choice", rank))
                    .flex_none()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .truncate()
                    .when(focused && selected == Some(rank), |line| line.bg(selection))
                    .hover(|style| style.bg(selection))
                    .child(SharedString::from(row.title.clone()))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chooser.list.select(rank);
                        view.choose(cx);
                    }))
            })
            .collect();

        div()
            .id("chooser")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p_2()
            .bg(appearance::colour(theme.background))
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Chooser")
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w(px(360.0))
                    .max_w_full()
                    .max_h_full()
                    .min_h_0()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(language.text(Text::PaneChooserTitle)),
                    )
                    .child(
                        div()
                            .id("choices")
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .opacity(0.7)
                            .child(language.text(Text::PaneChooserHint)),
                    ),
            )
    }
}
