// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the tunnels, at the side of the terminals.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollHandle,
    SharedString, Window, div, prelude::*, px,
};
use sgkterm_core::{
    i18n::{Language, Text},
    theme::Theme,
    tunnel_list::{Light, Offered, TunnelAction, TunnelEntry, TunnelList},
    tunnels::{Activity, TunnelKey},
};

use crate::{
    Preferences,
    actions::{ClosePane, QuickConnect},
    appearance,
    icons::Icon,
    saved, side_view,
};

/// What the panel tells the window.
pub enum TunnelsEvent {
    /// The user closes it.
    Closed,
    /// The user wants the keyboard back in the terminal.
    Leave,
    /// The user wants a tunnel started.
    Start(TunnelKey),
    /// The user wants a tunnel stopped.
    Stop(TunnelKey),
    /// The user wants to answer what a tunnel asks.
    Answer(TunnelKey),
    /// The user wants a new tunnel.
    New,
    /// The user wants a saved tunnel changed.
    Edit(u64),
    /// A saved tunnel was removed.
    Removed(u64),
}

/// How the tunnels started are doing.
#[derive(Default)]
pub struct Doing {
    pub activity: HashMap<TunnelKey, Activity>,
    /// Those waiting for an answer.
    pub asking: HashSet<TunnelKey>,
}

