// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list where the user changes the shortcuts, drawn over the terminals.

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Keystroke, MouseButton,
    ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{i18n::Text, shortcut_list::ShortcutList, shortcuts::Chord};

use crate::{
    Preferences,
    actions::{self, Keys},
    appearance,
    ui::{self, Look},
};

/// What the list tells the window.
pub enum ShortcutsEvent {
    /// The user is done.
    Closed,
}

/// The list on screen.
pub struct ShortcutsView {
    list: ShortcutList,
    /// Why the last change was not kept.
    problem: Option<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Whether the list is a page of the settings, not a window of its own.
    embedded: bool,
    /// Takes the chord awaited before any command does.
    _typed: Subscription,
}

impl EventEmitter<ShortcutsEvent> for ShortcutsView {}

impl Focusable for ShortcutsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The chord of a key pressed, when its key can be named.
fn chord(keystroke: &Keystroke) -> Option<Chord> {
    let held = keystroke.modifiers;
    let chord = Chord {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        command: held.platform,
        key: keystroke.key.clone(),
    };
    Chord::parse(&chord.to_string())
}

impl ShortcutsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keys = cx.global::<Keys>();
        let language = cx.global::<Preferences>().language;
        let list = ShortcutList::new(language, &keys.shortcuts);
        let problem = keys.problem.clone();
        let view = cx.entity().downgrade();
        let own = window.window_handle();
        let typed = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != own {
                return;
            }
            let _ = view.update(cx, |view, cx| view.intercept(&event.keystroke, window, cx));
        });
        Self {
            list,
            problem,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            embedded: false,
            _typed: typed,
        }
    }

    /// Makes the list a page of the settings, drawn in place.
    pub fn embed(&mut self) {
        self.embedded = true;
    }

    fn intercept(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if !(self.list.waiting() || self.list.confirming()) {
            return;
        }
        // Keys typed elsewhere are none of the list's business.
        if !self.focus.is_focused(window) {
            self.list.cancel();
            cx.notify();
            return;
        }
        // Whatever it is, no command obeys it.
        cx.stop_propagation();
        if let Some(chord) = chord(keystroke) {
            self.edit(cx, |list, shortcuts| {
                list.typed(chord, shortcuts);
            });
        }
    }

    /// Changes the shortcuts, keeping what changed.
    fn edit(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ShortcutList, &mut sgkterm_core::shortcuts::Shortcuts),
    ) {
        let before = cx.global::<Keys>().shortcuts.clone();
        let mut shortcuts = before.clone();
        change(&mut self.list, &mut shortcuts);
        if shortcuts != before {
            self.problem = actions::change(shortcuts, cx).err();
            // As they now are, kept or not.
            self.list.refresh(&cx.global::<Keys>().shortcuts);
        }
        cx.notify();
    }

    /// Changes what is searched.
    fn search(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ShortcutList, &sgkterm_core::shortcuts::Shortcuts),
    ) {
        change(&mut self.list, &cx.global::<Keys>().shortcuts);
        self.scroll.scroll_to_item(0);
    }

    fn reveal(&self) {
        if let Some(rank) = self.list.list.selected() {
            self.scroll.scroll_to_item(rank);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let held = stroke.modifiers;
        match stroke.key.as_str() {
            "up" => self.list.walk(false),
            "down" => self.list.walk(true),
            "enter" => self.list.capture(),
            "delete" => self.edit(cx, ShortcutList::clear),
            // Typing searches the commands; Backspace takes a letter back.
            "backspace" => self.search(cx, |list, shortcuts| list.erase(shortcuts)),
            // The search first, then the list.
            "escape" if !self.list.query().is_empty() => {
                self.search(cx, |list, shortcuts| list.search("", shortcuts));
            }
            "escape" => cx.emit(ShortcutsEvent::Closed),
            _ => {
                if let Some(letter) = stroke.key_char.as_deref().and_then(|text| {
                    let mut letters = text.chars();
                    letters.next().filter(|_| letters.next().is_none())
                }) && !held.control
                    && !held.platform
                    && !held.alt
                    && !letter.is_control()
                {
                    self.search(cx, |list, shortcuts| list.type_char(letter, shortcuts));
                }
            }
        }
        self.reveal();
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for ShortcutsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let selected = self.list.list.selected();
        let said = self.list.message(&cx.global::<Keys>().shortcuts);

        let rows: Vec<_> = self
            .list
            .list
            .rows
            .iter()
            .enumerate()
            .map(|(rank, row)| {
                let line = div()
                    .id(("shortcut", rank))
                    .flex()
                    .flex_none()
                    .justify_between()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(selected == Some(rank), |line| line.bg(selection))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(row.title.clone())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .opacity(0.8)
                            .child(SharedString::from(row.detail.clone())),
                    )
                    .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                        view.list.choose(rank);
                        if event.click_count() == 2 {
                            view.list.capture();
                        }
                        cx.notify();
                    }));
                // One child per row, its heading with it: the list is scrolled
                // to a row by its rank.
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .children(self.list.heading(rank).map(|heading| {
                        div()
                            .px_2()
                            .pt_3()
                            .pb_1()
                            .border_b_1()
                            .border_color(appearance::colour(theme.border()))
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .opacity(0.7)
                            .child(heading)
                    }))
                    .child(line)
            })
            .collect();

        let button = |id: &'static str, label: Text| {
            let look = if id == "change" {
                Look::Main
            } else {
                Look::Plain
            };
            ui::button(id, language.text(label), look, false, theme)
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(button("change", Text::ChangeShortcut).on_click(cx.listener(
                |view, _, _, cx| {
                    view.list.capture();
                    cx.notify();
                },
            )))
            .child(button("remove", Text::RemoveShortcut).on_click(cx.listener(
                |view, _, _, cx| {
                    view.edit(cx, ShortcutList::clear);
                },
            )))
            .child(
                button("default", Text::DefaultShortcut).on_click(cx.listener(|view, _, _, cx| {
                    view.edit(cx, ShortcutList::reset);
                })),
            )
            .child(
                button("defaults", Text::DefaultShortcuts).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.edit(cx, ShortcutList::reset_all);
                    },
                )),
            );
        let close = button("close", Text::Close)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShortcutsEvent::Closed)));

        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .max_h_full()
            .overflow_hidden()
            .when(self.embedded, |card| card.size_full())
            .when(!self.embedded, |card| {
                card.w(px(560.0))
                    .max_w_full()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(appearance::colour(theme.border()))
                    .bg(appearance::colour(theme.background))
                    .shadow_lg()
            })
            .children((!self.embedded).then(|| {
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(language.text(Text::ShortcutsTitle))
            }))
            .child({
                let query = self.list.query();
                div()
                    .opacity(if query.is_empty() { 0.5 } else { 1.0 })
                    .child(SharedString::from(if query.is_empty() {
                        format!("⌕ {}", language.text(Text::TypeToSearch))
                    } else {
                        format!("⌕ {query}")
                    }))
            })
            .child(
                div()
                    .id("shortcut-rows")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows)
                    .children(self.list.list.rows.is_empty().then(|| {
                        div()
                            .px_2()
                            .py_1()
                            .opacity(0.5)
                            .child(language.text(Text::VaultNothingFound))
                    })),
            )
            .children(said.map(|said| {
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(said))
            }))
            .children(self.problem.clone().map(|problem| {
                div()
                    .text_color(appearance::colour(theme.ansi[1]))
                    .child(SharedString::from(problem))
            }))
            .child(
                div()
                    .text_size(px(11.0))
                    .opacity(0.7)
                    .child(language.text(Text::ShortcutsHint)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(actions)
                    .child(close),
            );

        if self.embedded {
            return div()
                .size_full()
                .min_h_0()
                .text_color(appearance::colour(theme.foreground))
                .text_size(px(13.0))
                .track_focus(&self.focus)
                .key_context("Shortcuts")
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
            .bg(rgba(0x0000_0066))
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Shortcuts")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .child(card)
            .into_any_element()
    }
}
