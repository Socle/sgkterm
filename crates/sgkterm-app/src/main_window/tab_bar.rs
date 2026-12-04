// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What is done with the mouse on the tabs: the menu of a right click, and
//! dragging a tab, along the bar to move it or onto a pane to put its sessions
//! there.

use gpui::{
    AnyElement, Context, DragMoveEvent, Pixels, Point, SharedString, Window, anchored, deferred,
    div, prelude::*, px, relative,
};
use sgkterm_core::{
    arrangement::{Area, Direction, PaneId},
    menu::{Entry, tab_menu},
    theme::Theme,
};

use super::{MainWindow, panes::Spot};
use crate::{Preferences, actions, appearance};

/// A tab being dragged, drawn under the pointer.
#[derive(Clone)]
pub struct DraggedTab {
    pub id: u64,
    pub title: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        div()
            .px_3()
            .py_1()
            .max_w(px(320.0))
            .truncate()
            .rounded_md()
            .border_1()
            .border_color(appearance::colour(theme.focus_ring()))
            .bg(appearance::colour(theme.chrome))
            .shadow_lg()
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(13.0))
            .child(self.title.clone())
    }
}

/// What is under way on the bar of the tabs.
#[derive(Default)]
pub struct TabBar {
    /// The first tab in sight, when they have no room for all.
    pub first: usize,
    /// How many tabs are in sight.
    pub fit: usize,
    /// Where the list of the other tabs is open.
    pub others: Option<Point<Pixels>>,
    /// Where the menu of a right click is open.
    pub menu: Option<Point<Pixels>>,
    /// The section shown of the menu of the application, when that one is open.
    pub app: Option<usize>,
    /// Whether a free part of the bar is held, to move the window as soon as the
    /// pointer does.
    pub held: bool,
    /// The tab dragged and the last one it changed places with.
    passed: Option<(u64, u64)>,
    /// Where the tab dragged over the panes would go: a pane, and the side of
    /// it unless the pane is empty.
    spot: Option<(PaneId, Option<Direction>)>,
}

impl MainWindow {
    /// Moves the dragged tab to the place of the one the pointer entered.
    pub(super) fn drag_tab(
        &mut self,
        over: usize,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        // Every tab hears of every move.
        if !event.bounds.contains(&event.event.position) {
            return;
        }
        let held = event.drag(cx).id;
        let Some(entered) = self.tabs.iter().nth(over).map(|tab| tab.id) else {
            return;
        };
        if entered == held {
            self.bar.passed = None;
            return;
        }
        // Tabs of unequal widths would otherwise change places back and forth
        // while the pointer stays over the same one.
        if self.bar.passed == Some((held, entered)) {
            return;
        }
        let from = self.tabs.iter().position(|tab| tab.id == held);
        if let Some(from) = from {
            self.tabs.relocate(from, over);
            self.bar.passed = Some((held, entered));
            cx.notify();
        }
    }

    /// Notes where over the panes the dragged tab is, when it may go there.
    fn aim(&mut self, event: &DragMoveEvent<DraggedTab>, cx: &mut Context<Self>) {
        let spot = self.spot_at(event, cx);
        if self.bar.spot != spot {
            self.bar.spot = spot;
            cx.notify();
        }
    }

    fn spot_at(
        &self,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) -> Option<(PaneId, Option<Direction>)> {
        let dragged = event.drag(cx).id;
        let shown = self.tabs.active().filter(|tab| tab.id != dragged)?;
        let moved = self.tabs.iter().find(|tab| tab.id == dragged)?;
        let offset = event.event.position - event.bounds.origin;
        let (pane, side) = shown.panes.side_at(
            f32::from(offset.x) / f32::from(event.bounds.size.width),
            f32::from(offset.y) / f32::from(event.bounds.size.height),
        )?;
        // An empty pane takes the tab whole, whatever the side aimed at.
        let empty = shown.panes.get(pane)?.read(cx).is_empty_pane();
        let side = (!empty).then_some(side);
        let mut trial = shown.panes.clone();
        let room = self.room(cx);
        let fits = match side {
            Some(side) => trial.join(pane, side, &moved.panes, room).is_ok(),
            None => trial.fill(pane, &moved.panes, room).is_ok(),
        };
        fits.then_some((pane, side))
    }

    /// Puts the dragged tab where it was let go over the panes.
    fn drop_tab(&mut self, tab: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pane, side)) = self.bar.spot.take() else {
            return;
        };
        match side {
            Some(side) => self.move_into(tab, Spot::Beside(pane, side), window, cx),
            None => {
                let empty = self.tabs.active().and_then(|tab| tab.panes.get(pane));
                if let Some(empty) = empty.cloned() {
                    self.move_into(tab, Spot::Fill(&empty), window, cx);
                }
            }
        }
    }

    /// What catches a tab dragged over the panes, showing where it would go.
    pub(super) fn drop_zone(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cx.has_active_drag() || self.overlay.is_some() || self.at_home {
            return None;
        }
        let tab = self.tabs.active()?;
        let place = self.bar.spot.and_then(|(pane, side)| {
            let (_, area) = tab.panes.areas().into_iter().find(|(id, _)| *id == pane)?;
            Some(side.map_or(area, |side| area.half(side)))
        });
        let highlight = place.map(
            |Area {
                 x,
                 y,
                 width,
                 height,
             }| {
                let mut fill = appearance::colour(theme.selection);
                fill.a = 0.55;
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .w(relative(width))
                    .h(relative(height))
                    .border_2()
                    .border_color(appearance::colour(theme.focus_ring()))
                    .bg(fill)
            },
        );
        Some(
            div()
                .id("tab-drop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_drag_move::<DraggedTab>(cx.listener(|main, event, _, cx| main.aim(event, cx)))
                .on_drop::<DraggedTab>(cx.listener(|main, dragged: &DraggedTab, window, cx| {
                    main.drop_tab(dragged.id, window, cx);
                }))
                .children(highlight)
                .into_any_element(),
        )
    }

    /// The menu of the tab shown, kept inside the window.
    pub(super) fn tab_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.bar.menu?;
        let tab = self.tabs.active()?;
        let panes = tab.panes.len();
        let synchronized = self.sync.is_on(tab);
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let hover = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let entries = tab_menu(language, panes, synchronized)
            .into_iter()
            .enumerate()
            .map(|(rank, entry)| match entry {
                Entry::Separator => div()
                    .my_1()
                    .h(px(1.0))
                    .bg(appearance::colour(theme.chrome))
                    .into_any_element(),
                Entry::Item {
                    command,
                    label,
                    enabled,
                } => div()
                    .id(("tab-menu", rank))
                    .px_3()
                    .py_1()
                    .child(label)
                    .when(!enabled, |item| item.opacity(0.4))
                    .when(enabled, |item| {
                        item.hover(|style| style.bg(hover)).on_click(cx.listener(
                            move |main, _, window, cx| {
                                main.bar.menu = None;
                                window.dispatch_action(actions::of(command), cx);
                                cx.notify();
                            },
                        ))
                    })
                    .into_any_element(),
            });
        let list = div()
            .flex()
            .flex_col()
            .min_w(px(220.0))
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(appearance::colour(theme.chrome))
            .bg(appearance::colour(theme.background))
            .shadow_lg()
            .text_color(text)
            .text_size(px(13.0))
            .occlude()
            // The terminal keeps the keyboard, to which the commands go.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|main, _, _, cx| {
                main.bar.menu = None;
                cx.notify();
            }))
            .children(entries);
        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.0))
                    .child(list),
            )
            .into_any_element(),
        )
    }
}
