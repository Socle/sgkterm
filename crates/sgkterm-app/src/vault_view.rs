// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The master password: to create the vault, open it, change that password,
//! start the vault over, or withdraw Touch ID.

use gpui::BorrowAppContext;
use gpui::{App, Context, Entity, EventEmitter, FocusHandle, Focusable, Window, prelude::*};
use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Text,
    ssh::Secret,
    vault::{Cost, VaultError, VaultState},
};
use sgkterm_macos::TouchIdError;

use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    secrets::{self, Secrets},
};

/// What the gate tells whoever opened it.
pub enum GateEvent {
    /// The user is done; the vault is open or not.
    Closed {
        /// Whether what was asked for was done.
        done: bool,
    },
}

/// What the master password is asked for.
#[derive(Clone, Copy)]
enum Purpose {
    Create,
    Unlock,
    /// To stop Touch ID opening the vault.
    Distrust,
    /// The warning before the vault is started over: nothing is asked yet.
    Forgotten,
    /// For the empty vault taking the place of this one.
    Replace,
    Change,
}

/// What the vault is asked to do, with what was typed.
enum Work {
    Create(Secret),
    Unlock(Secret),
    Distrust(Secret),
    Replace(Secret),
    /// The current password, then the new one.
    Change(Secret, Secret),
}

/// The dialog asking for the master password.
pub struct VaultGate {
    dialog: Entity<DialogView>,
    purpose: Purpose,
    /// Whether the vault is at work, during which nothing else is taken.
    busy: bool,
}

impl EventEmitter<GateEvent> for VaultGate {}

impl Focusable for VaultGate {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.dialog.focus_handle(cx)
    }
}

