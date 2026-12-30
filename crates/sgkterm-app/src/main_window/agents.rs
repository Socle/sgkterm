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

    /// Asks before commands of agents run without a click on the panes of a
    /// request.
    pub(super) fn ask_agent_trust(
        &mut self,
        panes: Vec<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = Dialog::trust_agent(cx.global::<Preferences>().language, &panes);
        self.show_draft(dialog, window, cx, move |main, _, role, window, cx| {
            main.dismiss(window, cx);
            if role == Role::Accept {
                let panes = panes.clone();
                cx.defer(move |cx| agents::trust(&panes, cx));
            }
        });
    }

    /// Said above the tabs as long as commands run without a click.
    pub(super) fn agent_trust_band(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Said on the tab concerned only.
        let (_, views) = self.shareable()?;
        let numbers: Vec<u32> = views
            .iter()
            .filter_map(|view| view.read(cx).agent_number)
            .collect();
        let (_, minutes) = agents::trusted(&numbers, cx)?;
        let trusted: Vec<u32> = numbers
            .iter()
            .copied()
            .filter(|&number| agents::trusts(number, cx))
            .collect();
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let band = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .bg(appearance::colour(theme.ansi[1]))
            .text_color(appearance::colour(theme.background))
            .text_size(px(13.0))
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(SharedString::from(language.runs_unasked(&trusted, minutes))),
            )
            .child(
                ui::button(
                    "agent-untrust",
                    language.text(Text::AskEachTime),
                    Look::Plain,
                    false,
                    theme,
                )
                .text_color(appearance::colour(theme.foreground))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let numbers = numbers.clone();
                    cx.defer(move |cx| agents::untrust(&numbers, cx));
                })),
            );
        Some(band.into_any_element())
    }

    /// What is asked of several panes of the tab shown, in one card below them.
    pub(super) fn agent_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, views) = self.shareable()?;
        views
            .iter()
            .find_map(|view| view.update(cx, |view, cx| view.agent_wide(window, cx)))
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
        let What::Open { servers: said } = &proposal.what else {
            return None;
        };
        let id = proposal.id;
        // The agent says names as the user does: the inventory is asked which
        // servers those are, and a click opens what is named here.
        let found = servers::catalog(cx).meant_all(said);
        let said = said.join(", ");
        let asked = |name: &str| format!("{} {}", language.asks_to_open(name), proposal.reason);
        let open = |label: String, rank: usize, names: Vec<String>, cx: &mut Context<Self>| {
            ui::button(("open-asked", rank), label, Look::Plain, false, theme)
                .text_color(appearance::colour(theme.foreground))
                .on_click(cx.listener(move |main, _, window, cx| {
                    main.open_asked(id, &names, window, cx);
                }))
        };
        let mut row = match found.as_slice() {
            [only] => {
                let label = language.text(Text::OpenAndShare).to_owned();
                line(asked(only)).child(open(label, 0, found.clone(), cx))
            }
            several => {
                let total = several.len();
                let mut row = line(format!(
                    "{} {}. {}",
                    language.asks_to_open(&said),
                    language.servers_match(several),
                    proposal.reason
                ))
                .child(open(
                    language.open_and_share_all(total),
                    0,
                    found.clone(),
                    cx,
                ));
                // One of them only, when they are few enough to be told apart.
                if total <= CHOICES {
                    for (rank, name) in several.iter().enumerate() {
                        row = row.child(open(name.clone(), rank + 1, vec![name.clone()], cx));
                    }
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

    /// Opens what an agent asked, several in one tab, and shares what was
    /// opened and nothing that was there before.
    fn open_asked(
        &mut self,
        id: u64,
        servers: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !agents::answerable(id, cx) {
            return;
        }
        let views = |main: &Self| -> Vec<(u64, Entity<TerminalView>)> {
            main.tabs
                .iter()
                .flat_map(|tab| tab.views().into_iter().map(|view| (tab.id, view)))
                .collect()
        };
        let before: Vec<Entity<TerminalView>> =
            views(self).into_iter().map(|(_, view)| view).collect();
        let opened = match servers {
            [only] => {
                let typed = Destination::new(only, "", "");
                self.open_destination(typed, Place::NewTab, window, cx)
            }
            several => self.open_servers(several.to_vec(), Place::NewTab, window, cx),
        };
        let state = match opened {
            Ok(()) => State::Accepted,
            Err(problem) => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.note(&problem, cx));
                }
                State::Failed
            }
        };
        for (tab, view) in views(self) {
            if !before.contains(&view) {
                self.share(tab, &[view], cx);
            }
        }
        cx.defer(move |cx| agents::settle(id, state, cx));
    }
}
