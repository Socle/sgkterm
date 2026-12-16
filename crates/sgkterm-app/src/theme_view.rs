// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of themes, drawn over the terminals. What is highlighted is shown at
//! once; it is kept only once applied.

use crate::file_window;
use std::env;

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    PathPromptOptions, ScrollHandle, SharedString, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    i18n::Text,
    themes::{NamedTheme, Picker, Slot},
};

use crate::{
    Preferences,
    appearance::{self, Themes},
    ui::{self, Look},
};

/// What the list tells the window.
pub enum ThemeEvent {
    /// The user is done.
    Closed,
    /// The user wants to change the theme of this name, or to make a new one
    /// from it when it is shipped.
    Edit(String),
}

/// The choice of themes on screen.
pub struct ThemeView {
    picker: Picker,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Files that could not be taken, and why.
    problems: Vec<String>,
    /// Whether the list is a page of the settings, not a window of its own.
    embedded: bool,
}

impl EventEmitter<ThemeEvent> for ThemeView {}

impl Focusable for ThemeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ThemeView {
    /// Opens on the current choice, and on the appearance the system shows.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.global::<Preferences>().language;
        let themes = cx.global::<Themes>();
        let slot = if appearance::is_dark(window.appearance()) {
            Slot::Dark
        } else {
            Slot::Light
        };
        let problems = themes
            .library
            .problems()
            .iter()
            .map(|(file, error)| language.theme_error(file, error))
            .collect();
        let mut view = Self {
            picker: Picker::new(themes.choice.clone(), slot),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            problems,
            embedded: false,
        };
        view.show(cx);
        view
    }

    /// Makes the list a page of the settings, drawn in place.
    pub fn embed(&mut self) {
        self.embedded = true;
    }

    /// Previews the highlighted theme and brings it into view.
    fn show(&mut self, cx: &mut Context<Self>) {
        let themes = cx.global_mut::<Themes>();
        themes.preview = Some(self.picker.preview(&themes.library));
        self.scroll
            .scroll_to_item(self.picker.selected(&themes.library));
        cx.refresh_windows();
    }

    /// Highlights the theme of a name, which shows it without keeping it.
    pub fn choose(&mut self, name: &str, cx: &mut Context<Self>) {
        let library = &cx.global::<Themes>().library;
        let found = library.themes().iter().position(|entry| entry.name == name);
        if let Some(rank) = found {
            self.change(|picker, library| picker.select(rank, library), cx);
        }
    }

    fn change(
        &mut self,
        change: impl FnOnce(&mut Picker, &sgkterm_core::themes::Library),
        cx: &mut Context<Self>,
    ) {
        change(&mut self.picker, &cx.global::<Themes>().library);
        self.show(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<Themes>().preview = None;
        cx.refresh_windows();
        cx.emit(ThemeEvent::Closed);
    }

    /// Leaves for the form of the highlighted theme.
    fn edit(&mut self, cx: &mut Context<Self>) {
        let themes = cx.global_mut::<Themes>();
        let rank = self.picker.selected(&themes.library);
        let Some(name) = themes.library.themes().get(rank).map(|e| e.name.clone()) else {
            return;
        };
        themes.preview = None;
        cx.refresh_windows();
        cx.emit(ThemeEvent::Edit(name));
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let themes = cx.global_mut::<Themes>();
        themes.choice = self.picker.choice().clone();
        let saved = themes
            .file
            .as_ref()
            .is_some_and(|file| themes.choice.save(file).is_ok());
        if saved {
            self.close(cx);
        } else {
            self.problems = vec![language.text(Text::ThemesNotSaved).to_owned()];
            cx.notify();
        }
    }

    /// Asks for theme files and takes them in.
    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |view, cx| {
            let Some(files) = file_window::chosen(chosen, cx).await else {
                return;
            };
            let _ = view.update_in(cx, |view, window, cx| {
                let language = cx.global::<Preferences>().language;
                let themes = cx.global_mut::<Themes>();
                let mut last = None;
                view.problems.clear();
                for file in files {
                    match themes.library.import(&file) {
                        Ok(name) => last = Some(name),
                        Err(error) => {
                            let name = file.file_name().unwrap_or_default().to_string_lossy();
                            view.problems.push(language.theme_error(&name, &error));
                        }
                    }
                }
                let rank = last.and_then(|last| {
                    let mut entries = themes.library.themes().iter();
                    entries.position(|entry| entry.name == last)
                });
                if let Some(rank) = rank {
                    view.picker.select(rank, &themes.library);
                }
                window.focus(&view.focus, cx);
                view.show(cx);
            });
        })
        .detach();
    }

    /// Removes the highlighted imported theme, at the second request. The file
    /// goes at once, whether or not the choice being made is applied.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let themes = cx.global_mut::<Themes>();
        let Some(name) = self.picker.request_removal(&themes.library) else {
            cx.notify();
            return;
        };
        self.problems.clear();
        if let Err(error) = themes.library.remove(&name) {
            self.problems.push(language.theme_error(&name, &error));
        } else {
            themes.choice.forget(&name);
            self.picker.forget(&name);
            let saved = themes
                .file
                .as_ref()
                .is_some_and(|file| themes.choice.save(file).is_ok());
            if !saved {
                self.problems
                    .push(language.text(Text::ThemesNotSaved).to_owned());
            }
        }
        self.show(cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.change(Picker::previous, cx),
            "down" => self.change(Picker::next, cx),
            "space" => self.change(|picker, _| picker.toggle_follow(), cx),
            "left" => self.change(|picker, _| picker.switch(Slot::Light), cx),
            "right" => self.change(|picker, _| picker.switch(Slot::Dark), cx),
            "enter" => self.apply(cx),
            "e" if event.keystroke.modifiers.platform => self.edit(cx),
            "backspace" | "delete" => self.remove(cx),
            "escape" if self.picker.removal_armed() => {
                self.picker.withdraw_removal();
                cx.notify();
            }
            "escape" => self.close(cx),
            _ => {}
        }
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
    }
}

