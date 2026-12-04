// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command palette on screen. What it lists and finds is that of the core;
//! this view draws it and passes on the keyboard and the mouse.

use gpui::{
    App, ClipboardItem, Context, ElementInputHandler, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, ScrollHandle, SharedString, Window, canvas, div, prelude::*, px,
    rgba,
};
use sgkterm_core::{
    i18n::Text,
    palette::{Palette, Target},
};

use crate::{
    Preferences,
    actions::{Copy, Cut, Paste, SelectAll},
    appearance,
    field_line::{FieldLine, Pointer},
    keys,
    text_input::{TextInput, text_input},
};

/// What the palette tells its window.
pub enum PaletteEvent {
    /// The user asks for this.
    Chosen(Target),
    /// The user is done.
    Closed,
}

/// A palette on screen.
pub struct PaletteView {
    palette: Palette,
    /// What kept some lines from being listed.
    problem: Option<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Text being composed by the input method.
    composing: String,
}

impl EventEmitter<PaletteEvent> for PaletteView {}

impl Focusable for PaletteView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PaletteView {
    /// Shows a palette.
    pub fn new(palette: Palette, problem: Option<String>, cx: &mut Context<Self>) -> Self {
        Self {
            palette,
            problem,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            composing: String::new(),
        }
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.palette.chosen() {
            cx.emit(PaletteEvent::Chosen(target.clone()));
        }
    }

    /// Brings the chosen line into view.
    fn reveal(&self) {
        if let Some(rank) = self.palette.selected() {
            self.scroll.scroll_to_item(rank);
        }
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        self.palette.searched();
        self.reveal();
        cx.notify();
    }

    /// Handles the keys that move around and edit. The others are left to the
    /// input method, which types them.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "up" => self.palette.previous(),
            "down" => self.palette.next(),
            "enter" => self.choose(cx),
            "escape" => cx.emit(PaletteEvent::Closed),
            // What the keys type comes from the input method.
            _ => {
                let Some(edit) = keys::field_edit(keystroke) else {
                    return;
                };
                if self.palette.field.apply(edit) {
                    self.palette.searched();
                }
            }
        }
        self.reveal();
        cx.stop_propagation();
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.palette.field.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.palette.field.cut() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.searched(cx);
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.palette.field.select_all();
        cx.notify();
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_text(text.lines().next().unwrap_or_default(), cx);
        }
    }
}

impl Render for PaletteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let ring = appearance::colour(theme.focus_ring());
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let selected = self.palette.selected();

        let composing = self.composing.clone();
        let (shown, cursor) = self.palette.field.shown(&composing);
        let field = FieldLine {
            id: ("palette-search", 0),
            text: shown,
            placeholder: Some(language.text(Text::PaletteSearch).into()),
            cursor,
            active: self.focus.is_focused(window),
            selected: self
                .palette
                .field
                .shown_selection()
                .filter(|_| composing.is_empty()),
            onwards: false,
            among: false,
            clickable: composing.is_empty(),
            padding: px(8.0),
            cursor_height: px(18.0),
            selection,
        }
        .draw(cx.listener(|view, pointer: &Pointer, window, cx| {
            window.focus(&view.focus, cx);
            pointer.act_on(&mut view.palette.field, cx);
            cx.notify();
        }))
        .size_full();

        // Receives the text of the input method while the palette has the focus.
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

        let rows: Vec<_> = self
            .palette
            .rows()
            .into_iter()
            .enumerate()
            .map(|(rank, row)| {
                div()
                    .id(("palette-line", rank))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(selected == Some(rank), |line| line.bg(selection))
                    .hover(|style| style.bg(selection))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(360.0))
                            .truncate()
                            .child(SharedString::from(row.title)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(11.0))
                            .opacity(0.7)
                            .truncate()
                            .child(SharedString::from(row.detail)),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.palette.select(rank);
                        view.choose(cx);
                    }))
            })
            .collect();
        let nothing = rows.is_empty().then(|| language.text(Text::PaletteNothing));

        let card = div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(600.0))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .p_3()
            .rounded_xl()
            .border_1()
            .border_color(border)
            .bg(paper)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(30.0))
                    .rounded_md()
                    .border_1()
                    .border_color(ring)
                    .child(input)
                    .child(field),
            )
            .children(
                self.problem
                    .clone()
                    .map(|problem| div().flex_none().child(SharedString::from(problem))),
            )
            .child(
                div()
                    .id("palette-lines")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .children(nothing.map(|nothing| div().opacity(0.7).child(nothing)))
            .children(self.palette.left_out(language).map(|left| {
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .opacity(0.7)
                    .child(SharedString::from(left))
            }));

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            // It stays in place while the list shortens.
            .justify_start()
            .p_4()
            .bg(rgba(0x0000_0066))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Palette")
            .occlude()
            // A click beside it closes it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.emit(PaletteEvent::Closed);
                }),
            )
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::select_all))
            .child(card)
    }
}

text_input!(PaletteView);

/// Text composed by the input method goes to the field once committed.
impl TextInput for PaletteView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.palette.field.insert(text);
        self.searched(cx);
    }
}
