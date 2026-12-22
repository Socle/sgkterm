// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of the settings, and that of the highlighted words over it.

use gpui::{App, AppContext, Context, Entity, Window};
use sgkterm_core::{
    dialog::{Dialog, Role},
    menu::Command,
    settings::{Settings, USUAL_FONT_SIZE, zoomed},
    settings_page::Category,
};

use super::{MainWindow, Overlay};
use crate::{
    actions, appearance,
    dialog_view::{DialogEvent, DialogView},
    preferences::{self, Preferences},
    settings_view::{SettingsEvent, SettingsView, Start},
};

impl MainWindow {
    /// Shows the settings page, on a category.
    pub(super) fn ask_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Start::Category(Category::General), window, cx);
    }

    /// Shows the settings page as the file has them now: they may have been
    /// changed by hand or by the synchronisation. A file that cannot be applied
    /// is said so and left alone.
    pub(super) fn open_settings(
        &mut self,
        start: Start,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A preview would be left behind.
        if self.previewing(cx) {
            return;
        }
        // Opened by hand, the page is not one to come back to.
        if self.overlay.is_none() {
            self.settings_return = None;
        }
        let Some(settings) = self.stored_settings(cx) else {
            return;
        };
        let view = cx.new(|cx| SettingsView::new(settings, start, window, cx));
        cx.subscribe_in(&view, window, |main, view, event, window, cx| match event {
            SettingsEvent::Closed => main.dismiss(window, cx),
            SettingsEvent::Saved(settings) => main.keep_settings(settings.clone(), cx),
            SettingsEvent::Run(command) => {
                // What only changes a setting leaves the page where it is.
                if !matches!(
                    command,
                    Command::CheckForUpdates | Command::AutomaticUpdates
                ) {
                    // The page comes back where it was when that is done with.
                    let category = view.read(cx).category();
                    main.dismiss(window, cx);
                    main.settings_return = Some(category);
                }
                window.dispatch_action(actions::of(*command), cx);
                // The action comes first, being asked before this: what opens no
                // window gives the page back at once.
                if main.settings_return.is_some() {
                    cx.defer_in(window, |main, window, cx| {
                        main.return_to_settings(window, cx);
                    });
                }
                view.update(cx, |_, cx| cx.notify());
            }
            SettingsEvent::TextSize(step) => main.zoom_text(*step, cx),
            SettingsEvent::Font(font) => {
                let font = font.clone();
                main.change_settings(cx, move |settings| settings.font = font);
            }
            SettingsEvent::EditTheme(name) => main.edit_theme(name, window, cx),
            SettingsEvent::EditWords => {
                if let Some(settings) = main.stored_settings(cx) {
                    main.show_highlights(settings, 0, window, cx);
                }
            }
        })
        .detach();
        self.show(Overlay::Settings(view), window, cx);
    }

    /// Whether a theme is being previewed, which another window would leave
    /// behind.
    pub(super) fn previewing(&self, cx: &App) -> bool {
        matches!(&self.overlay, Some(Overlay::Settings(view)) if view.read(cx).previewing())
    }

    /// The settings the file holds now; what cannot be read is said.
    fn stored_settings(&mut self, cx: &mut Context<Self>) -> Option<Settings> {
        let folder = preferences::folder()?;
        match Settings::load(&folder.join("settings.toml")) {
            Ok(settings) => Some(settings),
            Err(error) => {
                let language = cx.global::<Preferences>().language;
                self.tell_settings(&language.invalid_settings(&error.to_string()), cx);
                None
            }
        }
    }

    fn tell_settings(&mut self, problem: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| view.announce(problem, cx));
        }
    }

    /// Changes the settings as the file has them now, and keeps them.
    fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        if let Some(mut settings) = self.stored_settings(cx) {
            change(&mut settings);
            self.keep_settings(settings, cx);
        }
    }

    /// Makes the text of the terminals one step larger or smaller, or, when no
    /// step is given, of its usual size. Written in the settings at once, as the
    /// font is.
    pub(super) fn zoom_text(&mut self, step: Option<i16>, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| {
            settings.font_size = step
                .map(|step| zoomed(settings.text_size(), step))
                .filter(|&size| size != USUAL_FONT_SIZE);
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
        // Turned on just now: the system asks its question while the user looks.
        let notify = settings.notify_after.is_some() && preferences.settings.notify_after.is_none();
        preferences.settings = settings.clone();
        preferences.problem = None;
        if notify {
            sgkterm_macos::notice::ask_permission();
        }
        // The font and its size apply at once.
        appearance::Fonts::reload(cx);
        // The page, when it is open, shows what is kept.
        if let Some(Overlay::Settings(view)) = &self.overlay {
            view.update(cx, |view, cx| view.refresh(settings, cx));
        }
        cx.refresh_windows();
    }

    /// The list of fonts, on the page of the settings.
    pub(super) fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Start::Fonts, window, cx);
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
                // Done: the words are kept, and the page is shown again.
                _ => {
                    main.keep_settings(draft, cx);
                    main.open_settings(Start::Category(Category::Appearance), window, cx);
                }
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
        self.show(Overlay::Draft(dialog), window, cx);
    }
}