/// A sample of a theme: its text and some of its colours, on its background.
fn sample(entry: &NamedTheme) -> impl IntoElement + use<> {
    let theme = entry.theme;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(appearance::colour(theme.background))
        .text_color(appearance::colour(theme.foreground))
        .font_family(appearance::FONT_FAMILY)
        .child("Ab")
        .children((1..7).map(move |index| {
            div()
                .w(px(10.0))
                .h(px(10.0))
                .bg(appearance::colour(theme.ansi[index]))
        }))
}

impl Render for ThemeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let chrome = appearance::colour(theme.chrome);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let themes = cx.global::<Themes>();
        let selected = self.picker.selected(&themes.library);
        let entries = themes.library.themes().to_vec();
        let removable = self.picker.removable(&themes.library);
        let editing = if removable {
            Text::EditTheme
        } else {
            Text::CustomiseTheme
        };
        let armed = self.picker.removal_armed();

        let follows = self.picker.follows();
        let follow = div()
            .id("follow")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded_sm()
                    .border_1()
                    .border_color(if follows { ring } else { text })
                    .when(follows, |tick| tick.bg(selection).child("✓")),
            )
            .child(language.follow_system(env::consts::OS))
            .on_click(cx.listener(|view, _, _, cx| {
                view.change(|picker, _| picker.toggle_follow(), cx);
            }));
        // The two appearances are only told apart when the system is followed.
        let slots = follows.then(|| {
            let slots = [Slot::Light, Slot::Dark]
                .into_iter()
                .enumerate()
                .map(|(rank, slot)| {
                    let active = self.picker.slot() == slot;
                    div()
                        .id(("slot", rank))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_2()
                        .border_color(if active { ring } else { chrome })
                        .bg(chrome)
                        .child(language.when_system(env::consts::OS, slot == Slot::Dark))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.change(|picker, _| picker.switch(slot), cx);
                        }))
                });
            div().flex().flex_wrap().gap_2().children(slots)
        });

        let rows = entries
            .iter()
            .enumerate()
            .map(|(rank, entry)| {
                let mut tags = Vec::new();
                if entry.imported {
                    tags.push(language.text(Text::Imported));
                }
                if !entry.theme.is_legible() {
                    tags.push(language.text(Text::LowContrast));
                }
                div()
                    .id(("theme", rank))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(rank == selected, |row| row.bg(selection))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(entry.name.clone()))
                            .child(div().opacity(0.6).child(tags.join(", "))),
                    )
                    .child(sample(entry))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.change(|picker, library| picker.select(rank, library), cx);
                    }))
            })
            .collect::<Vec<_>>();

        let button = |id: &'static str, label: Text| {
            let look = if id == "apply" {
                Look::Main
            } else {
                Look::Plain
            };
            ui::button(id, language.text(label), look, false, theme)
        };
        let removal = removable.then(|| {
            let label = if armed {
                Text::ConfirmDelete
            } else {
                Text::DeleteTheme
            };
            button("delete", label)
                .when(armed, |button| button.text_color(danger))
                .on_click(cx.listener(|view, _, _, cx| view.remove(cx)))
        });
        let buttons = div()
            .flex()
            .flex_wrap()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("import", Text::ImportThemes)
                            .on_click(cx.listener(|view, _, window, cx| view.import(window, cx))),
                    )
                    .child(
                        button("edit", editing)
                            .on_click(cx.listener(|view, _, _, cx| view.edit(cx))),
                    )
                    .children(removal),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("apply", Text::Apply)
                            .on_click(cx.listener(|view, _, _, cx| view.apply(cx))),
                    )
                    .child(
                        button("cancel", Text::Cancel)
                            .on_click(cx.listener(|view, _, _, cx| view.close(cx))),
                    ),
            );

        let card = div()
            // A click on the card is not one beside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap_3()
            .max_h_full()
            .overflow_hidden()
            .when(self.embedded, |card| card.size_full())
            .when(!self.embedded, |card| {
                card.w(px(520.0))
                    .max_w_full()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(border)
                    .bg(paper)
                    .shadow_lg()
            })
            .children((!self.embedded).then(|| {
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(language.text(Text::ThemesTitle))
            }))
            .child(follow)
            .children(slots)
            .child(
                div()
                    .id("themes")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .children(self.problems.iter().take(3).map(|problem| {
                div()
                    .text_color(danger)
                    .child(SharedString::from(problem.clone()))
            }))
            .child(buttons);

        if self.embedded {
            return div()
                .size_full()
                .min_h_0()
                .text_color(text)
                .text_size(px(13.0))
                .track_focus(&self.focus)
                .key_context("Themes")
                .on_key_down(cx.listener(Self::key_down))
                .child(card)
                .into_any_element();
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            // Light enough for the terminal underneath to show the preview.
            .bg(rgba(0x0000_0022))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Themes")
            .occlude()
            // A click beside the card leaves the list, as Cancel does.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    cx.stop_propagation();
                    view.close(cx);
                }),
            )
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .child(card)
            .into_any_element()
    }
}
