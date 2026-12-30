// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar at the top of the window, in the place of the title bar of macOS: the
//! logo, the tabs, a free stretch that moves the window, the buttons and the
//! ticket.

use std::{ops::Range, time::SystemTime};

use gpui::{
    AnyElement, ClickEvent, Context, Div, DragMoveEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, SharedString, Stateful, Window, anchored, deferred, div, point, prelude::*, px,
};
use sgkterm_core::{
    bar::{self, Button, Pill, PillState, SyncButton},
    i18n::Text,
    inventory::AlertColour,
    menu::Command,
    side::Side,
    tabs,
    theme::{Theme, alert_colours},
    unseen::Sign,
};

use super::{MainWindow, app_menu, tab_bar, window_frame};
use crate::{
    Preferences,
    actions::Keys,
    appearance,
    icons::{self, Icon},
    tickets::Tickets,
};

/// Height of the bar.
pub const HEIGHT: f32 = 40.0;
/// Where macOS puts its three buttons, centred in the height of the bar.
pub const TRAFFIC_LIGHTS: f32 = 13.0;
/// The room they take, left free for them outside full screen.
const TRAFFIC_ROOM: f32 = 78.0;
/// What the bar holds besides the tabs and that room: the logo, the new tab,
/// a free stretch, the four buttons, the ticket and what separates them.
const BESIDES: f32 = 362.0;
/// The room of a tab whose name can still be told, with what separates it.
const EACH: f32 = 112.0;
/// The room of the button of synchronized input, when it is there.
const SYNC: f32 = 84.0;
/// The room of the button of the other tabs.
const OTHERS: f32 = 52.0;

/// A free part of the bar, which moves the window as a title bar does.
fn handle(id: &'static str, cx: &mut Context<MainWindow>) -> Stateful<Div> {
    let part = div().id(id).h_full();
    if cfg!(target_os = "macos") {
        return part.on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        });
    }
    // A Linux desktop takes the pointer as soon as it moves a window: asked
    // for on the press, the second click of a double one would never come.
    part.on_mouse_down(
        MouseButton::Left,
        cx.listener(|main, event: &MouseDownEvent, window, _| {
            main.bar.held = event.click_count == 1;
            if event.click_count == 2 {
                window.zoom_window();
            }
        }),
    )
    .on_mouse_move(cx.listener(|main, event: &MouseMoveEvent, window, _| {
        if std::mem::take(&mut main.bar.held) && event.dragging() {
            window.start_window_move();
        }
    }))
    .on_mouse_up(
        MouseButton::Left,
        cx.listener(|main, _, _, _| main.bar.held = false),
    )
    .on_mouse_up_out(
        MouseButton::Left,
        cx.listener(|main, _, _, _| main.bar.held = false),
    )
    // The menu of the desktop for this window.
    .on_mouse_down(MouseButton::Right, |event: &MouseDownEvent, window, _| {
        if window_frame::standing(window).is_some() {
            window.show_window_menu(event.position);
        }
    })
}

/// A square of the bar that answers to the mouse.
pub(super) fn square(id: &'static str, theme: Theme) -> Stateful<Div> {
    let hover = appearance::colour(theme.selection);
    bare(id).hover(|style| style.bg(hover))
}

/// A square of the bar that does not answer to the mouse.
fn bare(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1()
        .h(px(28.0))
        .min_w(px(28.0))
        .rounded_md()
}

