// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of fonts for the terminals, drawn over them: each is shown in its
//! own letters, and the highlighted one at once in the terminals behind. It is
//! kept only once applied.

use std::ops::Range;

use gpui::{
    App, ClipboardItem, Context, ElementInputHandler, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, ScrollStrategy, SharedString, UniformListScrollHandle, Window,
    canvas, div, prelude::*, px, rgba, uniform_list,
};
use sgkterm_core::{
    dialog::TextField,
    fonts::{FontPicker, SHIPPED},
    i18n::Text,
};

use crate::{
    Preferences,
    actions::{Copy, Cut, Paste, SelectAll},
    appearance::{self, Fonts},
    field_line::{FieldLine, Pointer},
    keys,
    text_input::{TextInput, text_input},
    ui::{self, Look},
};

/// What the list tells the window.
pub enum FontEvent {
    /// The user is done without a choice.
    Closed,
    /// The user chose: the family, or none for the shipped font.
    Chosen(Option<String>),
}

/// The choice of the font on screen.
pub struct FontView {
    picker: FontPicker,
    /// What is typed to narrow the list.
    field: TextField,
    /// Text being composed by the input method.
    composing: String,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Whether the list is a page of the settings, not a window of its own.
    embedded: bool,
}

impl EventEmitter<FontEvent> for FontView {}

impl Focusable for FontView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FontView {
    /// Opens on the font chosen now, among those the computer has.
    pub fn new(chosen: Option<&str>, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            picker: {
                let (fixed, others) = appearance::installed_fonts(cx);
                FontPicker::with_others(fixed, others, chosen)
            },
            field: TextField::default(),
            composing: String::new(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            embedded: false,
        };
        view.show(cx);
        view
    }

    /// Makes the list a page of the settings, drawn in place.
    pub fn embed(&mut self) {
        self.embedded = true;
    }

    /// Shows the highlighted font in the terminals and brings it into view.
    fn show(&mut self, cx: &mut Context<Self>) {
        let name = self.picker.selected_name().map(str::to_owned);
        cx.global_mut::<Fonts>().preview = name.map(SharedString::from);
        if !self.picker.names().is_empty() {
            self.scroll
                .scroll_to_item(self.picker.selected(), ScrollStrategy::Center);
        }
        cx.refresh_windows();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<Fonts>().preview = None;
        cx.refresh_windows();
        cx.emit(FontEvent::Closed);
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        // Nothing is highlighted when what was typed fits no font.
        if self.picker.selected_name().is_none() {
            return;
        }
        cx.global_mut::<Fonts>().preview = None;
        cx.refresh_windows();
        cx.emit(FontEvent::Chosen(self.picker.choice()));
    }

    /// What is typed narrows the list.
    fn searched(&mut self, cx: &mut Context<Self>) {
        self.picker.set_filter(self.field.text());
        self.show(cx);
    }

    /// Handles the keys that move around and edit. The others are left to the
    /// input method, which types them.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "up" => {
                self.picker.previous();
                self.show(cx);
            }
            "down" => {
                self.picker.next();
                self.show(cx);
            }
            "enter" => self.apply(cx),
            "escape" => self.close(cx),
            _ => {
                let Some(edit) = keys::field_edit(keystroke) else {
                    return;
                };
                if self.field.apply(edit) {
                    self.searched(cx);
                }
            }
        }
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.field.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.field.cut() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.searched(cx);
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.field.select_all();
        cx.notify();
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_text(text.lines().next().unwrap_or_default(), cx);
        }
    }

    /// The rows of the list that are in sight.
    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<gpui::Div>> {
        let theme = appearance::interface(window.appearance(), cx);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let selected = self.picker.selected();
        let names = self.picker.names();
        range
            .filter_map(|rank| names.get(rank).map(|name| (rank, (*name).to_owned())))
            .map(|(rank, name)| {
                let shipped = name == SHIPPED;
                let fixed = self.picker.is_fixed_width(&name);
                div()
                    .id(("font", rank))
                    .flex()
                    .flex_col()
                    .h(px(ROW))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .overflow_hidden()
                    .when(rank == selected, |row| row.bg(selection))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .whitespace_nowrap()
                            .child(SharedString::from(name.clone()))
                            .when(shipped, |row| {
                                row.child(
                                    div().opacity(0.6).child(language.text(Text::FontShipped)),
                                )
                            })
                            .when(!fixed, |row| {
                                row.child(
                                    div().opacity(0.6).child(language.text(Text::FontNotFixed)),
                                )
                            }),
                    )
                    // The text of the terminals, in this font.
                    .child(
                        div()
                            .font_family(SharedString::from(name))
                            .text_size(px(16.0))
                            .whitespace_nowrap()
                            .child(language.text(Text::FontSample)),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.picker.select(rank);
                        view.show(cx);
                    }))
            })
            .collect()
    }
}

