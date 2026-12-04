// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeping the files alike on several computers, through a shared folder.
//!
//! By itself, once asked: what changes here is sent while the application runs;
//! what comes is received at the next start, so that nothing held in memory
//! overwrites it.

use std::{path::PathBuf, time::Duration};

use gpui::{Context, Window, prelude::*};
use sgkterm_core::{
    dialog::SyncForm,
    dialog::{Dialog, Role},
    file_sync::{self, Dataset, Done, Moment, Outcome, Prepared, Resolution, SyncError},
    i18n::Text,
    vault::Cost,
};

use super::{MainWindow, Overlay};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    preferences,
};

/// How often what changed here is looked for.
const EVERY: Duration = Duration::from_secs(5);

/// What the synchronisation done alone remembers while the application runs.
#[derive(Default)]
pub(super) struct Alone {
    /// A synchronisation asked for is under way.
    busy: bool,
    /// Files were received and not read yet: what is held in memory must not be
    /// sent over them.
    paused: bool,
    /// What was already said, not to be said again every few seconds.
    waiting: Vec<Dataset>,
    conflicts: Vec<Dataset>,
    unreadable: Vec<Dataset>,
    refused: bool,
}

impl MainWindow {
    /// Looks every few seconds for what is to be synchronised, when asked to go
    /// on alone.
    pub(super) fn watch_synchronisation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = preferences::folder() else {
            return;
        };
        cx.spawn_in(window, async move |main, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let Ok(free) = main.update(cx, |main, _| !main.alone.busy && !main.alone.paused)
                else {
                    return;
                };
                if !free {
                    continue;
                }
                let folder = own.clone();
                let outcome = cx
                    .background_executor()
                    .spawn(async move { file_sync::pass_over(&folder, Moment::Running) })
                    .await;
                if main
                    .update_in(cx, |main, window, cx| {
                        main.tell_alone(&own, outcome, window, cx)
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }

    /// Says what a synchronisation done alone could not do by itself, once, and
    /// never over a dialog already open.
    fn tell_alone(
        &mut self,
        own: &std::path::Path,
        outcome: Result<Outcome, SyncError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() || self.alone.busy {
            return;
        }
        match outcome {
            Ok(outcome) => {
                self.alone.refused = false;
                if !outcome.unreadable.is_empty() && outcome.unreadable != self.alone.unreadable {
                    self.alone.unreadable = outcome.unreadable;
                    self.tell_unreadable(window, cx);
                } else if !outcome.conflicts.is_empty() && outcome.conflicts != self.alone.conflicts
                {
                    self.alone.conflicts = outcome.conflicts;
                    self.synchronise_now(own.to_owned(), window, cx);
                } else if !outcome.waiting.is_empty() && outcome.waiting != self.alone.waiting {
                    self.alone.waiting = outcome.waiting;
                    self.tell_arrived(window, cx);
                }
            }
            Err(SyncError::WrongPassphrase) if !self.alone.refused => {
                self.alone.refused = true;
                let language = cx.global::<Preferences>().language;
                self.tell_sync(language.text(Text::SyncPassphraseChanged), window, cx);
            }
            // A folder not there for a while (a disk, a service) is waited for.
            Err(_) => {}
        }
    }

    fn tell_arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let names: Vec<&str> = self
            .alone
            .waiting
            .iter()
            .map(|dataset| language.sync_dataset(*dataset))
            .collect();
        let dialog = cx.new(|cx| DialogView::new(Dialog::sync_arrived(language, &names), cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if *role == Role::Accept {
                cx.restart();
            }
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    /// Says which files only a newer version reads.
    fn tell_unreadable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let lines: Vec<String> = self
            .alone
            .unreadable
            .iter()
            .map(|dataset| language.sync_line(*dataset, Done::Unreadable))
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let dialog = cx.new(|cx| DialogView::new(Dialog::sync_report(language, &lines, false), cx));
        cx.subscribe_in(&dialog, window, move |main, _, _, window, cx| {
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    /// Synchronises with the key kept, asking about the conflicts.
    fn synchronise_now(&mut self, own: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.look_then_settle(
            own.clone(),
            move || file_sync::prepare_kept(&own),
            window,
            cx,
        );
    }

    /// Looks at what is to be done away from the thread of the window, then
    /// does it.
    fn look_then_settle(
        &mut self,
        own: PathBuf,
        look: impl FnOnce() -> Result<Prepared, SyncError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.alone.busy = true;
        let looked = cx.background_executor().spawn(async move { look() });
        cx.spawn_in(window, async move |main, cx| {
            let looked = looked.await;
            let _ = main.update_in(cx, |main, window, cx| {
                main.alone.busy = false;
                match looked {
                    Ok(prepared) => main.settle(own, prepared, window, cx),
                    Err(error) => main.report_sync_error(&error, window, cx),
                }
            });
        })
        .detach();
    }

    /// Asks for the shared folder and the passphrase, then synchronises; says
    /// first that it goes on by itself, when it does.
    pub(super) fn ask_synchronise(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let Some(own) = preferences::folder() else {
            return;
        };
        let device = file_sync::Device::load(&own.join(file_sync::DEVICE)).unwrap_or_default();
        if !device.automatic() {
            let form = Dialog::synchronise(language, &device.folder, device.vault);
            return self.ask_form(own, form, window, cx);
        }
        let dialog = cx.new(|cx| {
            DialogView::new(
                Dialog::sync_state(language, &device.folder, device.vault),
                cx,
            )
        });
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            match role {
                Role::Accept => main.synchronise_now(own.clone(), window, cx),
                Role::Apart => {
                    let form =
                        Dialog::synchronise(language, &device.folder, device.vault).changing();
                    main.ask_form(own.clone(), form, window, cx);
                }
                Role::Stop => {
                    if let Err(error) = file_sync::turn_off(&own) {
                        main.report_sync_error(&error, window, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    fn ask_form(
        &mut self,
        own: PathBuf,
        form: Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| DialogView::new(form, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let form = dialog.update(cx, |dialog, _| dialog.dialog.sync_form());
            main.dismiss(window, cx);
            if *role != Role::Accept {
                return;
            }
            // Deriving the key takes a moment: not on the thread of the window.
            let folder = own.clone();
            main.look_then_settle(
                own.clone(),
                move || prepare_form(&folder, &form),
                window,
                cx,
            );
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    /// Asks what to do with files changed on both sides, if there are, then
    /// does what was seen.
    fn settle(
        &mut self,
        own: std::path::PathBuf,
        prepared: Prepared,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let conflicts = prepared.conflicts();
        if conflicts.is_empty() {
            return self.carry_out(&own, prepared, None, window, cx);
        }
        let names: Vec<&str> = conflicts
            .iter()
            .map(|dataset| language.sync_dataset(*dataset))
            .collect();
        let dialog = cx.new(|cx| DialogView::new(Dialog::sync_conflicts(language, &names), cx));
        let waiting = std::cell::RefCell::new(Some(prepared));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            let choice = match role {
                Role::Accept => Resolution::KeepMine,
                Role::Skip => Resolution::TakeTheirs,
                _ => return,
            };
            if let Some(prepared) = waiting.take() {
                main.carry_out(&own, prepared, Some(choice), window, cx);
            }
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    fn carry_out(
        &mut self,
        own: &std::path::Path,
        prepared: Prepared,
        choice: Option<Resolution>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match file_sync::finish(own, prepared, choice) {
            Ok(done) => {
                self.alone.waiting.clear();
                self.alone.conflicts.clear();
                self.alone.refused = false;
                // Said by the report: not to be said again by itself.
                self.alone.unreadable = done
                    .iter()
                    .filter(|(_, done)| *done == Done::Unreadable)
                    .map(|(dataset, _)| *dataset)
                    .collect();
                self.report_sync(&done, window, cx);
            }
            Err(error) => self.report_sync_error(&error, window, cx),
        }
    }

    fn report_sync(
        &mut self,
        done: &[(Dataset, Done)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let lines: Vec<String> = done
            .iter()
            .map(|(dataset, done)| language.sync_line(*dataset, *done))
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let received = done
            .iter()
            .any(|(_, done)| matches!(done, Done::Received | Done::ReceivedOnChoice));
        self.alone.paused |= received;
        let dialog =
            cx.new(|cx| DialogView::new(Dialog::sync_report(language, &lines, received), cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if *role == Role::Accept {
                cx.restart();
            }
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    fn report_sync_error(
        &mut self,
        error: &SyncError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        self.tell_sync(&language.sync_error(error), window, cx);
    }

    fn tell_sync(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog =
            cx.new(|cx| DialogView::new(Dialog::sync_report(language, &[line], false), cx));
        cx.subscribe_in(&dialog, window, move |main, _, _, window, cx| {
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }
}

/// Does what the form asks, short of carrying the files over.
fn prepare_form(own: &std::path::Path, form: &SyncForm) -> Result<Prepared, SyncError> {
    if form.replace {
        file_sync::replace(
            &form.folder,
            &form.passphrase,
            &form.confirm,
            Cost::default(),
        )?;
    }
    let mut prepared = file_sync::prepare(
        own,
        &form.folder,
        &form.passphrase,
        &form.confirm,
        form.vault,
        Cost::default(),
    )?;
    prepared.keep_key(form.automatic);
    Ok(prepared)
}