impl MainWindow {
    pub(super) fn tab_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let shortcuts = &cx.global::<Keys>().shortcuts;
        let home = bar::home(language, shortcuts);
        let buttons = bar::buttons(
            language,
            shortcuts,
            self.tunnels.active(),
            self.tunnels.asking(),
            // The home page shows no terminal, whichever tab is behind it.
            if self.at_home { 0 } else { self.front_panes() },
        );
        let pill = bar::ticket(
            &cx.global::<Tickets>().status,
            SystemTime::now(),
            language,
            shortcuts,
        );
        let sync = self
            .tabs
            .active()
            .filter(|_| !self.at_home)
            .and_then(|tab| {
                let on = self.sync.is_on(tab);
                bar::sync(language, shortcuts, tab.panes.len(), on)
            });
        let menu = app_menu::NEEDED.then(|| self.app_menu_button(theme, cx));
        // The buttons of the window, where the desktop draws none.
        let (left, right) = window_frame::controls(window, cx);
        let besides = BESIDES
            + sync.as_ref().map_or(0.0, |_| SYNC)
            + menu.as_ref().map_or(0.0, |_| app_menu::BUTTON)
            + (left.len() + right.len()) as f32 * window_frame::BUTTON;
        // macOS draws its buttons over the bar, except in full screen.
        let room = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            TRAFFIC_ROOM
        } else {
            8.0
        };
        let count = self.tabs.len();
        let free = f32::from(window.viewport_size().width) - room - besides;
        // Whole tabs only: truncation is the intent.
        let fit = if count as f32 * EACH <= free {
            count
        } else {
            (((free - OTHERS) / EACH) as usize).max(1)
        };
        let first = tabs::first_in_sight(count, self.tabs.active_index(), fit, self.bar.first);
        self.bar.first = first;
        let in_sight = first..(first + fit).min(count);
        self.bar.fit = in_sight.len();
        let others = (count > in_sight.len()).then(|| self.others_button(&in_sight, theme, cx));
        let tabs: Vec<_> = self
            .tab_buttons(theme, cx)
            .into_iter()
            .enumerate()
            .filter_map(|(rank, tab)| in_sight.contains(&rank).then_some(tab))
            .collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .pr_2()
            .h(px(HEIGHT))
            .overflow_hidden()
            .bg(appearance::colour(theme.chrome))
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(13.0))
            // The bar never keeps the keyboard: without this, a click on a tab
            // gives it to the window, once the tab has given it to its terminal.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .child(handle("bar-start", cx).flex_none().w(px(room - 4.0)))
            .children(
                left.into_iter()
                    .map(|control| window_frame::button(control, theme, cx)),
            )
            .children(menu)
            .child(
                square("home", theme)
                    .when(self.at_home, |home| {
                        home.bg(appearance::colour(theme.background))
                    })
                    .child(icons::logo(24.0, theme))
                    .tooltip(icons::tip(home.tooltip))
                    .on_click(cx.listener(|main, _, window, cx| {
                        main.show_servers(window, cx);
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .overflow_hidden()
                    .children(tabs),
            )
            .children(others)
            .child(
                square("new-tab", theme)
                    .child(icons::icon(Icon::New, 16.0, theme.muted()))
                    .on_click(cx.listener(|main, _, window, cx| {
                        main.open_local(window, cx);
                    })),
            )
            // Always some of it is left to take the window by.
            .child(handle("bar-space", cx).flex_1().min_w(px(24.0)))
            .children(sync.map(|button| self.sync_button(button, theme, cx)))
            .children(buttons.map(|button| self.bar_button(button, theme, cx)))
            .child(self.ticket_pill(pill, theme, cx))
            .children(
                right
                    .into_iter()
                    .map(|control| window_frame::button(control, theme, cx)),
            )
            .into_any_element()
    }

    /// The button listing the tabs there is no room for, with how many they
    /// are, and whether one asks something.
    fn others_button(
        &self,
        in_sight: &Range<usize>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = cx.global::<Preferences>().language.text(Text::HiddenTabs);
        let hidden = self.tabs.len() - in_sight.len();
        let asking = self
            .tabs
            .iter()
            .enumerate()
            .any(|(rank, tab)| !in_sight.contains(&rank) && tab.asks_elsewhere(false, cx));
        let label = if asking {
            format!("{hidden} ?")
        } else {
            hidden.to_string()
        };
        square("other-tabs", theme)
            .px_1p5()
            .child(
                div()
                    .text_size(px(12.0))
                    .when(asking, |label| label.font_weight(gpui::FontWeight::BOLD))
                    .text_color(appearance::colour(theme.muted()))
                    .child(SharedString::from(label)),
            )
            .child(icons::icon(Icon::Down, 14.0, theme.muted()))
            // The list takes the place of the tip while it is open.
            .when(self.bar.others.is_none(), |button| {
                button.tooltip(icons::tip(words.to_owned()))
            })
            .on_click(cx.listener(|main, event: &ClickEvent, _, cx| {
                main.bar.menu = None;
                // Under the bar, whatever the height the button was clicked at.
                main.bar.others = Some(point(event.position().x, px(HEIGHT)));
                cx.notify();
            }))
            .into_any_element()
    }

    /// The list of the tabs there is no room for, when it is open.
    pub(super) fn others_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let position = self.bar.others?;
        let theme = appearance::interface(window.appearance(), cx);
        let hover = appearance::colour(theme.selection);
        let in_sight = self.bar.first..self.bar.first + self.bar.fit;
        let entries: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(rank, _)| !in_sight.contains(rank))
            .map(|(rank, tab)| {
                let asking = tab.asks_elsewhere(false, cx);
                div()
                    .id(("other-tab", rank))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .hover(|style| style.bg(hover))
                    .children(tab.chips(cx))
                    .when(asking, |entry| {
                        entry.child(div().font_weight(gpui::FontWeight::BOLD).child("?"))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(tab.title(cx))),
                    )
                    .on_click(cx.listener(move |main, _, window, cx| {
                        main.bar.others = None;
                        main.select(rank, window, cx);
                    }))
            })
            .collect();
        Some(
            deferred(
                anchored().position(position).snap_to_window().child(
                    div()
                        .id("other-tabs-menu")
                        .occlude()
                        .flex()
                        .flex_col()
                        .p_1()
                        .min_w(px(180.0))
                        .max_w(px(360.0))
                        .max_h(px(360.0))
                        .overflow_y_scroll()
                        .rounded_md()
                        .border_1()
                        .border_color(appearance::colour(theme.border()))
                        .bg(appearance::colour(theme.background))
                        .shadow_lg()
                        .text_size(px(13.0))
                        .text_color(appearance::colour(theme.foreground))
                        .on_mouse_down_out(cx.listener(|main, _, _, cx| {
                            main.bar.others = None;
                            cx.notify();
                        }))
                        .children(entries),
                ),
            )
            .into_any_element(),
        )
    }

    fn bar_button(&self, button: Button, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let Button {
            command,
            tooltip,
            badge,
            enabled,
        } = button;
        let (id, drawing) = match command {
            Command::Palette => ("palette", Icon::Search),
            Command::ShowSnippets => ("snippets", Icon::Snippets),
            Command::ShowFiles => ("files", Icon::Folder),
            _ => ("tunnels", Icon::Tunnels),
        };
        let marked = badge.is_some();
        let colour = if marked {
            theme.accent()
        } else {
            theme.muted()
        };
        // Lit while its panel is open.
        let open = match command {
            Command::ShowSnippets => self.open_side() == Some(Side::Snippets),
            Command::ShowTunnels => self.open_side() == Some(Side::Tunnels),
            Command::ShowFiles => enabled && self.open_side() == Some(Side::Files),
            _ => false,
        };
        let square = if enabled {
            square(id, theme)
        } else {
            // Greyed: it answers to the pointer only to say why.
            bare(id).opacity(0.4)
        };
        square
            .when(open, |square| {
                square.bg(appearance::colour(theme.background))
            })
            .when(marked, |square| square.px_1())
            .child(icons::icon(drawing, 16.0, colour))
            .children(badge.map(|badge| {
                div()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(appearance::colour(colour))
                    .child(SharedString::from(badge))
            }))
            .tooltip(icons::tip(tooltip))
            .when(enabled, |square| {
                square.on_click(cx.listener(move |main, _, window, cx| match command {
                    Command::Palette => main.toggle_palette(window, cx),
                    Command::ShowSnippets => main.toggle_side(Side::Snippets, window, cx),
                    Command::ShowFiles => main.toggle_side(Side::Files, window, cx),
                    _ => main.toggle_side(Side::Tunnels, window, cx),
                }))
            })
            .into_any_element()
    }

    /// The button of synchronized input, in the colours of its banner while it
    /// is on.
    fn sync_button(&self, button: SyncButton, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = appearance::colour(theme.selection);
        let (background, text) = theme.banner();
        div()
            .id("sync")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .mr_1()
            .px_2()
            .h(px(26.0))
            .rounded_full()
            .border_1()
            .border_color(appearance::colour(theme.border()))
            .map(|pill| {
                if button.on {
                    pill.bg(appearance::colour(background))
                        .text_color(appearance::colour(text))
                        .font_weight(gpui::FontWeight::BOLD)
                } else {
                    pill.text_color(appearance::colour(theme.muted()))
                        .hover(|style| style.bg(hover))
                }
            })
            .text_size(px(12.0))
            .child("⇉")
            .child(button.text)
            .tooltip(icons::tip(button.tooltip))
            .on_click(cx.listener(|main, _, window, cx| {
                main.toggle_sync(window, cx);
            }))
            .into_any_element()
    }

    /// The ticket, coloured as a warning when it ends soon or has ended.
    fn ticket_pill(&self, pill: Pill, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let (drawing, warning) = match pill.state {
            PillState::Absent => (Icon::Ticket, None),
            PillState::Valid => (Icon::TicketHeld, None),
            PillState::Ending => (Icon::TicketHeld, alert_colours(AlertColour::Orange)),
            PillState::Expired => (Icon::TicketExpired, alert_colours(AlertColour::Red)),
        };
        let text = warning.map_or(theme.muted(), |(_, text)| text);
        let mark = match (warning, pill.state) {
            (Some((_, text)), _) => text,
            (None, PillState::Valid) => theme.accent(),
            (None, _) => theme.muted(),
        };
        let hover = appearance::colour(theme.selection);
        div()
            .id("ticket")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .ml_1()
            .px_2()
            .h(px(26.0))
            .rounded_full()
            .border_1()
            .border_color(appearance::colour(theme.border()))
            .map(|pill| match warning {
                Some((background, _)) => pill.bg(appearance::colour(background)),
                None => pill.hover(|style| style.bg(hover)),
            })
            .text_color(appearance::colour(text))
            .text_size(px(12.0))
            .child(icons::icon(drawing, 14.0, mark))
            .child(SharedString::from(pill.text))
            .tooltip(icons::tip(pill.tooltip))
            .on_click(cx.listener(|main, _, window, cx| {
                main.show_ticket(window, cx);
            }))
            .into_any_element()
    }

    fn tab_buttons(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hover = appearance::colour(theme.selection);
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let active_tab = !self.at_home && index == self.tabs.active_index();
                let title = SharedString::from(tab.title(cx));
                let dragged = tab_bar::DraggedTab {
                    id: tab.id,
                    title: title.clone(),
                };
                let chips = tab.chips(cx);
                // A question waiting where the keyboard is not.
                let asking = tab.asks_elsewhere(active_tab, cx);
                let synchronized = self.sync.is_on(tab);
                // Commands of agents run by themselves there, shown or not.
                let unasked = tab
                    .views()
                    .iter()
                    .filter_map(|view| view.read(cx).agent_number)
                    .any(|number| crate::agents::trusts(number, cx))
                    .then(|| {
                        div()
                            .flex_none()
                            .px_1()
                            .rounded_sm()
                            .text_size(px(11.0))
                            .bg(appearance::colour(theme.ansi[1]))
                            .text_color(appearance::colour(theme.background))
                            .child("auto")
                    });
                let sign = tab.sign(cx).map(|sign| {
                    let colour = match sign {
                        Sign::News => theme.muted(),
                        Sign::Done => theme.ansi[10],
                        Sign::Failed => theme.ansi[9],
                    };
                    div()
                        .flex_none()
                        .text_color(appearance::colour(colour))
                        .child(sign.mark())
                });
                let working = tab.is_working(cx).then(|| {
                    div()
                        .flex_none()
                        .text_color(appearance::colour(theme.ansi[11]))
                        .child(self.spinner.mark())
                });
                // Names the tab and what shows when it is pointed at.
                let group = SharedString::from(format!("tab-{index}"));
                let close = div()
                    .id(("close-tab", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(18.0))
                    .rounded_sm()
                    .hover(|style| style.bg(hover))
                    .child(icons::icon(Icon::Close, 12.0, theme.muted()))
                    .on_click(cx.listener(move |main, _, window, cx| {
                        cx.stop_propagation();
                        main.ask_to_close_tab(index, window, cx);
                    }));
                div()
                    .id(("tab", index))
                    .group(group.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_3()
                    .h(px(28.0))
                    .rounded_md()
                    .overflow_hidden()
                    .max_w(px(320.0))
                    // Tabs shrink before the buttons are pushed away.
                    .min_w_0()
                    .map(|tab| {
                        if active_tab {
                            tab.pr_1().bg(appearance::colour(theme.background))
                        } else {
                            tab.pr_3().text_color(appearance::colour(theme.muted()))
                        }
                    })
                    .children(chips)
                    .children(unasked)
                    .children(working)
                    .children(sign)
                    .when(synchronized, |tab| tab.child("⇉"))
                    .when(asking, |tab| {
                        tab.child(div().font_weight(gpui::FontWeight::BOLD).child("?"))
                    })
                    .child(div().min_w_0().truncate().child(title))
                    // The tab shown keeps its cross; another shows it, over the
                    // end of its name, when pointed at.
                    .child(if active_tab {
                        close.into_any_element()
                    } else {
                        div()
                            .absolute()
                            .right_1()
                            .top(px(5.0))
                            .rounded_sm()
                            .bg(appearance::colour(theme.chrome))
                            .invisible()
                            .group_hover(group, |style| style.visible())
                            .child(close)
                            .into_any_element()
                    })
                    .on_click(cx.listener(move |main, _, window, cx| {
                        main.bar.menu = None;
                        main.select(index, window, cx);
                    }))
                    // Pressing shows nothing else yet: a tab is dragged onto the
                    // panes of the one shown.
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .on_drag_move(cx.listener(
                        move |main, event: &DragMoveEvent<tab_bar::DraggedTab>, _, cx| {
                            main.drag_tab(index, event, cx);
                        },
                    ))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |main, event: &MouseDownEvent, window, cx| {
                            main.select(index, window, cx);
                            main.bar.menu = Some(event.position);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }
}
