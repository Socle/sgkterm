// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Synchronized input on screen: the core says who receives, this applies it.

use gpui::{AnyElement, App, Context, Entity, SharedString, Window, div, prelude::*, px};
use sgkterm_core::{
    arrangement::PaneId,
    dialog::{Dialog, Role},
    i18n::Text,
    password_prompt::to_fill,
    ssh::destination_as,
    sync::{Inclusion, Pane, Synchronized, Typed, mixed_prompts, propose},
};

use super::{MainWindow, Overlay, panes::Tab};
use crate::{
    Preferences, appearance,
    dialog_view::{DialogEvent, DialogView},
    secrets::Secrets,
    servers,
    terminal_view::TerminalView,
};

/// The synchronized input of the window.
pub struct Sync {
    on: Option<Synchronized<u64, PaneId>>,
    /// The sleeps of the computer already taken into account.
    sleeps: u64,
}

impl Sync {
    pub fn new(cx: &App) -> Self {
        Self {
            on: None,
            sleeps: cx.global::<Secrets>().sleeps(),
        }
    }

    /// Whether a tab is synchronized.
    pub fn is_on(&self, tab: &Tab) -> bool {
        self.on.as_ref().is_some_and(|on| on.is_on(&tab.id))
    }
}

/// The panes of a tab as synchronized input sees them.
pub(super) fn states(tab: &Tab, cx: &App) -> Vec<Pane<PaneId>> {
    tab.panes
        .panes()
        .map(|(id, view)| {
            let view = view.read(cx);
            Pane {
                id,
                ready: view.can_synchronize(),
                sensitive: view.sensitive,
            }
        })
        .collect()
}

/// The names of some panes of a tab, as they were opened.
pub(super) fn names(tab: &Tab, panes: &[PaneId], cx: &App) -> Vec<String> {
    panes
        .iter()
        .filter_map(|&pane| tab.panes.get(pane))
        .map(|view| view.read(cx).name().to_owned())
        .collect()
}

impl MainWindow {
    /// Whether what is shown is a tab whose input is synchronized.
    pub(super) fn synchronizing(&self) -> bool {
        let shown = self.tabs.active().filter(|_| !self.at_home);
        shown.is_some_and(|tab| self.sync.is_on(tab))
    }

    /// Ends synchronized input when another tab is shown or the computer slept,
    /// lets go of the panes that cannot receive, and has each terminal know
    /// whether it takes part.
    pub(super) fn refresh_sync(&mut self, cx: &mut Context<Self>) {
        let sleeps = cx.global::<Secrets>().sleeps();
        if std::mem::replace(&mut self.sync.sleeps, sleeps) != sleeps {
            self.sync.on = None;
        }
        // Nothing is repeated to terminals out of sight.
        if self.at_home {
            self.sync.on = None;
        }
        if let Some(mut on) = self.sync.on.take()
            && let Some(tab) = self.tabs.active().filter(|tab| on.is_on(&tab.id))
        {
            on.follow(&states(tab, cx));
            self.sync.on = Some(on).filter(|on| !on.is_empty());
        }
        // Each view with whether its tab is synchronized and it takes part.
        let marked: Vec<(Entity<TerminalView>, bool, bool)> = self
            .tabs
            .iter()
            .flat_map(|tab| {
                let on = self.sync.on.as_ref().filter(|on| on.is_on(&tab.id));
                tab.panes.panes().map(move |(id, view)| {
                    let takes_part = on.is_some_and(|on| on.participates(id));
                    (view.clone(), on.is_some(), takes_part)
                })
            })
            .collect();
        for (view, tab_synchronized, synchronized) in marked {
            view.update(cx, |view, _| {
                view.tab_synchronized = tab_synchronized;
                view.synchronized = synchronized;
            });
        }
        cx.notify();
    }

    /// Says again which sessions are on sensitive servers, and which are offered
    /// passwords, after the inventory changed.
    pub(super) fn look_for_sensitive(&mut self, cx: &mut Context<Self>) {
        let Ok(defaults) = servers::defaults(cx) else {
            return;
        };
        for view in self.tabs.iter().flat_map(Tab::views).collect::<Vec<_>>() {
            let typed = view.read(cx).origin.destination(&defaults.catalog);
            // A server that can no longer be designated keeps what it was.
            let Ok(Some(typed)) = typed else {
                continue;
            };
            let identity = typed.identity.as_deref();
            if let Ok(opening) =
                destination_as(&typed.server, &typed.jumps, &typed.key, identity, &defaults)
            {
                view.update(cx, |view, cx| {
                    view.sensitive = opening.sensitive;
                    // So that a setting changed applies without reconnecting.
                    view.set_fill_passwords(opening.fill_passwords, cx);
                });
            }
        }
        self.refresh_sync(cx);
    }

