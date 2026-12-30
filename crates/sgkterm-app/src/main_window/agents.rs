// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sharing panes with agents, and what the window itself asks on their behalf.

use gpui::{AnyElement, Context, Entity, SharedString, Window, div, prelude::*, px};
use sgkterm_core::{
    agent::proposals::{State, What},
    dialog::{Dialog, Role},
    i18n::Text,
    recent::Destination,
    settings_page::Category,
};

use super::{MainWindow, panes::Place};
use crate::{
    agents, appearance,
    preferences::Preferences,
    servers,
    settings_view::Start,
    terminal_view::TerminalView,
    ui::{self, Look},
};

/// The servers offered at most for a name several are close to.
const CHOICES: usize = 6;

impl MainWindow {
    /// The panes of the tab of the focused one, with the number of the tab.
    fn shareable(&self) -> Option<(u64, Vec<Entity<TerminalView>>)> {
        let tab = self.tabs.active().filter(|_| !self.at_home)?;
        Some((tab.id, tab.views()))
    }

    /// Shares the focused pane or the whole tab, or ends it. The first time, the
    /// user is told what that means and asked.
    pub(super) fn toggle_share(
        &mut self,
        whole_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, mut views)) = self.shareable() else {
            return;
        };
        if !whole_tab {
            let Some(view) = self.active_view() else {
                return;
            };
            views = vec![view];
        }
        let all_shared = views
            .iter()
            .filter(|view| !view.read(cx).is_empty_pane())
            .all(|view| view.read(cx).agent_number.is_some());
        if all_shared {
            for view in &views {
                agents::unshare(view, cx);
            }
            return;
        }
        if agents::settings(cx).enabled {
            self.share(tab, &views, cx);
            return;
        }
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::allow_agents(language);
        self.show_draft(dialog, window, cx, move |main, _, role, window, cx| {
            main.dismiss(window, cx);
            if role != Role::Accept {
                return;
            }
            let mut settings = agents::settings(cx);
            settings.enabled = true;
            if agents::keep(settings, cx).is_err() {
                return;
            }
            main.share(tab, &views, cx);
            // Where the agents found on this computer are connected.
            main.open_settings(Start::Category(Category::Agents), window, cx);
        });
    }

    fn share(&mut self, tab: u64, views: &[Entity<TerminalView>], cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        for view in views {
            if view.read(cx).is_empty_pane() {
                continue;
            }
            if !agents::share(view, tab, cx) {
                view.update(cx, |view, cx| {
                    view.announce(language.text(Text::NeverShareable), cx);
                });
            }
        }
        cx.notify();
    }

    /// Hands the selected text to the agent.
    pub(super) fn selection_to_agent(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.active_view() else {
            return;
        };
        if !agents::settings(cx).enabled {
            return;
        }
        let Some(text) = view.read(cx).terminal.selected_text() else {
            return;
        };
        agents::give_selection(text, cx);
        let language = cx.global::<Preferences>().language;
        view.update(cx, |view, cx| {
            view.note(language.text(Text::GivenToAgent), cx)
        });
    }

    /// What is asked above the tabs: to let a client in, or to open a server.
    pub(super) fn agent_banner(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let (background, text) = theme.banner();
        let button = |id: &'static str, label: Text| {
            ui::button(id, language.text(label), Look::Plain, false, theme)
                .text_color(appearance::colour(theme.foreground))
        };
        let line = |said: String| {
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(appearance::colour(background))
                .text_color(appearance::colour(text))
                .text_size(px(13.0))
                .on_any_mouse_down(|_, window, _| window.prevent_default())
                .child(div().flex_1().min_w_0().child(SharedString::from(said)))
        };
        if let Some(client) = agents::asking(cx) {
            return Some(
                line(language.let_client_in(&client))
                    .child(button("let-in", Text::AllowAgents).on_click(cx.listener(
                        |_, _, _, cx| {
                            cx.defer(|cx| agents::let_in(true, cx));
                        },
                    )))
                    .child(button("keep-out", Text::RefuseRequest).on_click(
                        cx.listener(|_, _, _, cx| cx.defer(|cx| agents::let_in(false, cx))),
                    ))
                    .into_any_element(),
            );
        }
        let proposal = agents::pending_open(cx)?;
        let What::Open { server } = &proposal.what else {
            return None;
        };
        let id = proposal.id;
        // The agent says a name as the user does: the inventory is asked which
        // server that is, and a click opens what is named here.
        let mut found = servers::catalog(cx).meant(server);
        if found.is_empty() {
            found.push(server.clone());
        }
        let asked = |name: &str| format!("{} {}", language.asks_to_open(name), proposal.reason);
        let mut row = match found.as_slice() {
            [only] => {
                let only = only.clone();
                line(asked(&only)).child(button("open-asked", Text::OpenAndShare).on_click(
                    cx.listener(move |main, _, window, cx| main.open_asked(id, &only, window, cx)),
                ))
            }
            several => {
                let said = format!(
                    "{} {}",
                    asked(server),
                    language.servers_close(several.len())
                );
                let mut row = line(said);
                // More than these is a name to make precise.
                for (rank, name) in several.iter().take(CHOICES).enumerate() {
                    let name = name.clone();
                    row = row.child(
                        ui::button(
                            ("open-asked", rank),
                            name.clone(),
                            Look::Plain,
                            false,
                            theme,
                        )
                        .text_color(appearance::colour(theme.foreground))
                        .on_click(cx.listener(
                            move |main, _, window, cx| main.open_asked(id, &name, window, cx),
                        )),
                    );
                }
                row
            }
        };
        row = row.child(
            button("refuse-open", Text::RefuseRequest).on_click(cx.listener(move |_, _, _, cx| {
                cx.defer(move |cx| agents::settle(id, State::Refused, cx));
            })),
        );
        Some(row.into_any_element())
    }

    fn open_asked(&mut self, id: u64, server: &str, window: &mut Window, cx: &mut Context<Self>) {
        let typed = Destination::new(server, "", "");
        let opened = self.open_destination(typed, Place::NewTab, window, cx);
        let state = match opened {
            Ok(()) => State::Accepted,
            Err(problem) => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.note(&problem, cx));
                }
                State::Failed
            }
        };
        if state == State::Accepted
            && let Some((tab, _)) = self.shareable()
            && let Some(view) = self.active_view()
        {
            self.share(tab, &[view], cx);
        }
        cx.defer(move |cx| agents::settle(id, state, cx));
    }
}
