// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tunnels running, whatever is shown: starting and stopping them, and
//! asking what their connections need.

use std::collections::HashMap;

use gpui::{Context, Task, Window, prelude::*};
use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Text,
    origin::Origin,
    session::{Session, SessionEvent},
    side::Side,
    ssh::{Answer, Question, TunnelRequest, tunnel},
    tunnel_list::{Offered, offered},
    tunnels::{Activity, State, TunnelKey, exposed_address},
    vault::VaultState,
};

use super::{MainWindow, Overlay, side::SidePanel};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    saved,
    secrets::Secrets,
    servers,
    tunnels_view::{Doing, TunnelsEvent, TunnelsView},
    vault_view::{GateEvent, VaultGate},
};

/// A tunnel started, until it is started again or removed.
struct Running {
    /// Dropped, and so closed, once stopped or over.
    session: Option<Session>,
    activity: Activity,
    /// What its connection waits for.
    question: Option<(u64, Question)>,
    /// Tells this start from the earlier ones of the same tunnel.
    start: u64,
    _reading: Task<()>,
}

/// The tunnels of the window.
#[derive(Default)]
pub struct Tunnels {
    running: HashMap<TunnelKey, Running>,
    started: u64,
    /// The question for which the vault was proposed last.
    proposed: Option<(TunnelKey, u64)>,
}

impl Tunnels {
    /// How many are open or opening.
    pub fn active(&self) -> usize {
        self.running
            .values()
            .filter(|running| running.activity.is_active())
            .count()
    }

    /// Whether one waits for an answer.
    pub fn asking(&self) -> bool {
        self.running
            .values()
            .any(|running| running.question.is_some())
    }

    fn doing(&self) -> Doing {
        Doing {
            activity: self
                .running
                .iter()
                .map(|(key, running)| (key.clone(), running.activity.clone()))
                .collect(),
            asking: self
                .running
                .iter()
                .filter(|(_, running)| running.question.is_some())
                .map(|(key, _)| key.clone())
                .collect(),
        }
    }
}

impl MainWindow {
    /// The tunnels saved and those of the configuration, with what prevented
    /// reading some.
    pub(super) fn offered_tunnels(&self, cx: &Context<Self>) -> (Vec<Offered>, Option<String>) {
        let language = cx.global::<Preferences>().language;
        let (kept, mut problem) = match saved::tunnels(language) {
            Ok(kept) => (kept, None),
            Err(problem) => (Default::default(), Some(problem)),
        };
        let config = match servers::defaults(cx) {
            Ok(defaults) => defaults.config,
            Err(error) => {
                problem.get_or_insert(language.route_error(&error));
                Default::default()
            }
        };
        (offered(&kept, &config), problem)
    }