    pub(super) fn note_active(&mut self, text: Text, cx: &mut Context<Self>) {
        let message = cx.global::<Preferences>().language.text(text);
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| view.note(message, cx));
        }
    }

    /// Asks which of some sensitive panes of a tab take part, then hands them.
    fn ask_about_sensitive(
        &mut self,
        sensitive: Vec<PaneId>,
        then: impl Fn(&mut Self, &[PaneId], &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let asked = tab.id;
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::sync_sensitive(language, &names(tab, &sensitive, cx));
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.overlay = None;
            // Only for the tab the question was about, still shown.
            if *role == Role::Accept && main.tabs.active().is_some_and(|tab| tab.id == asked) {
                let toggles = &dialog.read(cx).dialog.toggles;
                let ticked: Vec<PaneId> = sensitive
                    .iter()
                    .zip(toggles)
                    .filter(|(_, toggle)| toggle.on)
                    .map(|(&pane, _)| pane)
                    .collect();
                then(main, &ticked, cx);
            }
            main.focus_active(window, cx);
        })
        .detach();
        self.show(Overlay::Sync(dialog), window, cx);
    }

    /// Starts or stops synchronized input in the tab shown.
    pub(super) fn toggle_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.at_home {
            return;
        }
        self.refresh_sync(cx);
        if self.sync.on.take().is_some() {
            self.refresh_sync(cx);
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let Some(proposal) = propose(&states(tab, cx)) else {
            self.note_active(Text::SyncNeedsPanes, cx);
            return;
        };
        if proposal.sensitive.is_empty() {
            self.sync.on = Synchronized::start(tab.id, proposal, &[]);
            self.refresh_sync(cx);
            return;
        }
        self.ask_about_sensitive(
            proposal.sensitive,
            |main, confirmed, cx| {
                // What is ready may have changed while the question was asked.
                if let Some(tab) = main.tabs.active()
                    && let Some(proposal) = propose(&states(tab, cx))
                {
                    main.sync.on = Synchronized::start(tab.id, proposal, confirmed);
                    main.refresh_sync(cx);
                }
            },
            window,
            cx,
        );
    }

    /// Takes the focused pane in or out of synchronized input.
    pub(super) fn toggle_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.at_home {
            return;
        }
        self.refresh_sync(cx);
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let focused = tab.panes.focused();
        let panes = states(tab, cx);
        let state = panes.into_iter().find(|pane| pane.id == focused);
        let (Some(on), Some(state)) = (self.sync.on.as_mut(), state) else {
            return;
        };
        if on.participates(focused) {
            on.exclude(focused);
        } else {
            match on.include(state) {
                Inclusion::Done => {}
                Inclusion::NotReady => self.note_active(Text::PaneNotReady, cx),
                Inclusion::Confirm => {
                    self.ask_about_sensitive(
                        vec![focused],
                        |main, confirmed, cx| {
                            let Some(tab) = main.tabs.active() else {
                                return;
                            };
                            let ready = states(tab, cx)
                                .into_iter()
                                .find(|pane| confirmed.contains(&pane.id));
                            if let (Some(on), Some(pane)) = (main.sync.on.as_mut(), ready) {
                                on.confirm(pane);
                                main.refresh_sync(cx);
                            }
                        },
                        window,
                        cx,
                    );
                    return;
                }
            }
        }
        self.refresh_sync(cx);
    }

    /// Delivers what was typed in a terminal to those the core designates,
    /// after asking when it holds several lines for synchronized panes.
    pub(super) fn typed(
        &mut self,
        view: &Entity<TerminalView>,
        typed: Typed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_sync(cx);
        let Some(tab) = self.tabs.active() else {
            return view.update(cx, |view, cx| view.deliver(&typed, cx));
        };
        let panes = states(tab, cx);
        let pane = tab.panes.find(|own| own == view);
        let (Some(on), Some(pane)) = (self.sync.on.as_mut(), pane) else {
            return self.alone(view, typed, window, cx);
        };
        let recipients = on.recipients(pane, &panes);
        if on.participates(pane) && typed.lines().is_some() {
            self.confirm_paste(typed, recipients, window, cx);
        } else if recipients == [pane] {
            self.alone(view, typed, window, cx);
        } else {
            self.deliver(&typed, &recipients, cx);
        }
    }

    /// Delivers to one terminal what was typed in it, after asking when it is a
    /// paste that would run before being read.
    fn alone(
        &mut self,
        view: &Entity<TerminalView>,
        typed: Typed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view.read(cx).runs_unread(&typed).is_none() {
            return view.update(cx, |view, cx| view.deliver(&typed, cx));
        }
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::paste(language, typed.text().unwrap_or_default());
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        let view = view.clone();
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.overlay = None;
            main.focus_active(window, cx);
            if *role == Role::Accept {
                view.update(cx, |view, cx| view.deliver(&typed, cx));
            }
        })
        .detach();
        self.show(Overlay::Sync(dialog), window, cx);
    }

    /// The user validated, in `asking`, the password it proposes: so does each
    /// participant proposing one, with its own.
    pub(super) fn fill_each(&mut self, asking: &Entity<TerminalView>, cx: &mut Context<Self>) {
        let together = self.tabs.active().and_then(|tab| {
            let on = self.sync.on.as_ref().filter(|on| on.is_on(&tab.id))?;
            let pane = tab.panes.find(|own| own == asking)?;
            on.participates(pane).then(|| {
                to_fill(
                    tab.panes
                        .panes()
                        .filter(|&(id, _)| on.participates(id))
                        .map(|(_, view)| (view.clone(), view.read(cx).offered())),
                )
            })
        });
        for view in together.unwrap_or_else(|| vec![asking.clone()]) {
            view.update(cx, |view, cx| view.fill_password(cx));
        }
    }

    pub(super) fn deliver(&mut self, typed: &Typed, recipients: &[PaneId], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let views: Vec<_> = recipients
            .iter()
            .filter_map(|&pane| tab.panes.get(pane).cloned())
            .collect();
        for view in views {
            view.update(cx, |view, cx| view.deliver(typed, cx));
        }
    }

    fn confirm_paste(
        &mut self,
        typed: Typed,
        recipients: Vec<PaneId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let asked = tab.id;
        let sensitive: Vec<PaneId> = states(tab, cx)
            .iter()
            .filter(|pane| pane.sensitive && recipients.contains(&pane.id))
            .map(|pane| pane.id)
            .collect();
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::sync_paste(
            language,
            typed.text().unwrap_or_default(),
            recipients.len(),
            &names(tab, &sensitive, cx),
        );
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.overlay = None;
            main.focus_active(window, cx);
            if *role != Role::Accept {
                return;
            }
            // To those the question counted that still take part: none was
            // added, and synchronized input may have ended meanwhile.
            let Some(tab) = main.tabs.active().filter(|tab| tab.id == asked) else {
                return;
            };
            let panes = states(tab, cx);
            let Some(on) = main.sync.on.as_mut() else {
                return;
            };
            on.follow(&panes);
            let still: Vec<PaneId> = recipients
                .iter()
                .copied()
                .filter(|&pane| on.participates(pane))
                .collect();
            main.deliver(&typed, &still, cx);
        })
        .detach();
        self.show(Overlay::Sync(dialog), window, cx);
    }

    /// The panes of the tab shown that would receive what goes to the focused
    /// one, and whether they do so together.
    pub(super) fn receiving(&mut self, cx: &mut Context<Self>) -> Option<(Vec<PaneId>, bool)> {
        self.refresh_sync(cx);
        let tab = self.tabs.active()?;
        let focused = tab.panes.focused();
        let panes = states(tab, cx);
        let ready = panes.iter().any(|pane| pane.id == focused && pane.ready);
        if !ready {
            return None;
        }
        Some(match self.sync.on.as_mut() {
            Some(on) => {
                let recipients = on.recipients(focused, &panes);
                (recipients, on.participates(focused))
            }
            None => (vec![focused], false),
        })
    }

    /// What stays in sight while the tab shown is synchronized.
    pub(super) fn sync_banner(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.tabs.active()?;
        let on = self.sync.on.as_ref().filter(|on| on.is_on(&tab.id))?;
        let theme = appearance::interface(window.appearance(), cx);
        let (background, text) = theme.banner();
        let language = cx.global::<Preferences>().language;
        let at_prompt: Vec<bool> = states(tab, cx)
            .iter()
            .filter(|pane| on.participates(pane.id))
            .filter_map(|pane| tab.panes.get(pane.id))
            .map(|view| view.read(cx).at_password_prompt())
            .collect();
        let said = if mixed_prompts(at_prompt.iter().copied()) {
            let waiting = at_prompt.iter().filter(|&&waits| waits).count();
            format!(
                "⚠ {}",
                language.sync_mixed_prompts(waiting, at_prompt.len())
            )
        } else {
            format!("⇉ {}", language.sync_banner(on.len()))
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(appearance::colour(background))
                .text_color(appearance::colour(text))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::BOLD)
                .on_any_mouse_down(|_, window, _| window.prevent_default())
                .child(div().flex_1().min_w_0().child(SharedString::from(said)))
                .child(
                    div()
                        .id("stop-sync")
                        .flex_none()
                        .px_2()
                        .rounded_sm()
                        .border_1()
                        .border_color(appearance::colour(text))
                        .child(SharedString::from(language.text(Text::StopSync)))
                        .on_click(cx.listener(|main, _, window, cx| {
                            main.toggle_sync(window, cx);
                        })),
                )
                .into_any_element(),
        )
    }
}
