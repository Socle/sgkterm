// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the snippets, at the side of the terminals.

use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementInputHandler, EventEmitter, FocusHandle,
    Focusable, HighlightStyle, KeyDownEvent, ScrollHandle, SharedString, StyledText, Window,
    canvas, div, prelude::*, px,
};
use sgkterm_core::{
    i18n::{Language, Text},
    shortcuts::System,
    snippet_list::{SnippetAction, SnippetEntry, SnippetList},
    snippets::Sending,
    theme::Theme,
};

use crate::{
    Preferences,
    actions::{ClosePane, Copy, Cut, Paste, QuickConnect, SelectAll},
    appearance,
    field_line::{FieldLine, Pointer},
    icons::Icon,
    keys, saved, side_view,
    text_input::{TextInput, text_input},
};

/// What the panel tells the window.
pub enum SnippetsEvent {
    /// The user closes it.
    Closed,
    /// The user wants the keyboard back in the terminal.
    Leave,
    /// The user wants a snippet sent.
    Send(u64, Sending),
    /// The user wants a new snippet.
    New,
    /// The user wants a snippet changed.
    Edit(u64),
}

/// The snippets on screen.
pub struct SnippetsView {
    pub list: SnippetList,
    /// What went wrong with the file.
    problem: Option<String>,
    focus: FocusHandle,
    /// Text being composed by the input method.
    composing: String,
    scroll: ScrollHandle,
}

impl EventEmitter<SnippetsEvent> for SnippetsView {}

impl Focusable for SnippetsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SnippetsView {
    /// Shows the snippets, on one of them when given.
    pub fn new(chosen: Option<u64>, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            list: SnippetList::new(Default::default()),
            problem: None,
            focus: cx.focus_handle(),
            composing: String::new(),
            scroll: ScrollHandle::new(),
        };
        view.reload(chosen, cx);
        view
    }

    /// Reads the file again, keeping what is searched, and chooses a snippet
    /// when given.
    pub fn reload(&mut self, chosen: Option<u64>, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        match saved::snippets(language) {
            Ok(snippets) => {
                self.list.show(snippets);
                self.problem = None;
            }
            Err(problem) => self.problem = Some(problem),
        }
        if let Some(id) = chosen {
            self.list.choose_id(id);
            self.reveal(language);
        }
        cx.notify();
    }

    /// Scrolls to the chosen snippet, below the names of the folders.
    fn reveal(&self, language: Language) {
        let mut folder = String::new();
        let mut item = 0;
        for entry in self.list.entries(language) {
            if entry.folder != folder {
                folder = entry.folder;
                item += 1;
            }
            if entry.chosen {
                self.scroll.scroll_to_item(item);
                return;
            }
            item += 1;
        }
    }

    fn send(&mut self, sending: Sending, cx: &mut Context<Self>) {
        if let Some(snippet) = self.list.chosen() {
            cx.emit(SnippetsEvent::Send(snippet.id, sending));
        }
    }

    /// Does what a button of a snippet asks.
    fn act(&mut self, id: u64, action: SnippetAction, cx: &mut Context<Self>) {
        if action == SnippetAction::Remove {
            if let Some(id) = self.list.request_removal_of(id) {
                self.remove(id, cx);
            }
            cx.notify();
            return;
        }
        self.list.choose_id(id);
        match action {
            SnippetAction::Execute => self.send(Sending::Execute, cx),
            SnippetAction::Insert => self.send(Sending::Insert, cx),
            SnippetAction::Copy => {
                if let Some(text) = self.list.text_to_copy(id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            SnippetAction::Edit => cx.emit(SnippetsEvent::Edit(id)),
            SnippetAction::Remove => {}
        }
        cx.notify();
    }

    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        match saved::remove_snippet(id, language) {
            Ok(snippets) => self.list.show(snippets),
            Err(problem) => self.problem = Some(problem),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        let chosen = self.list.chosen().map(|snippet| snippet.id);
        match keystroke.key.as_str() {
            "up" => self.list.previous(),
            "down" => self.list.next(),
            "enter" if command => self.send(Sending::Execute, cx),
            "enter" => self.send(Sending::Insert, cx),
            "e" if command => {
                if let Some(id) = chosen {
                    self.act(id, SnippetAction::Edit, cx);
                }
            }
            "backspace" if command => {
                if let Some(id) = chosen {
                    self.act(id, SnippetAction::Remove, cx);
                }
            }
            "escape" if self.list.armed() => self.list.withdraw(),
            "escape" => cx.emit(SnippetsEvent::Leave),
            // What the keys type comes from the input method.
            _ => {
                let Some(edit) = keys::field_edit(keystroke) else {
                    return;
                };
                if self.list.search.apply(edit) {
                    self.list.searched();
                }
            }
        }
        self.reveal(cx.global::<Preferences>().language);
        cx.stop_propagation();
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.list.search.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.list.search.cut() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.list.searched();
            cx.notify();
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.list.search.select_all();
        cx.notify();
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_text(text.trim(), cx);
        }
    }
}