impl VaultGate {
    /// Offers to create the vault when there is none, or else to open it.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Preferences>().language;
        let secrets = cx.global::<Secrets>();
        let (purpose, dialog) = if secrets.state() == VaultState::Absent {
            (Purpose::Create, Dialog::create_vault(language))
        } else {
            let trusted = secrets.vault.with(|vault| vault.trusts_device());
            let offered = trusted && sgkterm_macos::touch_id_available();
            let dialog = Dialog::unlock_vault(language).with_touch_id(offered);
            (Purpose::Unlock, dialog)
        };
        Self::asking(purpose, dialog, window, cx)
    }

    /// Opens the vault for a connection that asks for a secret: where Touch ID
    /// opens it, the finger is asked for at once, and giving that up leaves the
    /// master password.
    pub fn at_prompt(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut gate = Self::new(window, cx);
        let trusted = cx
            .global::<Secrets>()
            .vault
            .with(|vault| vault.trusts_device());
        if trusted && sgkterm_macos::touch_id_available() {
            gate.touch_id(window, cx);
        }
        gate
    }

    /// Warns, then puts an empty vault in the place of this one.
    pub fn replace(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dialog = warning(cx);
        Self::asking(Purpose::Forgotten, dialog, window, cx)
    }

    /// Changes the master password of the vault.
    pub fn change(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Preferences>().language;
        let vault = &cx.global::<Secrets>().vault;
        let trusted = vault.with(|vault| vault.trusts_device());
        let dialog = Dialog::change_password(language, trusted);
        Self::asking(Purpose::Change, dialog, window, cx)
    }

    /// Withdraws Touch ID from the open vault.
    pub fn distrust(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::disable_touch_id(language);
        Self::asking(Purpose::Distrust, dialog, window, cx)
    }

    fn asking(
        purpose: Purpose,
        dialog: Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, Self::chosen).detach();
        Self {
            dialog,
            purpose,
            busy: false,
        }
    }

    /// Goes on with another dialog, which takes the keyboard.
    fn turn_to(
        &mut self,
        purpose: Purpose,
        dialog: Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, Self::chosen).detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.dialog = dialog;
        self.purpose = purpose;
        cx.notify();
    }

    fn chosen(
        &mut self,
        dialog: &Entity<DialogView>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DialogEvent::Chosen(role) = event;
        if self.busy {
            return;
        }
        match role {
            Role::Accept => {}
            Role::Device => return self.touch_id(window, cx),
            Role::Forgotten => {
                let dialog = warning(cx);
                return self.turn_to(Purpose::Forgotten, dialog, window, cx);
            }
            _ => {
                cx.emit(GateEvent::Closed { done: false });
                return;
            }
        }
        let language = cx.global::<Preferences>().language;
        let purpose = self.purpose;
        if let Purpose::Forgotten = purpose {
            let dialog = Dialog::replace_vault(language);
            return self.turn_to(Purpose::Replace, dialog, window, cx);
        }
        let work = dialog.update(cx, |view, cx| {
            cx.notify();
            let dialog = &mut view.dialog;
            match purpose {
                Purpose::Create => dialog.new_password(language).map(Work::Create),
                Purpose::Replace => dialog.new_password(language).map(Work::Replace),
                Purpose::Unlock => Some(Work::Unlock(dialog.secret(0))),
                Purpose::Distrust => Some(Work::Distrust(dialog.secret(0))),
                Purpose::Change => dialog
                    .changed_password(language)
                    .map(|(current, new)| Work::Change(current, new)),
                Purpose::Forgotten => None,
            }
        });
        let Some(work) = work else {
            return;
        };
        let vault = cx.global::<Secrets>().vault.clone();
        // Deriving the key takes long enough to freeze the window.
        self.attempt(
            move || {
                vault
                    .with(|vault| match work {
                        Work::Create(password) => vault.create(&password, Cost::default()),
                        Work::Unlock(password) => vault.unlock(&password),
                        Work::Distrust(password) => vault.distrust_device(&password),
                        Work::Replace(password) => vault.replace(&password, Cost::default()),
                        Work::Change(current, new) => vault.change_password(&current, &new),
                    })
                    .map_err(Some)
            },
            window,
            cx,
        );
    }

    /// Opens the vault with a finger, on the request of the user only.
    fn touch_id(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reason = cx
            .global::<Preferences>()
            .language
            .text(Text::TouchIdReason);
        let vault = cx.global::<Secrets>().vault.clone();
        // The vault is not held while the user is asked: others may look at it.
        let Some(sealed) = vault.with(|vault| vault.device_blob()) else {
            return;
        };
        self.attempt(
            move || match sgkterm_macos::open(&sealed, reason) {
                Ok(key) => vault
                    .with(|vault| vault.unlock_with_key(&key))
                    .map_err(Some),
                // The master password is still asked for.
                Err(TouchIdError::Cancelled) => Err(None),
                Err(error) => Err(Some(VaultError::Device(error.to_string()))),
            },
            window,
            cx,
        );
    }

    /// Runs `act` apart from the window, then closes or says what went wrong.
    fn attempt(
        &mut self,
        act: impl FnOnce() -> Result<(), Option<VaultError>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        secrets::activity(cx);
        let work = cx.background_executor().spawn(async move { act() });
        cx.spawn_in(window, async move |gate, cx| {
            let result = work.await;
            let _ = gate.update(cx, |gate, cx| {
                gate.busy = false;
                secrets::activity(cx);
                match result {
                    Ok(()) => {
                        cx.emit(GateEvent::Closed { done: true });
                        // Whoever waits for the vault looks again, after
                        // whoever asked for it was told.
                        cx.update_global(|_: &mut Secrets, _| {});
                    }
                    Err(error) => {
                        let language = cx.global::<Preferences>().language;
                        let message = error.map(|error| language.vault_error(&error));
                        gate.dialog.update(cx, |view, cx| {
                            view.dialog.error = message;
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }
}

/// What starting the vault over loses.
fn warning(cx: &App) -> Dialog {
    let language = cx.global::<Preferences>().language;
    let vault = &cx.global::<Secrets>().vault;
    let kept = vault.with(|vault| vault.previous().is_some());
    Dialog::forgotten_vault(language, kept)
}

impl Render for VaultGate {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.dialog.clone()
    }
}
