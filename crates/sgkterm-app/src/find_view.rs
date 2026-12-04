// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar that searches a terminal. What it looks for and what it found are
//! those of the core; this view draws them and passes on the keyboard.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, MouseButton, Pixels, Point, SharedString, UTF16Selection,
    Window, canvas, div, prelude::*, px,
};
use sgkterm_core::{dialog::TextField, search::FindBar, terminal::Step};

use crate::{
    Preferences,
    actions::{Copy, Cut, Paste, SelectAll},
    appearance,
    field_line::{FieldLine, Pointer},
    keys,
    ui::{self, Look},
};

/// What the bar asks of its terminal.
pub enum FindEvent {
    /// Look for what is typed.
    Search(Step),
    /// The user is done.
    Closed,
}

/// A search bar on screen.
pub struct FindView {
    /// What is looked for, and what came of it.
    pub bar: FindBar,
    focus: FocusHandle,
    /// Text being composed by the input method.
    composing: String,
}

impl EventEmitter<FindEvent> for FindView {}

impl Focusable for FindView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FindView {
    /// An empty bar.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            bar: FindBar::default(),
            focus: cx.focus_handle(),
            composing: String::new(),
        }
    }

    /// Edits the field, then searches again if the text changed.
    fn edit(&mut self, edit: impl FnOnce(&mut TextField), cx: &mut Context<Self>) {
        let before = self.bar.field.text().to_owned();
        edit(&mut self.bar.field);
        if self.bar.field.text() != before {
            cx.emit(FindEvent::Search(Step::Stay));
        }
        cx.notify();
    }

    /// Handles the keys that move and edit. The others are left to the input
    /// method, which types them.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "enter" if keystroke.modifiers.shift => cx.emit(FindEvent::Search(Step::Newer)),
            "enter" | "up" => cx.emit(FindEvent::Search(Step::Older)),
            "down" => cx.emit(FindEvent::Search(Step::Newer)),
            "escape" => cx.emit(FindEvent::Closed),
            _ => {
                let Some(edit) = keys::field_edit(keystroke) else {
                    return;
                };
                self.edit(
                    |field| {
                        field.apply(edit);
                    },
                    cx,
                );
            }
        }
        cx.stop_propagation();
    }

    /// Copies what is selected in the field; with nothing selected there, the
    /// terminal underneath copies its own.
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        match self.bar.field.selected_text() {
            Some(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned())),
            None => cx.propagate(),
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let mut taken = None;
        self.edit(|field| taken = field.cut(), cx);
        if let Some(text) = taken {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(TextField::select_all, cx);
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let line = text.lines().next().unwrap_or_default();
            self.edit(|field| field.insert(line), cx);
        }
    }
}

impl Render for FindView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let chrome = appearance::colour(theme.chrome);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let focused = self.focus.is_focused(window);

        let composing = if focused { self.composing.as_str() } else { "" };
        let (shown, cursor) = self.bar.field.shown(composing);
        let line = FieldLine {
            id: ("find-line", 0),
            text: shown,
            placeholder: None,
            cursor,
            active: focused,
            selected: self
                .bar
                .field
                .shown_selection()
                .filter(|_| composing.is_empty()),
            onwards: false,
            among: false,
            clickable: composing.is_empty(),
            padding: px(8.0),
            cursor_height: px(16.0),
            selection,
        }
        .draw(cx.listener(|view, pointer: &Pointer, window, cx| {
            window.focus(&view.focus, cx);
            pointer.act_on(&mut view.bar.field, cx);
            cx.notify();
        }))
        .size_full();

        // Receives the text of the input method while the bar has the focus.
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
        let field = div()
            .relative()
            .w(px(220.0))
            .h(px(26.0))
            .rounded_md()
            .border_1()
            .border_color(if focused { ring } else { chrome })
            .child(input)
            .child(line);

        let button = |id: &'static str, label: &'static str| {
            ui::button(id, label, Look::Plain, false, theme)
        };

        div()
            .absolute()
            .top(px(8.0))
            .right(px(8.0))
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .rounded_xl()
            .border_1()
            .border_color(border)
            .bg(paper)
            .shadow_lg()
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Find")
            // What happens here is not for the terminal underneath.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    window.focus(&view.focus, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::select_all))
            .child(field)
            .children(
                self.bar
                    .outcome(language)
                    .map(|outcome| div().child(SharedString::from(outcome))),
            )
            .child(
                button("older", "↑")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FindEvent::Search(Step::Older)))),
            )
            .child(
                button("newer", "↓")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FindEvent::Search(Step::Newer)))),
            )
            .child(
                button("close-find", "×")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FindEvent::Closed))),
            )
    }
}

/// Text composed by the input method goes to the field once committed.
impl EntityInputHandler for FindView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.composing.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing.clear();
        if !text.is_empty() {
            self.edit(|field| field.insert(text), cx);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        new_text.clone_into(&mut self.composing);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