impl SnippetsView {
    /// A snippet of the list: its name and buttons, then its command.
    fn card(rank: usize, entry: SnippetEntry, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = entry.id;
        let accent = appearance::colour(theme.accent());
        let buttons: Vec<_> = entry
            .buttons
            .into_iter()
            .enumerate()
            .map(|(at, button)| {
                let action = button.action;
                let drawing = match action {
                    SnippetAction::Execute => Icon::Run,
                    SnippetAction::Insert => Icon::Typed,
                    SnippetAction::Copy => Icon::Copy,
                    SnippetAction::Edit => Icon::Edit,
                    SnippetAction::Remove => Icon::Remove,
                };
                side_view::button(
                    // An armed button is another one: what it says is read anew.
                    (
                        "snippet-button",
                        rank * 16 + at * 2 + usize::from(button.armed),
                    ),
                    drawing,
                    button.tooltip,
                    button.armed,
                    theme,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    // Not a click on the card as well.
                    cx.stop_propagation();
                    view.act(id, action, cx);
                }))
            })
            .collect();
        let lines: Vec<_> = entry
            .lines
            .into_iter()
            .map(|line| {
                let mut text = String::new();
                let mut colours = Vec::with_capacity(line.len());
                for span in line {
                    let start = text.len();
                    text.push_str(&span.text);
                    let colour = appearance::colour(theme.syntax(span.token));
                    let style = HighlightStyle {
                        color: Some(colour),
                        ..HighlightStyle::default()
                    };
                    colours.push((start..text.len(), style));
                }
                div()
                    .min_h(px(16.0))
                    .child(StyledText::new(text).with_highlights(colours))
            })
            .collect();
        let muted = appearance::colour(theme.muted());
        div()
            .id(("snippet", rank))
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .pl_2p5()
            .pr_1p5()
            .py_1p5()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(if entry.chosen {
                accent
            } else {
                appearance::colour(theme.border())
            })
            .bg(appearance::colour(theme.chrome))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(SharedString::from(entry.name)),
                    )
                    .children(buttons),
            )
            .children((!entry.tags.is_empty()).then(|| {
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(SharedString::from(entry.tags.join(" · ")))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .font_family(appearance::FONT_FAMILY)
                    .text_size(px(12.0))
                    .children(lines),
            )
            .children(entry.more.map(|more| {
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(SharedString::from(more))
            }))
            .on_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
                view.list.choose(rank);
                if event.click_count() == 2 {
                    view.send(Sending::Insert, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for SnippetsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let muted = appearance::colour(theme.muted());
        let danger = appearance::colour(theme.ansi[1]);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let focused = self.focus.is_focused(window);

        let composing = self.composing.clone();
        let (shown, cursor) = self.list.search.shown(&composing);
        let search = FieldLine {
            id: ("snippet-search", 0),
            text: shown,
            placeholder: Some(language.text(Text::SnippetSearch).into()),
            cursor,
            active: focused,
            selected: self
                .list
                .search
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
            pointer.act_on(&mut view.list.search, cx);
            cx.notify();
        }))
        .size_full();

        let entries = self.list.entries(language);
        let empty =
            (entries.is_empty() && self.problem.is_none()).then(|| language.text(Text::NoSnippets));
        let mut folder = String::new();
        let mut cards = Vec::new();
        for (rank, entry) in entries.into_iter().enumerate() {
            if entry.folder != folder {
                folder.clone_from(&entry.folder);
                cards.push(
                    div()
                        .flex_none()
                        .pt_1()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(SharedString::from(folder.clone()))
                        .into_any_element(),
                );
            }
            cards.push(Self::card(rank, entry, theme, cx));
        }

        // Receives the text of the input method while the panel has the focus.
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

        let new = side_view::button(
            "new-snippet",
            Icon::New,
            language.text(Text::NewSnippetTitle).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SnippetsEvent::New)));
        let close = side_view::button(
            "close-snippets",
            Icon::Close,
            language.text(Text::Close).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SnippetsEvent::Closed)));

        side_view::frame(theme)
            .track_focus(&self.focus)
            .key_context("Snippets")
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::select_all))
            // Here, the shortcut of a new connection makes a new snippet, and
            // the one closing a pane closes the panel.
            .on_action(cx.listener(|_, _: &QuickConnect, _, cx| cx.emit(SnippetsEvent::New)))
            .on_action(cx.listener(|_, _: &ClosePane, _, cx| cx.emit(SnippetsEvent::Closed)))
            .child(input)
            .child(side_view::header(
                language.text(Text::SnippetsTitle),
                [new, close],
                theme,
            ))
            .child(
                div()
                    .flex_none()
                    .mx_2()
                    .mt_2()
                    .h(px(30.0))
                    .rounded_md()
                    .border_1()
                    .border_color(if focused { ring } else { border })
                    .child(search),
            )
            .children(self.problem.clone().map(|problem| {
                div()
                    .flex_none()
                    .px_3()
                    .pt_2()
                    .text_color(danger)
                    .child(SharedString::from(problem))
            }))
            .child(
                div()
                    .id("snippet-rows")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_1p5()
                    .min_h_0()
                    .p_2()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(cards)
                    .children(empty.map(|empty| div().text_color(muted).child(empty))),
            )
            .child(side_view::keys(
                language.keyed(Text::SnippetKeys, System::here()),
                theme,
            ))
    }
}

text_input!(SnippetsView);

/// Text composed by the input method goes to the search.
impl TextInput for SnippetsView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.list.search.insert(text);
        self.list.searched();
        cx.notify();
    }
}