/// The tunnels on screen.
pub struct TunnelsView {
    list: TunnelList,
    doing: Doing,
    /// What went wrong with a file or a start.
    pub problem: Option<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<TunnelsEvent> for TunnelsView {}

impl Focusable for TunnelsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TunnelsView {
    pub fn new(
        items: Vec<Offered>,
        doing: Doing,
        problem: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            list: TunnelList::new(items),
            doing,
            problem,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    /// Follows what the tunnels are doing now.
    pub fn follow(&mut self, doing: Doing, cx: &mut Context<Self>) {
        self.doing = doing;
        cx.notify();
    }

    /// Puts the choice on a tunnel.
    pub fn choose(&mut self, key: &TunnelKey) {
        let before = self.list.selected();
        for rank in 0.. {
            self.list.choose(rank);
            if self.list.selected() != Some(rank) {
                break;
            }
            if self.list.chosen().is_some_and(|one| one.key == *key) {
                self.scroll.scroll_to_item(rank);
                return;
            }
        }
        if let Some(rank) = before {
            self.list.choose(rank);
        }
    }

    /// Shows the tunnels as they now are.
    pub fn show(&mut self, items: Vec<Offered>, doing: Doing, problem: Option<String>) {
        self.list.show(items);
        self.doing = doing;
        self.problem = problem;
    }

    fn entries(&self, language: Language) -> Vec<TunnelEntry> {
        self.list.entries(
            language,
            |key| self.doing.activity.get(key),
            |key| self.doing.asking.contains(key),
        )
    }

    /// Does what a button of a tunnel asks.
    fn act(&mut self, key: TunnelKey, action: TunnelAction, cx: &mut Context<Self>) {
        if action == TunnelAction::Remove {
            if let Some(id) = self.list.request_removal_of(&key) {
                let language = cx.global::<Preferences>().language;
                match saved::remove_tunnel(id, language) {
                    Ok(()) => cx.emit(TunnelsEvent::Removed(id)),
                    Err(problem) => self.problem = Some(problem),
                }
            }
            cx.notify();
            return;
        }
        self.choose(&key);
        match action {
            TunnelAction::Start => cx.emit(TunnelsEvent::Start(key)),
            TunnelAction::Stop => cx.emit(TunnelsEvent::Stop(key)),
            TunnelAction::Answer => cx.emit(TunnelsEvent::Answer(key)),
            TunnelAction::Edit => {
                if let TunnelKey::Saved(id) = key {
                    cx.emit(TunnelsEvent::Edit(id));
                }
            }
            TunnelAction::Remove => {}
        }
        cx.notify();
    }

    /// Does what the chosen tunnel offers first: answer, stop or start it; or
    /// another of its buttons when it has it.
    fn act_on(&mut self, wanted: Option<TunnelAction>, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let Some(entry) = self
            .entries(language)
            .into_iter()
            .find(|entry| entry.chosen)
        else {
            return;
        };
        let mut offered = entry.buttons.iter().map(|button| button.action);
        let action = match wanted {
            Some(wanted) => offered.find(|&action| action == wanted),
            None => offered.next(),
        };
        if let Some(action) = action {
            self.act(entry.key, action, cx);
        }
    }

    fn act_on_chosen(&mut self, cx: &mut Context<Self>) {
        self.act_on(None, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        match keystroke.key.as_str() {
            "up" => self.list.previous(),
            "down" => self.list.next(),
            "enter" => self.act_on_chosen(cx),
            "e" if command => self.act_on(Some(TunnelAction::Edit), cx),
            "backspace" | "delete" => self.act_on(Some(TunnelAction::Remove), cx),
            "escape" if self.list.armed() => self.list.withdraw(),
            "escape" => cx.emit(TunnelsEvent::Leave),
            // Left to the shortcuts of the window.
            _ if command => return,
            _ => {}
        }
        if let Some(rank) = self.list.selected() {
            self.scroll.scroll_to_item(rank);
        }
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
        cx.notify();
    }
}

impl TunnelsView {
    /// A tunnel of the list: a mark of where it stands, its name and buttons,
    /// then where it leads.
    fn card(rank: usize, entry: TunnelEntry, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = entry.key.clone();
        let light = appearance::colour(match entry.light {
            Light::Off => theme.muted(),
            Light::Opening | Light::Asking => theme.ansi[3],
            Light::Open => theme.ansi[2],
            Light::Failed => theme.ansi[1],
        });
        let buttons: Vec<_> = entry
            .buttons
            .into_iter()
            .map(|button| {
                let action = button.action;
                let drawing = match action {
                    TunnelAction::Start => Icon::Run,
                    TunnelAction::Stop => Icon::Close,
                    TunnelAction::Answer => Icon::Info,
                    TunnelAction::Edit => Icon::Edit,
                    TunnelAction::Remove => Icon::Remove,
                };
                let key = key.clone();
                side_view::button(
                    // Another action, or the same once armed, is another button:
                    // what it says is read anew.
                    (
                        "tunnel-button",
                        rank * 16 + action as usize * 2 + usize::from(button.armed),
                    ),
                    drawing,
                    button.tooltip,
                    button.armed,
                    theme,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    // Not a click on the card as well.
                    cx.stop_propagation();
                    view.act(key.clone(), action, cx);
                }))
            })
            .collect();
        div()
            .id(("tunnel", rank))
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .pl_2p5()
            .pr_1p5()
            .py_1p5()
            .rounded_lg()
            .border_1()
            .border_color(appearance::colour(if entry.chosen {
                theme.accent()
            } else {
                theme.border()
            }))
            .bg(appearance::colour(theme.chrome))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_none().size(px(8.0)).rounded_full().bg(light))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(SharedString::from(entry.title)),
                    )
                    .child(div().flex().flex_none().children(buttons)),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(appearance::colour(theme.muted()))
                    .child(SharedString::from(entry.detail)),
            )
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                view.list.choose(rank);
                if event.click_count() == 2 {
                    view.act_on_chosen(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for TunnelsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let muted = appearance::colour(theme.muted());
        let danger = appearance::colour(theme.ansi[1]);
        let language = cx.global::<Preferences>().language;
        let entries = self.entries(language);
        let empty = entries.is_empty().then(|| language.text(Text::NoTunnels));
        let cards: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(rank, entry)| Self::card(rank, entry, theme, cx))
            .collect();
        let new = side_view::button(
            "new-tunnel",
            Icon::New,
            language.text(Text::NewTunnelTitle).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(TunnelsEvent::New)));
        let close = side_view::button(
            "close-tunnels",
            Icon::Close,
            language.text(Text::Close).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(TunnelsEvent::Closed)));

        side_view::frame(theme)
            .track_focus(&self.focus)
            .key_context("Tunnels")
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            // Here, the shortcut of a new connection makes a new tunnel, and
            // the one closing a pane closes the panel.
            .on_action(cx.listener(|_, _: &QuickConnect, _, cx| cx.emit(TunnelsEvent::New)))
            .on_action(cx.listener(|_, _: &ClosePane, _, cx| cx.emit(TunnelsEvent::Closed)))
            .child(side_view::header(
                language.text(Text::TunnelsTitle),
                [new, close],
                theme,
            ))
            .children(self.problem.clone().map(|problem| {
                div()
                    .flex_none()
                    .px_3()
                    .pt_2()
                    .text_color(danger)
                    .child(SharedString::from(problem))
            }))
            .child(
                div()
                    .id("tunnel-rows")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_1p5()
                    .min_h_0()
                    .p_2()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(cards)
                    .children(empty.map(|empty| div().text_color(muted).child(empty))),
            )
            .child(side_view::keys(language.text(Text::TunnelKeys), theme))
    }
}