/// The height of a row of the list: its name, then its sample.
const ROW: f32 = 60.0;

impl Render for FontView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let ring = appearance::colour(theme.focus_ring());
        let language = cx.global::<Preferences>().language;
        let count = self.picker.names().len();

        let composing = self.composing.clone();
        let (shown, cursor) = self.field.shown(&composing);
        let field = FieldLine {
            id: ("font-search", 0),
            text: shown,
            placeholder: Some(language.text(Text::FontsSearch).into()),
            cursor,
            active: self.focus.is_focused(window),
            selected: self
                .field
                .shown_selection()
                .filter(|_| composing.is_empty()),
            onwards: false,
            among: false,
            clickable: composing.is_empty(),
            padding: px(8.0),
            cursor_height: px(18.0),
            selection: appearance::colour(theme.selection),
        }
        .draw(cx.listener(|view, pointer: &Pointer, window, cx| {
            window.focus(&view.focus, cx);
            pointer.act_on(&mut view.field, cx);
            cx.notify();
        }))
        .size_full();
        // Receives the text of the input method while the list has the focus.
        let input = {
            let view = cx.entity();
            let focus = self.focus.clone();
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                },
            )
            .absolute()
            .size_full()
        };
        let search = div()
            .relative()
            .flex_none()
            .h(px(30.0))
            .rounded_md()
            .border_1()
            .border_color(ring)
            .child(input)
            .child(field);

        // Every font, not only those a terminal suits.
        let shows_all = self.picker.shows_all();
        let selection = appearance::colour(theme.selection);
        let all = div()
            .id("show-all")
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
                    .border_color(if shows_all { ring } else { text })
                    .when(shows_all, |tick| tick.bg(selection).child("✓")),
            )
            .child(language.text(Text::FontsShowAll))
            .on_click(cx.listener(|view, _, _, cx| {
                let all = !view.picker.shows_all();
                view.picker.set_show_all(all);
                view.show(cx);
            }));

        let list = if count == 0 {
            div()
                .flex_1()
                .p_2()
                .opacity(0.6)
                .child(language.text(Text::FontsNone))
                .into_any_element()
        } else {
            uniform_list("fonts", count, cx.processor(Self::rows))
                .h(px(ROW * 7.0))
                .track_scroll(&self.scroll)
                .into_any_element()
        };

        let button = |id: &'static str, label: Text| {
            let look = if id == "apply" {
                Look::Main
            } else {
                Look::Plain
            };
            ui::button(id, language.text(label), look, false, theme)
        };
        let buttons = div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                button("apply", Text::Apply).on_click(cx.listener(|view, _, _, cx| view.apply(cx))),
            )
            .child(
                button("cancel", Text::Cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.close(cx))),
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
                card.w(px(560.0))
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
                    .child(language.text(Text::FontsTitle))
            }))
            .child(search)
            .child(all)
            .child(list)
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .opacity(0.7)
                    .child(language.text(if shows_all {
                        Text::FontsAllWarning
                    } else {
                        Text::FontsSearchHint
                    })),
            )
            .child(buttons);

        if self.embedded {
            return div()
                .size_full()
                .min_h_0()
                .text_color(text)
                .text_size(px(13.0))
                .track_focus(&self.focus)
                .key_context("Fonts")
                .on_key_down(cx.listener(Self::key_down))
                .on_action(cx.listener(Self::paste_clipboard))
                .on_action(cx.listener(Self::copy))
                .on_action(cx.listener(Self::cut))
                .on_action(cx.listener(Self::select_all))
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
            // Light enough for the terminal underneath to show the font.
            .bg(rgba(0x0000_0022))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Fonts")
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
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::select_all))
            .child(card)
            .into_any_element()
    }
}

text_input!(FontView);

/// Text composed by the input method goes to the field once committed.
impl TextInput for FontView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.field.insert(text);
        self.searched(cx);
    }
}
