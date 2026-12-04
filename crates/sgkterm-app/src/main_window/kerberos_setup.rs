// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of the Kerberos configuration, those of its certificates over it,
//! and that of what another computer sent. Nothing is written before Save.

use std::{fs, io::Read};

use gpui::{ClipboardItem, Context, Entity, Window};
use sgkterm_core::{
    dialog::{Dialog, Role, Written},
    discovery::{self, DirectoryError},
    i18n::Text,
    kerberos_config::{Configuration, MARKER, Problem, Store, Template, download},
};

use super::{MainWindow, Overlay};
use crate::{
    dialog_view::DialogView,
    preferences::{self, Preferences},
    servers,
};

/// The largest certificate file read.
const LARGEST: u64 = 2 * 1024 * 1024;

/// What is being written.
#[derive(Clone)]
struct Draft {
    configuration: Configuration,
    computer_only: bool,
}

fn store() -> Option<Store> {
    preferences::folder().map(|folder| Store::new(&folder))
}

/// Whether a configuration received was not yet agreed to.
pub(super) fn waits() -> bool {
    store().is_some_and(|store| store.pending())
}

fn read(file: &str) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    // One byte more than allowed says that it is too large.
    fs::File::open(file)?
        .take(LARGEST + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

impl MainWindow {
    /// Shows the configuration; first what was received and not yet accepted.
    pub(super) fn ask_kerberos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = store() else {
            return;
        };
        let loaded = store.load();
        let damaged = loaded.as_ref().err().cloned();
        let configuration = loaded.unwrap_or_default();
        if damaged.is_none() && store.pending() {
            self.show_received(configuration, window, cx);
            return;
        }
        let draft = Draft {
            configuration,
            computer_only: store.computer_only(),
        };
        self.show_configuration(draft, damaged, false, window, cx);
    }

    fn show_received(
        &mut self,
        received: Configuration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = store() else {
            return;
        };
        let language = cx.global::<Preferences>().language;
        let used = fs::read_to_string(store.produced()).unwrap_or_default();
        let dialog = Dialog::kerberos_received(language, &received, &used);
        let shown = received.revision();
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            if role != Role::Accept {
                main.dismiss(window, cx);
                return;
            }
            match store.accept(&shown) {
                Ok(()) => main.dismiss(window, cx),
                Err(problem) => view.update(cx, |view, cx| {
                    view.dialog.refuse(&problem);
                    cx.notify();
                }),
            }
        });
    }

    fn show_configuration(
        &mut self,
        draft: Draft,
        problem: Option<Problem>,
        warned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let mut dialog =
            Dialog::kerberos_window(language, &draft.configuration, draft.computer_only);
        let damaged = problem == Some(Problem::Damaged);
        if let Some(problem) = &problem {
            dialog.refuse(problem);
        }
        if warned {
            dialog.tell(Text::KerberosReadWarnings);
        }
        let shown = draft.configuration.clone();
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            if role == Role::Cancel {
                main.dismiss(window, cx);
                return;
            }
            let (configuration, computer_only) = view.update(cx, |view, _| {
                view.dialog.kerberos_form(&draft.configuration)
            });
            let mut draft = Draft {
                configuration,
                computer_only,
            };
            match role {
                Role::Certificates => main.show_certificates(draft, 0, window, cx),
                Role::TemplateIpa | Role::TemplateAd => {
                    draft.configuration.insert(if role == Role::TemplateIpa {
                        Template::Ipa
                    } else {
                        Template::ActiveDirectory
                    });
                    main.show_configuration(draft, None, false, window, cx);
                }
                // A damaged file is not written over.
                _ if damaged => {}
                // Warnings are read before anything is written.
                _ if !draft.computer_only && draft.configuration.warns_more_than(&shown) => {
                    main.show_configuration(draft, None, true, window, cx);
                }
                _ => {
                    let Some(store) = store() else {
                        return;
                    };
                    let kept = store.use_computer_only(draft.computer_only).and_then(|()| {
                        // Nothing written leaves no file behind.
                        let nothing = draft.configuration.is_empty()
                            && store.load().is_ok_and(|kept| kept.is_empty());
                        if nothing {
                            Ok(())
                        } else {
                            store.save(&draft.configuration)
                        }
                    });
                    match kept {
                        Ok(()) => main.dismiss(window, cx),
                        Err(problem) => view.update(cx, |view, cx| {
                            view.dialog.refuse(&problem);
                            cx.notify();
                        }),
                    }
                }
            }
        });
    }

    fn show_certificates(
        &mut self,
        draft: Draft,
        current: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::kerberos_certificates(language, &draft.configuration, current);
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            let chosen = view.read(cx).dialog.chosen_certificates();
            let one = chosen
                .first()
                .and_then(|&rank| draft.configuration.certificates.get(rank));
            let mut draft = draft.clone();
            match role {
                Role::AddRule => main.show_certificate_form(draft, window, cx),
                Role::RemoveRule => {
                    let mut rank = 0;
                    draft.configuration.certificates.retain(|_| {
                        rank += 1;
                        !chosen.contains(&(rank - 1))
                    });
                    main.show_certificates(draft, 0, window, cx);
                }
                Role::CopyMarker | Role::CopyFingerprint => {
                    if let Some(held) = one {
                        let copied = if role == Role::CopyMarker {
                            format!("{MARKER}{}", held.name)
                        } else {
                            held.fingerprint()
                        };
                        cx.write_to_clipboard(ClipboardItem::new_string(copied));
                    }
                }
                _ => main.show_configuration(draft, None, false, window, cx),
            }
        });
    }

    fn show_certificate_form(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        let preferences = cx.global::<Preferences>();
        let language = preferences.language;
        // The file given in the settings is proposed while there is none.
        let known = preferences
            .settings
            .kerberos_ca_file
            .as_ref()
            .filter(|_| draft.configuration.certificates.is_empty())
            .and_then(|file| file.to_str().map(str::to_owned));
        let dialog = Dialog::certificate_form(language, known.as_deref());
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            let written = view.read(cx).dialog.certificate_written();
            match role {
                Role::Accept => {
                    let found = read(&written.file).map(|bytes| vec![bytes]);
                    main.keep_certificates(draft.clone(), view, &written, found, window, cx);
                }
                Role::Download => {
                    let server = written.server.clone();
                    let fetch = move || download(&server).map(|bytes| vec![bytes]);
                    main.fetch_certificates(draft.clone(), view, written, fetch, window, cx);
                }
                Role::ReadDirectory => {
                    let Some(request) = servers::request(cx) else {
                        tell(view, Text::CertificateNeedsTicket, cx);
                        return;
                    };
                    let fetch = move || discovery::authorities(&request);
                    main.fetch_certificates(draft.clone(), view, written, fetch, window, cx);
                }
                _ => {
                    let current = draft.configuration.certificates.len();
                    main.show_certificates(draft.clone(), current, window, cx);
                }
            }
        });
    }

    /// Runs `fetch` away from the window, then keeps what it gives, if the form
    /// is still the one shown.
    fn fetch_certificates<E: Refusal + Send + 'static>(
        &mut self,
        draft: Draft,
        view: &Entity<DialogView>,
        written: Written,
        fetch: impl FnOnce() -> Result<Vec<Vec<u8>>, E> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tell(view, Text::CertificateFetching, cx);
        let view = view.clone();
        cx.spawn_in(window, async move |main, cx| {
            let found = cx.background_executor().spawn(async move { fetch() }).await;
            let _ = main.update_in(cx, |main, window, cx| {
                if matches!(&main.overlay, Some(Overlay::Settings(shown)) if *shown == view) {
                    main.keep_certificates(draft, &view, &written, found, window, cx);
                }
            });
        })
        .detach();
    }

    /// Adds what was found to the draft and shows its fingerprint, or says why
    /// not. Nothing is written yet.
    fn keep_certificates<E: Refusal>(
        &mut self,
        mut draft: Draft,
        view: &Entity<DialogView>,
        written: &Written,
        found: Result<Vec<Vec<u8>>, E>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = draft.configuration.certificates.len();
        match found {
            Ok(found) if found.is_empty() => tell(view, Text::CertificateNoneFound, cx),
            Ok(found) => {
                match draft.configuration.add_each(
                    &written.name,
                    written.role,
                    &found,
                    &written.expected,
                ) {
                    Ok(()) => self.show_certificates(draft, current, window, cx),
                    Err(problem) => problem.say(view, cx),
                }
            }
            Err(error) => error.say(view, cx),
        }
    }
}

/// An error the form of a certificate can say.
trait Refusal {
    fn say(&self, view: &Entity<DialogView>, cx: &mut Context<MainWindow>);
}

impl Refusal for Problem {
    fn say(&self, view: &Entity<DialogView>, cx: &mut Context<MainWindow>) {
        view.update(cx, |view, cx| {
            view.dialog.refuse(self);
            cx.notify();
        });
    }
}

impl Refusal for DirectoryError {
    fn say(&self, view: &Entity<DialogView>, cx: &mut Context<MainWindow>) {
        view.update(cx, |view, cx| {
            view.dialog.refuse_directory(self);
            cx.notify();
        });
    }
}

fn tell(view: &Entity<DialogView>, text: Text, cx: &mut Context<MainWindow>) {
    view.update(cx, |view, cx| {
        view.dialog.tell(text);
        cx.notify();
    });
}
