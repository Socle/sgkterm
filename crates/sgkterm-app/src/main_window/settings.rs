// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of the settings, and that of the highlighted words over it.

use gpui::{AppContext, Context, Entity, Window};
use sgkterm_core::{
    dialog::{Dialog, Role},
    settings::{Settings, USUAL_FONT_SIZE, zoomed},
};

use super::{MainWindow, Overlay};
use crate::{
    appearance,
    dialog_view::{DialogEvent, DialogView},
    font_view::{FontEvent, FontView},
    preferences::{self, Preferences},
};

impl MainWindow {
    /// Shows the settings as the file has them now: it may have been changed by
    /// hand or by the synchronisation. A file that cannot be applied is said so
    /// and left alone.
    pub(super) fn ask_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview would be left behind.
        if matches!(self.overlay, Some(Overlay::Themes(_))) {
            return;
        }
        let Some(folder) = preferences::folder() else {
            return;
        };
        match Settings::load(&folder.join("settings.toml")) {
            Ok(settings) => self.show_settings(settings, window, cx),
            Err(error) => {
                let language = cx.global::<Preferences>().language;
                self.tell_settings(&language.invalid_settings(&error.to_string()), cx);
            }
        }
    }

    fn tell_settings(&mut self, problem: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| view.announce(problem, cx));
        }
    }

    /// Shows `draft`, what the window holds before it is saved.
    fn show_settings(&mut self, draft: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::settings_window(language, &draft);
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            if role == Role::Cancel {
                main.dismiss(window, cx);
                return;
            }
            let read = view.update(cx, |view, cx| {
                cx.notify();
                view.dialog.settings_form(&draft)
            });
            let Some(settings) = read else {
                return;
            };
            if role == Role::Highlights {
                main.show_highlights(settings, 0, window, cx);
            } else {
                main.dismiss(window, cx);
                main.keep_settings(settings, cx);
            }
        });
    }

    /// Writes the settings and applies what can be at once.
    fn keep_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let Some(folder) = preferences::folder() else {
            return;
        };
        if let Err(error) = settings.save(&folder.join("settings.toml")) {
            let language = cx.global::<Preferences>().language;
            self.tell_settings(&language.invalid_settings(&error.to_string()), cx);
            return;
        }
        // The language of what is shown stays until the next start.
        let preferences = cx.global_mut::<Preferences>();
        preferences.settings = settings;
        preferences.problem = None;
        // The font applies at once.
        appearance::Fonts::reload(cx);
        cx.refresh_windows();
    }

    /// Makes the text of the terminals one step larger or smaller, or, when no
    /// step is given, of its usual size. Written in the settings at once, as the
    /// font is.
    pub(super) fn zoom_text(&mut self, step: Option<i16>, cx: &mut Context<Self>) {
        let Some(folder) = preferences::folder() else {
            return;
        };
        let file = folder.join("settings.toml");
        // What the file holds now: it may have been changed by hand.
        let mut settings = match Settings::load(&file) {
            Ok(settings) => settings,
            Err(error) => {
                let language = cx.global::<Preferences>().language;
                self.tell_settings(&language.invalid_settings(&error.to_string()), cx);
                return;
            }
        };
        settings.font_size = step
            .map(|step| zoomed(settings.text_size(), step))
            .filter(|&size| size != USUAL_FONT_SIZE);
        self.keep_settings(settings, cx);
    }

    /// The list of fonts. The font chosen is written in the settings file at once,
    /// as a theme is.
    pub(super) fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview would be left behind.
        if matches!(self.overlay, Some(Overlay::Themes(_))) {
            return;
        }
        let Some(folder) = preferences::folder() else {
            return;
        };
        let file = folder.join("settings.toml");
        // What the file holds now: it may have been changed by hand.
        let settings = match Settings::load(&file) {
            Ok(settings) => settings,
            Err(error) => {
                let language = cx.global::<Preferences>().language;
                self.tell_settings(&language.invalid_settings(&error.to_string()), cx);
                return;
            }
        };
        let fonts = cx.new(|cx| FontView::new(settings.font.as_deref(), cx));
        cx.subscribe_in(&fonts, window, move |main, _, event, window, cx| {
            main.dismiss(window, cx);
            if let FontEvent::Chosen(font) = event {
                let mut settings = settings.clone();
                settings.font = font.clone();
                main.keep_settings(settings, cx);
            }
        })
        .detach();
        self.show(Overlay::Fonts(fonts), window, cx);
    }

    fn show_highlights(
        &mut self,
        draft: Settings,
        current: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::highlights(language, &draft.highlight, current);
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            let chosen = view.read(cx).dialog.chosen_words();
            let one = (chosen.len() == 1).then(|| chosen[0]);
            let mut draft = draft.clone();
            match role {
                Role::AddRule => main.show_word(draft, None, window, cx),
                Role::EditRule => {
                    if let Some(rank) = one {
                        main.show_word(draft, Some(rank), window, cx);
                    }
                }
                Role::RemoveRule => {
                    let mut rank = 0;
                    draft.highlight.retain(|_| {
                        rank += 1;
                        !chosen.contains(&(rank - 1))
                    });
                    let current = chosen.first().copied().unwrap_or_default();
                    main.show_highlights(draft, current, window, cx);
                }
                _ => main.show_settings(draft, window, cx),
            }
        });
    }

    /// Asks for a new word, or for that of rank `edited`.
    fn show_word(
        &mut self,
        draft: Settings,
        edited: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let known = edited.and_then(|rank| draft.highlight.get(rank));
        let dialog = Dialog::highlight_form(language, known);
        self.show_draft(dialog, window, cx, move |main, view, role, window, cx| {
            let mut draft = draft.clone();
            let current = edited.unwrap_or(draft.highlight.len());
            if role == Role::Accept {
                let word = view.update(cx, |view, cx| {
                    cx.notify();
                    view.dialog.highlight_word()
                });
                let Some(word) = word else {
                    return;
                };
                match edited.and_then(|rank| draft.highlight.get_mut(rank)) {
                    Some(known) => *known = word,
                    None => draft.highlight.push(word),
                }
            }
            main.show_highlights(draft, current, window, cx);
        });
    }

    pub(super) fn show_draft(
        &mut self,
        dialog: Dialog,
        window: &mut Window,
        cx: &mut Context<Self>,
        chosen: impl Fn(&mut Self, &Entity<DialogView>, Role, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, view, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            chosen(main, view, *role, window, cx);
        })
        .detach();
        self.show(Overlay::Settings(dialog), window, cx);
    }
}