    /// Shows the panel of the tunnels, on one of them when given, and gives it
    /// the keyboard.
    pub(super) fn show_tunnels(
        &mut self,
        chosen: Option<TunnelKey>,
        problem: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.overlay, Some(Overlay::Themes(_))) {
            return;
        }
        let (items, unread) = self.offered_tunnels(cx);
        let doing = self.tunnels.doing();
        let problem = problem.or(unread);
        if let Some(SidePanel::Tunnels { view, question }) = &mut self.side {
            // A question left is still asked by its tunnel.
            *question = None;
            view.update(cx, |view, cx| {
                view.show(items, doing, problem);
                if let Some(key) = &chosen {
                    view.choose(key);
                }
                cx.notify();
            });
        } else {
            let view = cx.new(|cx| TunnelsView::new(items, doing, problem, cx));
            if let Some(key) = chosen {
                view.update(cx, |view, _| view.choose(&key));
            }
            cx.subscribe_in(&view, window, |main, _, event, window, cx| match event {
                TunnelsEvent::Closed => main.close_side(window, cx),
                TunnelsEvent::Leave => main.focus_active(window, cx),
                TunnelsEvent::Start(key) => main.start_tunnel(key.clone(), false, window, cx),
                TunnelsEvent::Stop(key) => {
                    main.stop_tunnel(key);
                    main.tunnels_changed(cx);
                }
                TunnelsEvent::Answer(key) => main.ask_for_tunnel(key.clone(), window, cx),
                TunnelsEvent::New => main.write_tunnel(None, window, cx),
                TunnelsEvent::Edit(id) => main.write_tunnel(Some(*id), window, cx),
                TunnelsEvent::Removed(id) => {
                    let key = TunnelKey::Saved(*id);
                    main.tunnels.running.remove(&key);
                    main.show_tunnels(None, None, window, cx);
                }
            })
            .detach();
            self.side = Some(SidePanel::Tunnels {
                view,
                question: None,
            });
        }
        self.focus_side(window, cx);
    }

    /// Has the panel follow the tunnels.
    fn tunnels_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(SidePanel::Tunnels { view, .. }) = &self.side {
            let doing = self.tunnels.doing();
            view.update(cx, |view, cx| view.follow(doing, cx));
        }
        cx.notify();
    }

    /// The form of a tunnel, then the list again.
    fn write_tunnel(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        // A file that cannot be read is said on the list, and left alone.
        let Ok(kept) = saved::tunnels(language) else {
            return;
        };
        let dialog = Dialog::tunnel_form(language, id, &kept);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let chosen = id.map(TunnelKey::Saved);
            if *role != Role::Accept {
                main.show_tunnels(chosen, None, window, cx);
                return;
            }
            let written = servers::defaults(cx)
                .map_err(|error| language.route_error(&error))
                .and_then(|defaults| {
                    // Read anew: only this tunnel is changed.
                    let mut kept = saved::tunnels(language)?;
                    let done = dialog.update(cx, |view, cx| {
                        cx.notify();
                        view.dialog.save_tunnel(language, &mut kept, &defaults)
                    });
                    if done {
                        saved::write_tunnels(&kept, language)?;
                    }
                    Ok(done)
                });
            match written {
                Ok(true) => {
                    // What it did before no longer describes it.
                    if let Some(key) = &chosen {
                        main.tunnels.running.remove(key);
                    }
                    main.show_tunnels(chosen, None, window, cx);
                }
                Ok(false) => {}
                Err(problem) => dialog.update(cx, |view, cx| {
                    view.dialog.error = Some(problem);
                    cx.notify();
                }),
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// Opens a tunnel, after asking when it listens beyond the computer it
    /// listens on.
    fn start_tunnel(
        &mut self,
        key: TunnelKey,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let (items, _) = self.offered_tunnels(cx);
        let Some(item) = items.into_iter().find(|item| item.key == key) else {
            self.show_tunnels(None, None, window, cx);
            return;
        };
        let forward = item.tunnel.forward;
        if !confirmed && let Some(address) = exposed_address(&forward) {
            let dialog = Dialog::expose_tunnel(language, address);
            let dialog = cx.new(|cx| DialogView::new(dialog, cx));
            cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
                let DialogEvent::Chosen(role) = event;
                if *role == Role::Accept {
                    main.show_tunnels(Some(key.clone()), None, window, cx);
                    main.start_tunnel(key.clone(), true, window, cx);
                } else {
                    main.show_tunnels(Some(key.clone()), None, window, cx);
                }
            })
            .detach();
            self.show(Overlay::Form(dialog), window, cx);
            return;
        }
        let origin: Origin = item.tunnel.origin;
        let connection = servers::defaults(cx)
            .map_err(|error| language.route_error(&error))
            .and_then(|defaults| {
                origin
                    .destination(&defaults.catalog)
                    .map_err(|gone| language.server_gone(&gone.0))
            })
            .and_then(|typed| match typed {
                Some(typed) => self.connection(&typed, cx),
                None => Err(language.text(Text::NoHomeFolder).to_owned()),
            });
        let (request, _) = match connection {
            Ok(connection) => connection,
            Err(problem) => {
                self.show_tunnels(Some(key), Some(problem), window, cx);
                return;
            }
        };
        let session = tunnel(TunnelRequest::new(request, forward));
        self.tunnels.started += 1;
        let start = self.tunnels.started;
        let events = session.events().clone();
        let read = key.clone();
        let reading = cx.spawn_in(window, async move |main, cx| {
            while let Ok(event) = events.recv().await {
                let followed = main.update_in(cx, |main, window, cx| {
                    main.tunnel_said(&read, start, event, window, cx);
                });
                if followed.is_err() {
                    break;
                }
            }
        });
        self.tunnels.running.insert(
            key,
            Running {
                session: Some(session),
                activity: Activity::default(),
                question: None,
                start,
                _reading: reading,
            },
        );
        self.tunnels_changed(cx);
    }

    fn stop_tunnel(&mut self, key: &TunnelKey) {
        if let Some(running) = self.tunnels.running.get_mut(key) {
            // Closing the session closes the tunnel.
            running.session = None;
            running.question = None;
            running.activity.state = State::Stopped;
            // Whatever it still says no longer counts.
            running.start = 0;
        }
    }

    fn tunnel_said(
        &mut self,
        key: &TunnelKey,
        start: u64,
        event: SessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = self.tunnels.running.get_mut(key) else {
            return;
        };
        if running.start != start {
            return;
        }
        let changed = running.activity.follow(&event);
        match event {
            SessionEvent::Question { id, question } => {
                running.question = Some((id, question));
                self.tunnels_changed(cx);
                // The vault may have been opened while this was on its way.
                self.tunnels_take_vault(window, cx);
                // Asked at once of who is on the panel only: popping up while a
                // terminal has the keyboard, it would take what is being typed.
                let waits = self.tunnels.running.get(key);
                if waits.is_some_and(|running| running.question.is_none()) {
                    return;
                }
                let panel = self.open_side() == Some(Side::Tunnels);
                if panel && self.overlay.is_none() && self.side_has_keyboard(window, cx) {
                    self.ask_for_tunnel(key.clone(), window, cx);
                }
                return;
            }
            SessionEvent::Closed(_) => {
                running.session = None;
                running.question = None;
                self.drop_question(key, window, cx);
            }
            SessionEvent::Progress(_)
            | SessionEvent::Output(_)
            | SessionEvent::Summary { .. }
            | SessionEvent::Folder { .. }
            | SessionEvent::Transfer { .. } => {}
        }
        if changed {
            self.tunnels_changed(cx);
        }
    }

    /// Takes away the question of a tunnel that no longer asks it.
    fn drop_question(&mut self, key: &TunnelKey, window: &mut Window, cx: &mut Context<Self>) {
        let had_keyboard = self.side_has_keyboard(window, cx);
        if let Some(SidePanel::Tunnels { question, .. }) = &mut self.side
            && question.as_ref().is_some_and(|(asking, _)| asking == key)
        {
            *question = None;
            if had_keyboard {
                self.focus_side(window, cx);
            }
        }
    }

    fn answer_tunnel(&mut self, key: &TunnelKey, id: u64, answer: Answer) {
        if let Some(running) = self.tunnels.running.get_mut(key)
            && running
                .question
                .as_ref()
                .is_some_and(|(asked, _)| *asked == id)
        {
            running.question = None;
            if let Some(session) = &running.session {
                session.answer(id, answer);
            }
        }
    }

    /// Answers the tunnels waiting for the vault, once it is open.
    pub(super) fn tunnels_take_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Secrets>().state() != VaultState::Open {
            return;
        }
        let waiting: Vec<(TunnelKey, u64)> = self
            .tunnels
            .running
            .iter()
            .filter_map(|(key, running)| {
                let (id, asked) = running.question.as_ref()?;
                asked.proposes_vault().then(|| (key.clone(), *id))
            })
            .collect();
        for (key, id) in waiting {
            // What was started to be typed is left alone.
            let typing = match &self.side {
                Some(SidePanel::Tunnels {
                    question: Some((asking, dialog)),
                    ..
                }) if *asking == key => {
                    let fields = &dialog.read(cx).dialog.fields;
                    fields.iter().any(|field| !field.input.text().is_empty())
                }
                _ => false,
            };
            if !typing {
                self.answer_tunnel(&key, id, Answer::VaultOpened);
                self.drop_question(&key, window, cx);
                self.tunnels_changed(cx);
            }
        }
    }

    /// Shows the question of a tunnel on the panel, over the list.
    fn ask_for_tunnel(&mut self, key: TunnelKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, asked)) = self
            .tunnels
            .running
            .get(&key)
            .and_then(|running| running.question.clone())
        else {
            return;
        };
        self.show_tunnels(Some(key.clone()), None, window, cx);
        let language = cx.global::<Preferences>().language;
        let mut dialog = Dialog::question(language, &asked);
        let (items, _) = self.offered_tunnels(cx);
        if let Some(item) = items.iter().find(|item| item.key == key) {
            // Which tunnel asks is said first.
            let asking = language.tunnel_asking(&item.tunnel.name);
            dialog.body.insert(0, asking);
        }
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        let asking = key.clone();
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role == Role::Vault {
                main.open_vault_for_tunnel(asking.clone(), id, None, false, window, cx);
                return;
            }
            // A secret to be kept waits for the vault.
            if dialog.read(cx).dialog.needs_vault(*role) {
                let typed = Some(dialog.clone());
                main.open_vault_for_tunnel(asking.clone(), id, typed, false, window, cx);
                return;
            }
            let answer = dialog.update(cx, |view, _| view.dialog.answer(*role));
            main.answer_tunnel(&asking, id, answer);
            main.show_tunnels(Some(asking.clone()), None, window, cx);
        })
        .detach();
        if let Some(SidePanel::Tunnels { question, .. }) = &mut self.side {
            *question = Some((key.clone(), dialog));
        }
        self.focus_side(window, cx);
        // Once: giving up comes back here, to the question alone.
        let proposed = Some((key.clone(), id));
        let secrets = cx.global::<Secrets>();
        if asked.proposes_vault()
            && !secrets.proposing()
            && secrets.state() == VaultState::Locked
            && self.tunnels.proposed != proposed
        {
            self.tunnels.proposed = proposed;
            self.open_vault_for_tunnel(key, id, None, true, window, cx);
        }
    }

    fn open_vault_for_tunnel(
        &mut self,
        key: TunnelKey,
        id: u64,
        typed: Option<gpui::Entity<DialogView>>,
        at_once: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gate = cx.new(|cx| {
            if at_once {
                VaultGate::at_prompt(window, cx)
            } else {
                VaultGate::new(window, cx)
            }
        });
        if at_once {
            let shown = gate.downgrade().into();
            cx.global_mut::<Secrets>().proposal = Some(shown);
        }
        cx.subscribe_in(&gate, window, move |main, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            if at_once {
                let secrets = cx.global_mut::<Secrets>();
                secrets.proposal = None;
                if !*done {
                    secrets.declined = Some(std::time::Instant::now());
                }
            }
            if *done && at_once {
                main.tunnels_take_vault(window, cx);
                main.show_tunnels(Some(key.clone()), None, window, cx);
            } else if *done {
                let answer = typed.as_ref().map_or(Answer::UseVault, |dialog| {
                    dialog.update(cx, |view, _| view.dialog.answer(Role::Accept))
                });
                main.answer_tunnel(&key, id, answer);
                main.show_tunnels(Some(key.clone()), None, window, cx);
            } else {
                // Giving up returns to the question.
                main.ask_for_tunnel(key.clone(), window, cx);
            }
        })
        .detach();
        self.show(Overlay::Gate(gate), window, cx);
    }
}
