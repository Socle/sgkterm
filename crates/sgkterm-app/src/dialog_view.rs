// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A dialog drawn over what it is about. Its content and focus are those of the
//! core; this view draws them and passes on the keyboard and the mouse.

use crate::file_window;
use std::collections::HashMap;
use std::{cell::Cell, io, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, ElementInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathPromptOptions, Pixels, Point, ScrollHandle, SharedString, Subscription, Window, anchored,
    canvas, deferred, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    dialog::{Choice, Dialog, Role, RowList, TagOrigin, Target, TextField},
    geometry,
    i18n::Text,
    recent,
    ssh::printable,
    text_area::{Movement, TextArea},
    theme::{Rgb, Theme, tag_colour},
    themes::{hsv_to_rgb, parse_hex, rgb_to_hsv},
    vault::SecretId,
};
use sgkterm_macos::SecureInput;

use crate::{
    Preferences,
    actions::{Copy, Cut, Paste, SelectAll},
    appearance,
    field_line::{FieldLine, Pointer},
    icons, keys, preferences,
    text_input::{TextInput, text_input},
    text_menu,
    ui::{self, Look},
};

/// What a dialog tells whoever opened it.
pub enum DialogEvent {
    /// The user chose what to do.
    Chosen(Role),
}

/// What is said under a field or a choice.
fn hint(text: String) -> gpui::Div {
    div()
        .opacity(0.6)
        .text_size(px(11.0))
        .child(SharedString::from(text))
}

/// Widths of a form with pages: the card, the labels and what is said of where
/// a value comes from. What is set takes what is left between them.
const PAGED_WIDTH: f32 = 640.0;
const LABEL_WIDTH: f32 = 140.0;
const ORIGIN_WIDTH: f32 = 130.0;

/// A line of a form with pages: what is asked, where it is set, and where its
/// value comes from.
fn row(label: String, control: AnyElement, origin: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap_2()
        .child(
            div()
                .flex_none()
                .w(px(LABEL_WIDTH))
                .pt(px(5.0))
                .child(SharedString::from(label)),
        )
        .child(div().flex_1().min_w_0().child(control))
        .child(
            div()
                .flex_none()
                .w(px(ORIGIN_WIDTH))
                .pt(px(5.0))
                .children(origin),
        )
        .into_any_element()
}

/// A dialog on screen.
pub struct DialogView {
    /// What is shown, and what was typed.
    pub dialog: Dialog,
    /// Whether the form is a page of another window, drawn in place.
    embedded: bool,
    /// The button drawn above the others.
    main: Option<Role>,
    focus: FocusHandle,
    /// Text being composed by the input method.
    composing: String,
    /// Position of the list of suggestions.
    scroll: ScrollHandle,
    /// Position of what is between the title and the buttons.
    body: ScrollHandle,
    /// Position of the open list of options.
    options: ScrollHandle,
    /// What was last scrolled to.
    revealed: Option<Target>,
    /// Position of the listed rows.
    rows: ScrollHandle,
    /// Whether what scrolls has been measured, by drawing it once.
    measured: bool,
    area_scroll: ScrollHandle,
    /// Held while a secret is being typed.
    secure: Option<SecureInput>,
    /// What tells that the keyboard went elsewhere.
    watching: Vec<Subscription>,
    /// The colours of the form of a theme as last read, for the sample.
    sampled: Option<Theme>,
    /// What the dialog held when it was shown, to tell whether it was changed.
    shown: String,
    /// Whether a click beside the form has been warned about: the next one
    /// discards what was typed.
    warned: bool,
    /// The hue, saturation and value being chosen, and for which field: a grey
    /// keeps the hue it had.
    hsv: Option<(usize, (f64, f64, f64))>,
    /// What the pointer is moving, between pressing and releasing.
    picking: Option<Picked>,
    /// Where the square and the slider of the picker were last drawn.
    square: Rc<Cell<Bounds<Pixels>>>,
    slider: Rc<Cell<Bounds<Pixels>>>,
}

/// What the pointer moves in the picker of a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picked {
    /// The square of saturation and value.
    Square,
    /// The slider of hue.
    Slider,
    /// The slider of opacity.
    Opacity,
}

impl EventEmitter<DialogEvent> for DialogView {}

impl Focusable for DialogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView {
    /// Shows a dialog.
    pub fn new(dialog: Dialog, cx: &mut Context<Self>) -> Self {
        Self {
            embedded: false,
            // Asked now: where the keyboard goes next says nothing of it.
            main: dialog.main_role(),
            shown: dialog.state(),
            warned: false,
            dialog,
            focus: cx.focus_handle(),
            composing: String::new(),
            scroll: ScrollHandle::new(),
            body: ScrollHandle::new(),
            options: ScrollHandle::new(),
            rows: ScrollHandle::new(),
            measured: false,
            revealed: None,
            area_scroll: ScrollHandle::new(),
            secure: None,
            watching: Vec::new(),
            sampled: None,
            hsv: None,
            picking: None,
            square: Rc::default(),
            slider: Rc::default(),
        }
    }

    /// Makes the form a page of another window, drawn in place.
    pub fn embed(&mut self) {
        self.embedded = true;
    }

    /// A click beside the dialog: it closes a form that was not changed. One that
    /// was is warned about first, then closed by the next click.
    fn outside_click(&mut self, cx: &mut Context<Self>) {
        if !self.dialog.can_be_dismissed() {
            return;
        }
        if self.dialog.state() == self.shown || self.warned {
            self.choose(Role::Cancel, cx);
            return;
        }
        self.warned = true;
        let language = cx.global::<Preferences>().language;
        let said = language.text(Text::UnsavedChanges).to_owned();
        self.dialog.notice = Some(match self.dialog.notice.take() {
            Some(before) => format!("{said} {before}"),
            None => said,
        });
        cx.notify();
    }

    /// The hue, saturation and value of the colour of a field: those chosen when
    /// they still give that colour, else those the colour has, a grey keeping
    /// the hue it had.
    fn hsv_of(&self, rank: usize, colour: Rgb) -> (f64, f64, f64) {
        let held = self
            .hsv
            .filter(|(held, _)| *held == rank)
            .map(|(_, hsv)| hsv);
        if let Some(hsv) = held
            && hsv_to_rgb(hsv.0, hsv.1, hsv.2) == colour
        {
            return hsv;
        }
        let (hue, saturation, value) = rgb_to_hsv(colour);
        match held {
            Some((kept, ..)) if saturation == 0.0 || value == 0.0 => (kept, saturation, value),
            _ => (hue, saturation, value),
        }
    }

    /// Moves what the pointer holds in the picker of the colour that has the
    /// keyboard, and writes the colour in its field.
    fn pick(&mut self, picked: Picked, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Target::Field(rank) = self.dialog.target() else {
            return;
        };
        if picked == Picked::Opacity {
            let bounds = self.slider.get();
            let along = f64::from((position.x - bounds.origin.x) / bounds.size.width);
            let least = f64::from(sgkterm_core::theme::LEAST_OPACITY);
            // Rounding to a percent is the intent.
            let opacity = (least + along.clamp(0.0, 1.0) * (100.0 - least)).round() as u8;
            if let Some(field) = self.dialog.fields.get_mut(rank) {
                field.input.preset(&opacity.to_string());
            }
            cx.notify();
            return;
        }
        let Some(field) = self.dialog.fields.get(rank).filter(|f| f.swatch) else {
            return;
        };
        let current = parse_hex(field.input.text()).unwrap_or_default();
        let (mut hue, mut saturation, mut value) = self.hsv_of(rank, current);
        let along = |bounds: Bounds<Pixels>| {
            let x = (position.x - bounds.origin.x) / bounds.size.width;
            let y = (position.y - bounds.origin.y) / bounds.size.height;
            (f64::from(x).clamp(0.0, 1.0), f64::from(y).clamp(0.0, 1.0))
        };
        match picked {
            Picked::Square => {
                let (x, y) = along(self.square.get());
                (saturation, value) = (x, 1.0 - y);
            }
            Picked::Slider => hue = along(self.slider.get()).0 * 359.999,
            Picked::Opacity => {}
        }
        let colour = hsv_to_rgb(hue, saturation, value);
        self.hsv = Some((rank, (hue, saturation, value)));
        if let Some(field) = self.dialog.fields.get_mut(rank) {
            field.input.preset(&format!(
                "#{:02x}{:02x}{:02x}",
                colour.r, colour.g, colour.b
            ));
        }
        cx.notify();
    }

    /// Keeps other programs from reading the keyboard while, and only while, a
    /// secret is being typed here.
    fn protect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching.is_empty() {
            // A dialog that is no longer drawn still has to let go.
            let focus = self.focus.clone();
            self.watching = vec![
                cx.on_blur(&focus, window, Self::protect),
                cx.observe_window_activation(window, Self::protect),
            ];
        }
        let wanted = self.dialog.typing_secret()
            && self.focus.is_focused(window)
            && window.is_window_active();
        if !wanted {
            self.secure = None;
        } else if self.secure.is_none() {
            self.secure = SecureInput::start();
        }
    }

    /// Asks for a folder of this computer and puts it in the field of that
    /// rank. Where the system gives no such window, the field is still typed.
    fn choose_folder(&mut self, rank: usize, cx: &mut Context<Self>) {
        let file = self
            .dialog
            .fields
            .get(rank)
            .is_some_and(|field| field.picks_file);
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let Some(folders) = file_window::chosen(chosen, cx).await else {
                return;
            };
            let Some(folder) = folders.first().and_then(|folder| folder.to_str()) else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                view.dialog.folder_chosen(rank, folder);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the open list takes several of its options.
    fn opened_takes_several(&self) -> bool {
        let open = self.dialog.opened();
        let choice = open.and_then(|(rank, _)| self.dialog.choices.get(rank));
        choice.is_some_and(Choice::takes_several)
    }

    fn choose(&mut self, role: Role, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.emit(DialogEvent::Chosen(role));
    }

    /// Applies an edit to the focused field.
    fn edit(&mut self, edit: impl FnOnce(&mut TextField), cx: &mut Context<Self>) {
        if let Some(field) = self.dialog.field_mut() {
            edit(field);
            self.dialog.edited();
            cx.notify();
        }
    }

    /// Handles the keys of the field of several lines; says whether it did.
    fn area_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.dialog.target() != Target::Area {
            return false;
        }
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        let extend = keystroke.modifiers.shift;
        if keystroke.key == "enter" && command {
            self.choose(Role::Accept, cx);
            return true;
        }
        if keystroke.key == "enter" {
            // It breaks a line, and chooses nothing.
            let _ = self.dialog.submit();
        } else if let Some(area) = self.dialog.area_mut() {
            match keystroke.key.as_str() {
                "up" if !command => area.go(Movement::Up, extend),
                "down" if !command => area.go(Movement::Down, extend),
                _ => match keys::field_edit(keystroke) {
                    Some(edit) => {
                        area.apply(edit);
                    }
                    None => return false,
                },
            }
        }
        self.area_scroll.scroll_to_item(
            self.dialog
                .area
                .as_ref()
                .map_or(0, |area| area.position().0),
        );
        self.reveal();
        cx.notify();
        true
    }

    /// Handles the keys that move around and edit. The others are left to the
    /// input method, which types them.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        if self.area_key(keystroke, cx) {
            cx.stop_propagation();
            return;
        }
        if self.dialog.opened().is_some() {
            match keystroke.key.as_str() {
                // Ticks, where several options are taken together.
                "space" if self.opened_takes_several() => drop(self.dialog.submit()),
                "up" => self.dialog.highlight(false),
                "down" => self.dialog.highlight(true),
                // Picks the highlighted option.
                "enter" => drop(self.dialog.submit()),
                "escape" => drop(self.dialog.close_choice()),
                "tab" if keystroke.modifiers.shift => self.dialog.previous(),
                "tab" => self.dialog.next(),
                "backspace" => self.dialog.seek_back(),
                // What is typed reaches an option.
                _ => return,
            }
            self.reveal();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let on_button = matches!(self.dialog.target(), Target::Button(_));
        // A proposal highlighted among the tags is walked with the arrows.
        let proposing = !self.dialog.tag_suggestions().is_empty();
        let highlighted = proposing && self.dialog.suggested_tag().is_some();
        let listing = self.dialog.target() == Target::Table;
        let on_choice = match self.dialog.target() {
            Target::Choice(rank) => Some(rank),
            _ => None,
        };
        let on_pages = self.dialog.target() == Target::Pages;
        match keystroke.key.as_str() {
            "left" if on_pages => self.turn_page(false),
            "right" if on_pages => self.turn_page(true),
            "tab" if !command => {
                if keystroke.modifiers.shift {
                    self.dialog.previous();
                } else {
                    self.dialog.next();
                }
            }
            "enter" => {
                self.scroll.scroll_to_item(0);
                if let Some(role) = self.dialog.submit() {
                    self.choose(role, cx);
                }
            }
            "space" if matches!(self.dialog.target(), Target::Toggle(_)) => {
                if let Target::Toggle(rank) = self.dialog.target() {
                    self.dialog.toggle_option(rank);
                }
            }
            "space" if matches!(self.dialog.target(), Target::AddRow(_)) => {
                if let Target::AddRow(list) = self.dialog.target() {
                    self.dialog.add_row(list);
                }
            }
            "space" if on_button => {
                if let Some(role) = self.dialog.submit() {
                    self.choose(role, cx);
                }
            }
            "space" | "down" | "up" if on_choice.is_some() => {
                self.dialog.open_choice(on_choice.unwrap_or_default());
            }
            "left" if on_choice.is_some() => self.cycle(on_choice, false),
            "right" if on_choice.is_some() => self.cycle(on_choice, true),
            "up" if listing => self.dialog.suggest_previous(),
            "down" if listing => self.dialog.suggest_next(),
            "space" if listing => self.dialog.mark_row(),
            "a" if command && listing => self.dialog.mark_all_rows(),
            "backspace" | "delete" if listing => self.choose(Role::RemoveRule, cx),
            // Escape first lets go of the selection.
            "escape" if self.dialog.clear_row_marks() => {}
            "up" if proposing => self.dialog.suggest_previous(),
            "down" if proposing => self.dialog.suggest_next(),
            "left" if highlighted => self.dialog.suggest_previous(),
            "right" if highlighted => self.dialog.suggest_next(),
            // With nothing typed, Backspace takes off the last chip.
            "backspace" if self.dialog.delete_backward() => {}
            // Escape first lets go of a half typed tag.
            "escape" => {
                if !self.dialog.dismiss_typing() {
                    self.choose(Role::Cancel, cx);
                }
            }
            "up" if !self.dialog.suggestions().is_empty() => self.dialog.suggest_previous(),
            "down" if !self.dialog.suggestions().is_empty() => self.dialog.suggest_next(),
            // A long report is read with the arrows, from the buttons.
            "up" if on_button => self.scroll_body(40.0),
            "down" if on_button => self.scroll_body(-40.0),
            "left" if on_button => self.dialog.previous(),
            "right" if on_button => self.dialog.next(),
            _ => {
                let edit = keys::field_edit(keystroke);
                let Some(edit) = edit.filter(|_| self.dialog.field_mut().is_some()) else {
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
        if let Some(rank) = self.dialog.suggested() {
            self.scroll.scroll_to_item(rank);
        }
        self.reveal();
        cx.stop_propagation();
        cx.notify();
    }

    /// Moves what is between the title and the buttons.
    fn scroll_body(&mut self, by: f32) {
        let mut offset = self.body.offset();
        let lowest = -self.body.max_offset().y;
        offset.y = (offset.y + px(by)).clamp(lowest, px(0.0));
        self.body.set_offset(offset);
    }

    fn cycle(&mut self, choice: Option<usize>, forward: bool) {
        if let Some(rank) = choice {
            self.dialog.cycle_choice(rank, forward);
        }
    }

    /// Shows the following or the preceding page, from its top.
    fn turn_page(&mut self, forward: bool) {
        self.dialog.turn_page(forward);
        self.body.set_offset(gpui::Point::default());
    }

    /// The names of the pages, each with how many settings it holds.
    fn pages_widget(
        &mut self,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.dialog.page()?;
        let theme = appearance::interface(window.appearance(), cx);
        let chrome = appearance::colour(theme.chrome);
        let selection = appearance::colour(theme.selection);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let paper = appearance::colour(theme.background);
        let language = cx.global::<Preferences>().language;
        let active = focused && self.dialog.target() == Target::Pages;
        let tabs = self
            .dialog
            .pages()
            .iter()
            .copied()
            .enumerate()
            .map(|(rank, page)| {
                let name = SharedString::from(language.text(page.text()));
                let count = self.dialog.own_settings(page);
                let pill = (count > 0).then(|| {
                    div()
                        .min_w(px(16.0))
                        .px_1()
                        .flex()
                        .justify_center()
                        .rounded_full()
                        .bg(border)
                        .text_size(px(11.0))
                        .child(SharedString::from(count.to_string()))
                });
                div()
                    .id(("page", rank))
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap_1p5()
                    .justify_center()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if active && page == shown {
                        ring
                    } else {
                        gpui::transparent_black()
                    })
                    .when(page == shown, |tab| tab.bg(selection))
                    .when(page != shown, |tab| tab.hover(|style| style.bg(paper)))
                    .child(name)
                    .children(pill)
                    .when(count > 0, |tab| {
                        tab.tooltip(icons::tip(language.set_here(count)))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _, window, cx| {
                            view.dialog.show_page(page);
                            view.body.set_offset(gpui::Point::default());
                            window.focus(&view.focus, cx);
                            cx.notify();
                        }),
                    )
            });
        // A frame of their own shows what can be chosen before any click.
        let tabs = tabs.enumerate().map(|(rank, tab)| {
            // A line parts each name from the one before.
            div()
                .flex()
                .flex_1()
                .when(rank > 0, |part| {
                    part.border_l_1().border_color(border).pl_1()
                })
                .child(tab.flex_1())
        });
        Some(
            div()
                .flex()
                .flex_none()
                .gap_1()
                .p(px(3.0))
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(chrome)
                .children(tabs)
                .into_any_element(),
        )
    }

    /// What is said beside a setting: where its value comes from, or what
    /// gives up the one set here.
    fn origin_widget(
        &self,
        target: Target,
        from: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.dialog.is_own(target) {
            return from.map(|from| hint(from.to_owned()).into_any_element());
        }
        let theme = appearance::interface(window.appearance(), cx);
        let label = cx.global::<Preferences>().language.text(Text::InheritAgain);
        let id = match target {
            Target::Choice(rank) => ("inherit-choice", rank),
            Target::Field(rank) => ("inherit-field", rank),
            _ => return None,
        };
        let button = ui::button(id, SharedString::from(label), Look::Plain, false, theme)
            .text_size(px(11.0))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.dialog.inherit_again(target);
                window.focus(&view.focus, cx);
                cx.notify();
            }));
        // As wide as its label only.
        Some(div().flex().child(button).into_any_element())
    }

    /// The lines of the lists, by the field each starts at: name and value
    /// together, the first line under the name of its list.
    fn line_widgets(
        &self,
        fields: &mut [Option<impl IntoElement>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<usize, AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let mut made = HashMap::new();
        // A title sets apart what keeps a password.
        let secret = (0..fields.len())
            .find(|&rank| self.dialog.keeps_passwords() && self.dialog.fields[rank].input.masked);
        if let Some(rank) = secret
            && let Some(field) = fields[rank].take()
        {
            let title = div()
                .pt_2()
                .font_weight(gpui::FontWeight::BOLD)
                .child(SharedString::from(language.text(Text::KeptPasswordTitle)));
            let block = div().flex().flex_col().gap_3().child(title).child(field);
            made.insert(rank, block.into_any_element());
        }
        for list in [RowList::Variables, RowList::Commands] {
            for (line, rank) in self.dialog.rows(list).into_iter().enumerate() {
                let Some(first) = fields.get_mut(rank).and_then(Option::take) else {
                    continue;
                };
                let mut control = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(first));
                if list == RowList::Variables {
                    let value = fields.get_mut(rank + 1).and_then(Option::take);
                    control = control
                        .child("=")
                        .children(value.map(|value| div().flex_1().min_w_0().child(value)));
                }
                let remove = ui::button(
                    ("remove-row", rank),
                    SharedString::from("✕"),
                    Look::Plain,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.dialog.remove_row(rank);
                    window.focus(&view.focus, cx);
                    cx.notify();
                }));
                let label = if line == 0 {
                    language.text(list.text()).to_owned()
                } else {
                    String::new()
                };
                let control = control.child(remove).into_any_element();
                made.insert(rank, row(label, control, None));
            }
        }
        made
    }

    /// What adds a line to a list, under what the folders above give it.
    fn add_row_widget(
        &self,
        list: RowList,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let active = focused && self.dialog.target() == Target::AddRow(list);
        let label = SharedString::from(language.text(list.add_text()));
        let id = match list {
            RowList::Variables => "add-variable",
            RowList::Commands => "add-command",
        };
        let add = ui::button(id, label, Look::Plain, active, theme).on_click(cx.listener(
            move |view, _, window, cx| {
                view.dialog.add_row(list);
                view.reveal();
                window.focus(&view.focus, cx);
                cx.notify();
            },
        ));
        // Above, what comes before what is set here.
        let given = self.dialog.given_above(list).map(|given| {
            let lines = given.value.split(['\n', ';']).map(str::trim);
            let lines = match list {
                RowList::Variables => lines.collect::<Vec<_>>(),
                RowList::Commands => given.value.lines().collect(),
            };
            // A long inheritance would push what is set here out of sight.
            const SHOWN: usize = 5;
            let more = lines.len().saturating_sub(SHOWN);
            let said = std::iter::once(given.from.clone())
                .chain(
                    lines
                        .into_iter()
                        .take(SHOWN)
                        .map(|line| format!("  {line}")),
                )
                .chain((more > 0).then(|| format!("  +{more}")));
            div().flex().flex_col().children(said.map(hint))
        });
        let control = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(given)
            .child(div().flex().child(add))
            .into_any_element();
        let name = if self.dialog.rows(list).is_empty() {
            language.text(list.text()).to_owned()
        } else {
            String::new()
        };
        row(name, control, None)
    }

    /// The title of the password to keep and what is already kept, to stand
    /// after the widget given.
    fn kept_widget(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Target, AnyElement)> {
        if !self.dialog.keeps_passwords() {
            return None;
        }
        let secret =
            (0..self.dialog.fields.len()).find(|&rank| self.dialog.fields[rank].input.masked)?;
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let note = self.dialog.kept_note(language)?;
        let open = self.dialog.offers_vault().then(|| {
            let label = SharedString::from(language.text(Text::OpenVaultNow));
            ui::button("open-vault", label, Look::Plain, false, theme)
                .on_click(cx.listener(|view, _, _, cx| view.choose(Role::OpenVault, cx)))
        });
        // Saving what is erased, beside the field, opens the vault by itself.
        let open = open.filter(|_| self.dialog.erasable().is_empty());
        let control = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(hint(note)))
            .children(open)
            .into_any_element();
        // After the password itself; a form without pages has no columns.
        let line = if self.dialog.page().is_some() {
            row(String::new(), control, None)
        } else {
            control
        };
        Some((Target::Field(secret), line))
    }

    /// Scrolls to what has the keyboard, in a form longer than the window.
    fn reveal(&self) {
        if let Some((rank, option)) = self.dialog.opened() {
            let shown = self.dialog.visible_options(rank);
            let at = shown.iter().position(|&shown| shown == option);
            // The line of the search comes first in a list that has one.
            let header = self
                .dialog
                .choices
                .get(rank)
                .is_some_and(|choice| choice.searchable);
            self.options
                .scroll_to_item(at.unwrap_or(0) + usize::from(header));
        }
        if let Some(rank) = self.dialog.table_rows().iter().position(|row| row.current) {
            self.rows.scroll_to_item(rank);
        }
    }

    /// The rows in columns, under their names.
    fn table_widget(
        &mut self,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        /// The width of each column; the one without takes what is left.
        const NUMBERED: &[Option<f32>] = &[Some(36.0), Some(120.0), None, Some(180.0), Some(64.0)];
        /// The same where the rows have no rank.
        const UNNUMBERED: &[Option<f32>] = &[Some(120.0), None, Some(180.0), Some(64.0)];
        let theme = appearance::interface(window.appearance(), cx);
        let chrome = appearance::colour(theme.chrome);
        let selection = appearance::colour(theme.selection);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let table = self.dialog.table.as_ref()?;
        let widths = if table.headings.len() == UNNUMBERED.len() {
            UNNUMBERED
        } else {
            NUMBERED
        };
        let active = focused && self.dialog.target() == Target::Table;
        let cells = |texts: &[String]| {
            texts
                .iter()
                .zip(widths.iter().copied())
                .map(|(text, width)| {
                    div()
                        .map(|cell| match width {
                            Some(width) => cell.flex_none().w(px(width)),
                            None => cell.flex_1().min_w_0(),
                        })
                        .truncate()
                        .child(SharedString::from(text.clone()))
                })
                .collect::<Vec<_>>()
        };
        let headings = div()
            .flex()
            .gap_2()
            // As far from the edge as the cells of the rows.
            .px(px(14.0))
            .opacity(0.6)
            .text_size(px(12.0))
            .children(cells(&table.headings));
        let listed = self.dialog.table_rows();
        let selecting = listed.iter().any(|row| row.marked);
        let rows: Vec<_> = listed
            .into_iter()
            .enumerate()
            .map(|(rank, row)| {
                div()
                    .id(("row", rank))
                    .flex()
                    .flex_none()
                    .gap_2()
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(if selecting && row.current {
                        border
                    } else {
                        gpui::transparent_black()
                    })
                    .when(row.marked || (!selecting && row.current), |line| {
                        line.bg(selection)
                    })
                    .hover(|style| style.bg(chrome))
                    .children(cells(&row.cells))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            let modifiers = event.modifiers;
                            let marking = modifiers.platform || modifiers.control;
                            if modifiers.shift {
                                view.dialog.shift_click_row(rank);
                            } else if marking {
                                view.dialog.command_click_row(rank);
                            } else {
                                view.dialog.click_row(rank);
                            }
                            window.focus(&view.focus, cx);
                            cx.notify();
                            // A second click edits the rule.
                            if event.click_count == 2 && !marking && !modifiers.shift {
                                view.choose(Role::EditRule, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = div()
            .id("rows")
            .flex()
            .flex_col()
            .max_h(px(300.0))
            .min_h_0()
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(if active { ring } else { border })
            .overflow_y_scroll()
            .track_scroll(&self.rows)
            .children(rows);
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_1()
                .child(headings)
                .child(list)
                .into_any_element(),
        )
    }

    /// The tags: their chips with what is typed after them, those proposed, then
    /// those that cannot be taken off.
    fn tags_widget(
        &mut self,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let chrome = appearance::colour(theme.chrome);
        let selection = appearance::colour(theme.selection);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let language = cx.global::<Preferences>().language;
        let origin_said = |origin: TagOrigin| language.text(origin.text()).to_owned();
        let tags = self.dialog.tags.as_ref()?;
        let active = focused && self.dialog.target() == Target::Tags;
        let chip = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .px_2()
                .h(px(22.0))
                .rounded_full()
                .bg(chrome)
        };
        let chips: Vec<_> = tags
            .chips
            .iter()
            .enumerate()
            .map(|(rank, held)| {
                let name = match held.partial {
                    // Carried by some of the servers only.
                    Some((count, of)) => format!("{} · {count}/{of}", held.name),
                    None => held.name.clone(),
                };
                chip()
                    .id(("tag", rank))
                    .border_1()
                    .when_some(tags.origin.and_then(tag_colour), |chip, colour| {
                        chip.border_color(appearance::colour(colour))
                    })
                    .when_some(tags.origin, |chip, origin| {
                        chip.tooltip(icons::tip(origin_said(origin)))
                    })
                    .when(held.partial.is_some(), |chip| chip.opacity(0.6))
                    .child(SharedString::from(name))
                    .child(
                        div()
                            .id(("remove-tag", rank))
                            .px_0p5()
                            .rounded_full()
                            .hover(|style| style.bg(selection))
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, _, window, cx| {
                                    // The box around would take the click.
                                    cx.stop_propagation();
                                    view.dialog.remove_chip(rank);
                                    window.focus(&view.focus, cx);
                                    cx.notify();
                                }),
                            ),
                    )
            })
            .collect();
        let composing = if active { self.composing.as_str() } else { "" };
        let (shown, cursor) = tags.input.shown(composing);
        let typing = FieldLine {
            id: ("tags-line", 0),
            text: shown,
            placeholder: Some(tags.placeholder.clone().into()),
            cursor,
            active,
            selected: tags
                .input
                .shown_selection()
                .filter(|_| composing.is_empty()),
            onwards: false,
            among: false,
            clickable: composing.is_empty(),
            padding: px(0.0),
            cursor_height: px(16.0),
            selection,
        }
        .draw(cx.listener(|view, pointer: &Pointer, window, cx| {
            view.pointed(Target::Tags, pointer, window, cx);
        }))
        .flex_1()
        .min_w(px(160.0))
        .h(px(22.0));
        let entry = div()
            .id("tags")
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(if active { ring } else { border })
            .children(chips)
            .child(typing)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    view.dialog.focus(Target::Tags);
                    window.focus(&view.focus, cx);
                    cx.notify();
                }),
            );
        let highlighted = self.dialog.suggested_tag();
        let proposals: Vec<_> = self
            .dialog
            .tag_suggestions()
            .into_iter()
            .enumerate()
            .map(|(rank, name)| {
                chip()
                    .id(("proposal", rank))
                    .border_1()
                    .border_color(border)
                    .bg(gpui::transparent_black())
                    .when(highlighted == Some(rank), |chip| chip.bg(selection))
                    .hover(|style| style.bg(chrome))
                    .child(SharedString::from(format!("+ {name}")))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _, window, cx| {
                            view.dialog.take_tag(rank);
                            window.focus(&view.focus, cx);
                            cx.notify();
                        }),
                    )
            })
            .collect();
        let proposals =
            (!proposals.is_empty()).then(|| div().flex().flex_wrap().gap_1().children(proposals));
        let kept: Vec<_> = tags
            .kept
            .iter()
            .enumerate()
            .map(|(block, kept)| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(SharedString::from(kept.label.clone()))
                    .child(div().flex().flex_wrap().gap_1().children(
                        kept.tags.iter().enumerate().map(|(rank, tag)| {
                            chip()
                                .id(("kept-tag", block * 1000 + rank))
                                .border_1()
                                .border_color(appearance::colour(
                                    tag_colour(kept.origin).unwrap_or(theme.border()),
                                ))
                                .tooltip(icons::tip(origin_said(kept.origin)))
                                .opacity(0.8)
                                .child(SharedString::from(printable(tag)))
                        }),
                    ))
            })
            .collect();
        // A form with pages has its labels in a column of their own.
        let paged = self.dialog.page().is_some();
        let label = tags.label.clone();
        let whole = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .children((!paged).then(|| SharedString::from(label.clone())))
            .child(entry)
            .children(proposals)
            .children(kept)
            .into_any_element();
        Some(if paged {
            row(label, whole, None)
        } else {
            whole
        })
    }

    /// Removes a recent destination from the list and from its file.
    fn forget_suggestion(&mut self, rank: usize, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        self.dialog.forget_suggestion(rank, language, |server| {
            let file = preferences::recent_file().ok_or(io::ErrorKind::NotFound)?;
            recent::forget(&file, server)
        });
        cx.notify();
    }

    /// Edits the field of several lines when it has the keyboard; says whether
    /// it does.
    fn edit_area(&mut self, edit: impl FnOnce(&mut TextArea), cx: &mut Context<Self>) -> bool {
        let Some(area) = self.dialog.area_mut() else {
            return false;
        };
        edit(area);
        let line = area.position().0;
        self.area_scroll.scroll_to_item(line);
        cx.notify();
        true
    }

    /// What the pointer does on a field of one line.
    fn pointed(
        &mut self,
        target: Target,
        pointer: &Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dialog.focus(target);
        window.focus(&self.focus, cx);
        if let Some(field) = self.dialog.field_mut() {
            pointer.act_on(field, cx);
        }
        cx.notify();
    }

    /// What it does on a line of the field of several.
    fn pointed_line(
        &mut self,
        line: usize,
        pointer: &Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dialog.focus(Target::Area);
        window.focus(&self.focus, cx);
        let mut menu = None;
        self.edit_area(
            |area| match *pointer {
                Pointer::Press { at, clicks, extend } => area.press(line, at, clicks, extend),
                Pointer::Drag { at } => area.drag(line, at),
                Pointer::Menu { at, position } => {
                    if area.selection().is_none() {
                        area.click(line, at, false);
                    }
                    menu = Some((position, area.menu_state()));
                }
            },
            cx,
        );
        if let Some((position, state)) = menu {
            text_menu::open(position, state, cx);
        }
    }

    /// Copies what is selected, which a field hiding its text never gives.
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let selected = if self.dialog.target() == Target::Area {
            let area = self.dialog.area.as_ref();
            area.and_then(|area| area.selected_text().map(str::to_owned))
        } else {
            let field = self.dialog.field_mut();
            field.and_then(|field| field.selected_text().map(str::to_owned))
        };
        if let Some(text) = selected {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let mut taken = None;
        if !self.edit_area(|area| taken = area.cut(), cx) {
            self.edit(|field| taken = field.cut(), cx);
        }
        if let Some(text) = taken {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if !self.edit_area(TextArea::select_all, cx) {
            self.edit(TextField::select_all, cx);
        }
    }

    /// The field of several lines.
    fn area_widget(
        &mut self,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let selection = appearance::colour(theme.selection);
        let active = focused && self.dialog.target() == Target::Area;
        let area = self.dialog.area.as_ref()?;
        let (current, column) = area.position();
        let selected = area.selection();
        let composing = if active {
            self.composing.clone()
        } else {
            String::new()
        };
        let mut start = 0;
        let lines: Vec<_> = area
            .lines()
            .enumerate()
            .map(|(rank, line)| {
                let end = start + line.len();
                let highlight = selected.as_ref().and_then(|range| {
                    (range.start <= end && range.end > start || range.start == end + 1).then(|| {
                        let from = range.start.clamp(start, end) - start;
                        let to = range.end.clamp(start, end) - start;
                        (from..to, range.start <= end && range.end > end)
                    })
                });
                start = end + 1;
                // Tabulations show as spaces, one byte for another.
                let mut text = line.replace('\t', " ");
                let mut cursor = 0;
                if rank == current {
                    text.insert_str(column, &composing);
                    cursor = column + composing.len();
                }
                let drawn = FieldLine {
                    id: ("area-line", rank),
                    text,
                    placeholder: None,
                    cursor,
                    active: active && rank == current,
                    selected: highlight.as_ref().map(|(range, _)| range.clone()),
                    onwards: highlight.is_some_and(|(_, onwards)| onwards),
                    among: true,
                    clickable: self.composing.is_empty(),
                    padding: px(6.0),
                    cursor_height: px(16.0),
                    selection,
                }
                .draw(cx.listener(move |view, pointer: &Pointer, window, cx| {
                    view.pointed_line(rank, pointer, window, cx);
                }))
                .size_full();
                div().flex_none().h(px(18.0)).child(drawn)
            })
            .collect();
        Some(
            div()
                .id("area")
                .flex()
                .flex_col()
                .flex_none()
                .min_h(px(120.0))
                .max_h(px(220.0))
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if active { ring } else { border })
                .font_family(appearance::FONT_FAMILY)
                .cursor_text()
                .overflow_y_scroll()
                .track_scroll(&self.area_scroll)
                .children(lines)
                // The room under the text is part of the field.
                .child(div().id("area-rest").flex_1().min_h(px(0.0)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, window, cx| {
                        view.dialog.click_below_text();
                        window.focus(&view.focus, cx);
                        cx.notify();
                    }),
                ))
                .into_any_element(),
        )
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            if self.edit_area(|area| area.insert(&text), cx) {
                return;
            }
            // A copied line usually ends with its line break.
            let text = text.trim_end_matches(['\r', '\n']);
            self.edit(|field| field.insert(text), cx);
        }
    }
}

impl Render for DialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.protect(window, cx);
        // What is cut off is only known once drawn: draw a second time.
        if !self.measured {
            self.measured = true;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        settle(&self.body, window, cx);
        settle(&self.scroll, window, cx);
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let chrome = appearance::colour(theme.chrome);
        let ring = appearance::colour(theme.focus_ring());
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let warning = appearance::colour(theme.ansi[3]);
        let selection = appearance::colour(theme.selection);
        let focused = self.focus.is_focused(window);
        let target = self.dialog.target();

        let language = cx.global::<Preferences>().language;
        let paged = self.dialog.page().is_some();
        // Where the value comes from, for each setting of a form with pages.
        let mut field_origins: Vec<_> = (0..self.dialog.fields.len())
            .map(|rank| {
                let held = &self.dialog.fields[rank];
                let from = held.inherited.as_ref().map(|held| held.from.clone());
                let target = Target::Field(rank);
                self.origin_widget(target, from.as_deref(), window, cx)
            })
            .collect();
        let mut choice_origins: Vec<_> = (0..self.dialog.choices.len())
            .map(|rank| {
                let held = &self.dialog.choices[rank];
                let from = held.inherited.as_ref().map(|held| held.from.clone());
                let target = Target::Choice(rank);
                self.origin_widget(target, from.as_deref(), window, cx)
            })
            .collect();
        let fields = self.dialog.fields.iter().enumerate().map(|(rank, field)| {
            let active = focused && target == Target::Field(rank);
            let composing = if active { self.composing.as_str() } else { "" };
            let (shown, cursor) = field.input.shown(composing);
            let text = FieldLine {
                id: ("field-line", rank),
                text: shown,
                // What is inherited shows where nothing is set.
                placeholder: field
                    .inherited
                    .as_ref()
                    .filter(|_| paged)
                    .map(|held| held.value.clone().into())
                    .or_else(|| {
                        let held = self.dialog.kept_here();
                        let kept = field.input.masked
                            && (held.is_some_and(|id| !self.dialog.will_erase(&id))
                                || self.dialog.ticket_keeps_password()
                                    && rank == 1
                                    && !self.dialog.ticket_forgets());
                        kept.then(|| language.text(Text::KeptPlaceholder).into())
                    }),
                cursor,
                active,
                selected: field
                    .input
                    .shown_selection()
                    .filter(|_| composing.is_empty()),
                onwards: false,
                among: false,
                clickable: composing.is_empty(),
                padding: px(8.0),
                cursor_height: px(18.0),
                selection,
            }
            .draw(cx.listener(move |view, pointer: &Pointer, window, cx| {
                view.pointed(Target::Field(rank), pointer, window, cx);
            }))
            .size_full();
            let line = div()
                .id(("field", rank))
                .h(px(28.0))
                .rounded_md()
                .border_1()
                .border_color(if active { ring } else { chrome })
                .bg(paper)
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, window, cx| {
                        view.dialog.focus(Target::Field(rank));
                        window.focus(&view.focus, cx);
                        cx.notify();
                    }),
                );
            let line = if field.picks_folder || field.picks_file {
                let choose = ui::button(
                    ("choose-folder", rank),
                    SharedString::from(language.text(Text::ChooseFolder)),
                    Look::Plain,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.choose_folder(rank, cx)));
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(line.flex_1().min_w(px(0.0)))
                    .child(choose)
                    .into_any_element()
            } else {
                line.into_any_element()
            };
            // What erases a kept password stands on its line: below, it could
            // be out of sight.
            let line = if field.input.masked && self.dialog.keeps_passwords() {
                let erasable = self.dialog.erasable();
                let several = erasable.len() > 1;
                let marking = &self.dialog;
                let erase: Vec<_> = erasable
                    .into_iter()
                    .enumerate()
                    .map(|(rank, id)| {
                        let label = match &id {
                            _ if marking.will_erase(&id) => {
                                language.text(Text::KeepAfterAll).to_owned()
                            }
                            SecretId::Inventory { account, .. } if several => {
                                language.erase_for(account)
                            }
                            _ => language.text(Text::ForgetKept).to_owned(),
                        };
                        let label = SharedString::from(label);
                        ui::button(("erase-kept", rank), label, Look::Plain, false, theme).on_click(
                            cx.listener(move |view, _, window, cx| {
                                view.dialog.toggle_erase(&id);
                                cx.notify();
                                window.focus(&view.focus, cx);
                            }),
                        )
                    })
                    .collect();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(line))
                    .children(erase)
                    .into_any_element()
            } else {
                line
            };
            // The password of a ticket, kept: it can be erased from its line.
            let line = if rank == 1 && self.dialog.ticket_keeps_password() {
                let label = if self.dialog.ticket_forgets() {
                    Text::KeepAfterAll
                } else {
                    Text::ForgetKept
                };
                let erase = ui::button(
                    "erase-ticket-password",
                    SharedString::from(language.text(label)),
                    Look::Plain,
                    false,
                    theme,
                )
                .on_click(cx.listener(|view, _, window, cx| {
                    view.dialog.toggle_ticket_forget();
                    cx.notify();
                    window.focus(&view.focus, cx);
                }));
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(line))
                    .child(erase)
                    .into_any_element()
            } else {
                line
            };
            // The opacity: a number, and a slider under it while it has the keyboard.
            let line = if self.dialog.is_opacity_field(rank) && active {
                let least = f32::from(sgkterm_core::theme::LEAST_OPACITY);
                let typed: f32 = field
                    .input
                    .text()
                    .trim()
                    .trim_end_matches('%')
                    .trim()
                    .parse()
                    .unwrap_or(100.0);
                let at = ((typed - least) / (100.0 - least)).clamp(0.0, 1.0);
                let cell = self.slider.clone();
                let track = div()
                    .id("opacity-slider")
                    .relative()
                    .w_full()
                    .h(px(14.0))
                    .rounded_md()
                    .overflow_hidden()
                    .child(stripes(px(7.0)))
                    .child(div().absolute().size_full().bg(gpui::linear_gradient(
                        90.0,
                        gpui::linear_color_stop(gpui::hsla(0.0, 0.0, 0.0, 0.0), 0.0),
                        gpui::linear_color_stop(gpui::hsla(0.0, 0.0, 0.0, 1.0), 1.0),
                    )))
                    .child(
                        canvas(move |bounds, _, _| cell.set(bounds), |_, (), _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(gpui::relative(at))
                            .ml(px(-2.0))
                            .w(px(4.0))
                            .h_full()
                            .border_1()
                            .border_color(gpui::hsla(0.0, 0.0, 0.0, 1.0))
                            .bg(gpui::hsla(0.0, 0.0, 1.0, 1.0)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, event: &MouseDownEvent, _, cx| {
                            view.picking = Some(Picked::Opacity);
                            view.pick(Picked::Opacity, event.position, cx);
                        }),
                    );
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(line)
                    .child(track)
                    .into_any_element()
            // A colour: shown beside its name, and chosen from a palette.
            } else if field.swatch {
                let shown = sgkterm_core::themes::parse_hex(field.input.text());
                // The palette stands under the colour that has the keyboard.
                let open = active;
                let swatch = div()
                    .id(("swatch", rank))
                    .flex_none()
                    .size(px(28.0))
                    .rounded_md()
                    .border_1()
                    .border_color(if open { ring } else { chrome })
                    .map(|swatch| match shown {
                        Some(colour) => swatch.bg(appearance::colour(colour)),
                        // What is typed is none: crossed out.
                        None => swatch.child(div().m_auto().text_color(danger).child("×")),
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.dialog.focus(Target::Field(rank));
                        window.focus(&view.focus, cx);
                        cx.notify();
                    }));
                let both = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(line))
                    .child(swatch);
                let picker = open.then(|| {
                    let colour = shown.unwrap_or_default();
                    let (hue, saturation, value) = self.hsv_of(rank, colour);
                    let pure = appearance::colour(hsv_to_rgb(hue, 1.0, 1.0));
                    let white = gpui::hsla(0.0, 0.0, 1.0, 1.0);
                    let clear = gpui::hsla(0.0, 0.0, 0.0, 0.0);
                    let black = gpui::hsla(0.0, 0.0, 0.0, 1.0);
                    let square = self.square.clone();
                    let slider = self.slider.clone();
                    let measure = |cell: Rc<Cell<Bounds<Pixels>>>| {
                        canvas(move |bounds, _, _| cell.set(bounds), |_, (), _, _| {})
                            .absolute()
                            .size_full()
                    };
                    let area = div()
                        .id("picker-square")
                        .relative()
                        .w_full()
                        .h(px(150.0))
                        .rounded_md()
                        .overflow_hidden()
                        .child(div().absolute().size_full().bg(gpui::linear_gradient(
                            90.0,
                            gpui::linear_color_stop(white, 0.0),
                            gpui::linear_color_stop(pure, 1.0),
                        )))
                        .child(div().absolute().size_full().bg(gpui::linear_gradient(
                            180.0,
                            gpui::linear_color_stop(clear, 0.0),
                            gpui::linear_color_stop(black, 1.0),
                        )))
                        .child(measure(square))
                        .child(
                            div()
                                .absolute()
                                .left(gpui::relative(saturation as f32))
                                .top(gpui::relative(1.0 - value as f32))
                                .ml(px(-6.0))
                                .mt(px(-6.0))
                                .size(px(12.0))
                                .rounded_full()
                                .border_2()
                                .border_color(white),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, event: &MouseDownEvent, _, cx| {
                                view.picking = Some(Picked::Square);
                                view.pick(Picked::Square, event.position, cx);
                            }),
                        );
                    // Hue goes round the colour wheel in six steps of a gradient.
                    let wheel: Vec<_> = [0.0, 60.0, 120.0, 180.0, 240.0, 300.0, 360.0]
                        .map(|hue| appearance::colour(hsv_to_rgb(hue, 1.0, 1.0)))
                        .to_vec();
                    let hues = wheel.windows(2).map(|pair| {
                        div().flex_1().h_full().bg(gpui::linear_gradient(
                            90.0,
                            gpui::linear_color_stop(pair[0], 0.0),
                            gpui::linear_color_stop(pair[1], 1.0),
                        ))
                    });
                    let bar = div()
                        .id("picker-slider")
                        .relative()
                        .w_full()
                        .h(px(14.0))
                        .rounded_md()
                        .overflow_hidden()
                        .child(div().flex().size_full().children(hues))
                        .child(measure(slider))
                        .child(
                            div()
                                .absolute()
                                .left(gpui::relative(hue as f32 / 360.0))
                                .ml(px(-2.0))
                                .w(px(4.0))
                                .h_full()
                                .border_1()
                                .border_color(black)
                                .bg(white),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, event: &MouseDownEvent, _, cx| {
                                view.picking = Some(Picked::Slider);
                                view.pick(Picked::Slider, event.position, cx);
                            }),
                        );
                    // The colours of the form, to take one for another.
                    let mut held: Vec<Rgb> = Vec::new();
                    for other in self.dialog.fields.iter().filter(|f| f.swatch) {
                        let Some(other) = parse_hex(other.input.text()) else {
                            continue;
                        };
                        if !held
                            .iter()
                            .any(|seen| (seen.r, seen.g, seen.b) == (other.r, other.g, other.b))
                        {
                            held.push(other);
                        }
                    }
                    let mut strip = Vec::new();
                    for (position, colour) in held.into_iter().enumerate() {
                        strip.push(
                            div()
                                .id(("held", position))
                                .size(px(18.0))
                                .rounded_sm()
                                .border_1()
                                .border_color(chrome)
                                .bg(appearance::colour(colour))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(field) = view.dialog.fields.get_mut(rank) {
                                        field.input.preset(&format!(
                                            "#{:02x}{:02x}{:02x}",
                                            colour.r, colour.g, colour.b
                                        ));
                                    }
                                    cx.notify();
                                })),
                        );
                    }
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(area)
                        .child(bar)
                        .child(div().flex().flex_wrap().gap_1().children(strip))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(both)
                    .children(picker)
                    .into_any_element()
            } else {
                line
            };
            // A line of a list, or the value beside its name.
            if self.dialog.row_list(rank).is_some() || self.dialog.row_value(rank) {
                return line.into_any_element();
            }
            if paged {
                // Where it comes from is said beside; the rest under.
                let said = match &field.inherited {
                    Some(inherited) => inherited.note.clone(),
                    None => field.hint.clone(),
                };
                let control = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(line)
                    .children(said.map(hint))
                    .into_any_element();
                let origin = field_origins[rank].take();
                return row(field.label.clone(), control, origin);
            }
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_1()
                .child(SharedString::from(field.label.clone()))
                .child(line)
                .children(field.hint.clone().map(hint))
                .into_any_element()
        });
        let mut fields: Vec<_> = fields.map(Some).collect();
        let mut lines = self.line_widgets(&mut fields, window, cx);
        let list_width = if self.dialog.page().is_some() {
            // What is between the labels and the origins, inside the margins.
            PAGED_WIDTH - LABEL_WIDTH - ORIGIN_WIDTH - 50.0
        } else {
            488.0
        };

        let choices: Vec<_> =
            self.dialog
                .choices
                .iter()
                .enumerate()
                .map(|(rank, choice)| {
                    let active = focused && target == Target::Choice(rank);
                    let open = self.dialog.opened().filter(|(open, _)| *open == rank);
                    let was_open = open.is_some();
                    let inherited = choice
                        .inherited
                        .as_ref()
                        .filter(|_| paged && choice.chosen == 0);
                    let said = inherited.map_or_else(|| choice.chosen_text(), |held| &held.value);
                    let faint = inherited.is_some();
                    let value = div()
                        .id(("choice", rank))
                        .flex()
                        .items_center()
                        .h(px(28.0))
                        .px_2()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(if active || was_open { ring } else { border })
                        .hover(|style| style.bg(chrome))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .when(faint, |value| value.opacity(0.5))
                                .child(SharedString::from(said.to_owned())),
                        )
                        .child(div().flex_none().opacity(0.6).child("▾"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _, window, cx| {
                                if was_open {
                                    view.dialog.focus(Target::Choice(rank));
                                } else {
                                    view.dialog.open_choice(rank);
                                    view.reveal();
                                }
                                window.focus(&view.focus, cx);
                                cx.notify();
                            }),
                        );
                    let several = choice.takes_several();
                    // Beside the field, where the list never pushes it out of sight.
                    let done = (several && was_open).then(|| {
                        let label = cx.global::<Preferences>().language.text(Text::CloseList);
                        let label = SharedString::from(label);
                        ui::button(("close-list", rank), label, Look::Plain, false, theme).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.dialog.close_choice();
                                cx.notify();
                            }),
                        )
                    });
                    let value = div()
                        .flex()
                        .gap_2()
                        .child(value.flex_1().min_w_0())
                        .children(done);
                    let list = open.map(|(_, highlighted)| {
                        let language = cx.global::<Preferences>().language;
                        let shown = self.dialog.visible_options(rank);
                        // A list that is searched says what is typed, or how to.
                        let header = choice.searchable.then(|| {
                            let typed = self.dialog.typed_in_list().unwrap_or_default();
                            let (said, faint) = if typed.is_empty() {
                                (language.text(Text::TypeToSearch).to_owned(), true)
                            } else {
                                (typed.to_owned(), false)
                            };
                            div()
                                .flex_none()
                                .px_2()
                                .py_0p5()
                                .when(faint, |line| line.opacity(0.5))
                                .child(SharedString::from(format!("⌕ {said}")))
                        });
                        let nothing = (choice.searchable && shown.is_empty()).then(|| {
                            div().flex_none().px_2().py_0p5().opacity(0.5).child(
                                SharedString::from(
                                    language.text(Text::VaultNothingFound).to_owned(),
                                ),
                            )
                        });
                        let options: Vec<_> = choice
                            .options
                            .iter()
                            .enumerate()
                            .filter(|(option, _)| shown.contains(option))
                            .map(|(option, name)| {
                                let chosen = choice.ticked(option);
                                div()
                                    .id(("option", option))
                                    .flex()
                                    .flex_none()
                                    .gap_2()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .when(option == highlighted, |row| row.bg(selection))
                                    .hover(|style| style.bg(chrome))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(12.0))
                                            .when(chosen, |mark| mark.child("✓")),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .child(SharedString::from(name.clone())),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |view, _, window, cx| {
                                            cx.stop_propagation();
                                            view.dialog.pick(rank, option);
                                            window.focus(&view.focus, cx);
                                            cx.notify();
                                        }),
                                    )
                            })
                            .collect();
                        let rows = div()
                            .id("options")
                            .flex()
                            .flex_col()
                            .w(px(list_width))
                            .max_h(px(220.0))
                            .overflow_y_scroll()
                            .track_scroll(&self.options)
                            .p_1()
                            .rounded_xl()
                            .border_1()
                            .border_color(border)
                            .bg(paper)
                            .shadow_lg()
                            .text_color(text)
                            .text_size(px(13.0))
                            .on_scroll(|_, _, cx| cx.stop_propagation())
                            .children(header)
                            .children(options)
                            .children(nothing);
                        // Where several are ticked the list stays open: it takes
                        // its place, so that it hides no button. Closing it on a
                        // click elsewhere would move that button from under the
                        // pointer.
                        if several {
                            return rows.into_any_element();
                        }
                        let rows = rows
                            // Nothing underneath is for the pointer meanwhile.
                            .occlude()
                            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                                view.dialog.close_choice();
                                cx.notify();
                            }));
                        // Drawn over what follows, kept inside the window.
                        deferred(anchored().snap_to_window_with_margin(px(8.0)).child(rows))
                            .into_any_element()
                    });
                    if paged {
                        let said = match &choice.inherited {
                            Some(inherited) => inherited.note.clone(),
                            None => choice.hint.clone(),
                        };
                        let control = div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(value)
                            .children(list)
                            .children(said.map(hint))
                            .into_any_element();
                        let origin = choice_origins[rank].take();
                        return row(choice.label.clone(), control, origin);
                    }
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap_1()
                        .child(SharedString::from(choice.label.clone()))
                        .child(value)
                        .children(list)
                        .children(choice.hint.clone().map(hint))
                        .into_any_element()
                })
                .collect();
        let mut choices: Vec<_> = choices.into_iter().map(Some).collect();
        let mut tags = self.tags_widget(focused, window, cx);
        let mut table = self.table_widget(focused, window, cx);

        let suggestions = self.dialog.suggestions();
        let completions = (!suggestions.is_empty()).then(|| {
            let suggested = self.dialog.suggested();
            let rows: Vec<_> = suggestions
                .iter()
                .enumerate()
                .map(|(rank, name)| {
                    let forget = self.dialog.recalls(name).then(|| {
                        div()
                            .id(("forget", rank))
                            .flex_none()
                            .px_2()
                            .rounded_md()
                            .opacity(0.6)
                            .hover(|style| style.opacity(1.0).bg(selection))
                            .child("×")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                // The row around it would take the suggestion.
                                cx.stop_propagation();
                                view.forget_suggestion(rank, cx);
                                window.focus(&view.focus, cx);
                            }))
                    });
                    div()
                        .id(("suggestion", rank))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .when(suggested == Some(rank), |row| row.bg(selection))
                        .hover(|style| style.bg(chrome))
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(SharedString::from((*name).to_owned())),
                        )
                        .children(forget)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.dialog.take_suggestion(rank);
                            window.focus(&view.focus, cx);
                            cx.notify();
                        }))
                })
                .collect();
            let list = div()
                .id("suggestions")
                .flex()
                .flex_col()
                .flex_none()
                .max_h(px(130.0))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                .children(rows);
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .child(list)
                .children(more_below(&self.scroll, paper))
                .into_any_element()
        });

        let toggles: Vec<_> = self
            .dialog
            .toggles
            .iter()
            .enumerate()
            .map(|(rank, toggle)| {
                let on = toggle.on;
                let active = target == Target::Toggle(rank);
                let line = div()
                    .id(("toggle", rank))
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(18.0 * toggle.indent as f32))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(16.0))
                            .rounded_sm()
                            .border_1()
                            .border_color(if active { ring } else { text })
                            .when(on, |tick| tick.bg(selection).child("✓")),
                    )
                    // A long label goes on to a second line.
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(SharedString::from(toggle.label.clone())),
                    )
                    .children(toggle.detail.clone().map(|detail| {
                        div()
                            .flex_none()
                            .opacity(0.6)
                            .child(SharedString::from(detail))
                    }))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.dialog.toggle_option(rank);
                        view.dialog.focus(Target::Toggle(rank));
                        window.focus(&view.focus, cx);
                        cx.notify();
                    }));
                if toggle.heading.is_none() && toggle.hint.is_none() {
                    return line.into_any_element();
                }
                let heading = toggle
                    .heading
                    .clone()
                    .map(|heading| div().pt_2().child(SharedString::from(heading)));
                // Under the label, past the box.
                let hint = toggle.hint.clone().map(|hint| {
                    div()
                        .pl(px(18.0 * toggle.indent as f32 + 24.0))
                        .text_size(px(11.0))
                        .opacity(0.6)
                        .child(SharedString::from(hint))
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_1()
                    .children(heading)
                    .child(line)
                    .children(hint)
                    .into_any_element()
            })
            .collect();

        let mut toggles: Vec<_> = toggles
            .into_iter()
            .map(|toggle| {
                Some(if paged {
                    row(String::new(), toggle, None)
                } else {
                    toggle
                })
            })
            .collect();
        let mut written = self.area_widget(focused, window, cx);
        let kept = self.kept_widget(window, cx);
        let mut widgets: Vec<_> = self
            .dialog
            .widgets()
            .into_iter()
            .filter_map(|widget| {
                let element = match widget {
                    Target::Field(rank) => match lines.remove(&rank) {
                        Some(line) => Some(line),
                        None => fields.get_mut(rank)?.take(),
                    },
                    Target::AddRow(list) => Some(self.add_row_widget(list, focused, window, cx)),
                    Target::Tags => tags.take(),
                    Target::Area => written.take().map(|area| {
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap_1()
                            .children(self.dialog.area_label.clone().map(SharedString::from))
                            .child(area)
                            .into_any_element()
                    }),
                    Target::Table => table.take(),
                    Target::Choice(rank) => choices.get_mut(rank)?.take(),
                    Target::Toggle(rank) => toggles.get_mut(rank)?.take(),
                    // Above what scrolls.
                    Target::Pages | Target::Button(_) => None,
                };
                Some((Some(widget), element?))
            })
            .collect();
        // Under the password, what is already kept.
        if let Some((after, note)) = kept
            && let Some(at) = self.dialog.widgets().iter().position(|&w| w == after)
        {
            // The names of the pages are not among these, so that in a form
            // with pages the position already is the one after the password.
            let after = at + usize::from(self.dialog.page().is_none());
            widgets.insert(after.min(widgets.len()), (None, note));
        }
        // Just under the destination, which they complete.
        if let Some(completions) = completions {
            widgets.insert(1.min(widgets.len()), (None, completions));
        }
        let preview = self.dialog.preview.clone().map(|preview| {
            div()
                .flex_none()
                .text_size(px(12.0))
                .child(SharedString::from(preview))
        });

        // Scrolls to what has just taken the keyboard, counting what is really
        // drawn: several widgets may share a line.
        if self.revealed != Some(target) {
            self.revealed = Some(target);
            // The value of a variable stands on the line of its name.
            let line = match target {
                Target::Field(rank) if self.dialog.row_value(rank) => Target::Field(rank - 1),
                other => other,
            };
            if let Some(rank) = widgets.iter().position(|(held, _)| *held == Some(line)) {
                self.body.scroll_to_item(self.dialog.body.len() + rank);
            }
        }
        let pages = self.pages_widget(focused, window, cx);
        let paged = pages.is_some();
        let main = self.main;
        // Adding and using by default are the two main buttons of a list.
        let both = self
            .dialog
            .buttons
            .iter()
            .any(|button| button.role == Role::UseAsDefault);
        let buttons = self
            .dialog
            .buttons
            .iter()
            .enumerate()
            .map(|(rank, button)| {
                let active = target == Target::Button(rank);
                let role = button.role;
                // Whatever had the keyboard when the list was first shown: using
                // by default may be offered only later, once one is selected.
                let look = if main == Some(role)
                    || (both && matches!(role, Role::AddRule | Role::UseAsDefault))
                {
                    Look::Main
                } else {
                    Look::Plain
                };
                let label = SharedString::from(button.label.clone());
                if !self.dialog.offers(button) {
                    // Shown, so that what it would do is known, but inert.
                    return ui::button(("button", rank), label, Look::Plain, false, theme)
                        .opacity(0.4);
                }
                ui::button(("button", rank), label, look, active, theme)
                    .on_click(cx.listener(move |view, _, _, cx| view.choose(role, cx)))
            });
        let buttons: Vec<_> = buttons.collect();

        // Receives the text of the input method while the dialog has the focus.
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

        // A sample of a terminal in the colours typed, as far as they are valid.
        let sample = self.dialog.sample.then(|| {
            if let Ok((_, read)) = self.dialog.theme_values(language) {
                self.sampled = Some(read);
            }
            self.sampled
                .map(|theme| sample_terminal(theme, appearance::font_family(cx)))
        });
        let sample = sample.flatten();
        let card = div()
            .relative()
            // A click on the card is not one beside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap_3()
            .max_h_full()
            .overflow_hidden()
            .when(self.embedded, |card| card.w_full())
            .when(!self.embedded, |card| {
                // A list in columns needs more room.
                card.w(px(if self.dialog.table.is_some() {
                    760.0
                } else if self.dialog.area.is_some() {
                    640.0
                } else if paged {
                    PAGED_WIDTH
                } else {
                    520.0
                }))
                .max_w_full()
                .p_4()
                .rounded_xl()
                .border_1()
                .border_color(border)
                .bg(paper)
                .shadow_lg()
            })
            .child(input)
            .children(self.dialog.logo.then(|| {
                div()
                    .flex()
                    .justify_center()
                    .py_2()
                    .child(icons::wordmark(300.0, theme))
            }))
            .children((!self.embedded).then(|| {
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(self.dialog.title.clone()))
            }))
            .children(
                self.dialog
                    .error
                    .clone()
                    .map(|error| div().text_color(danger).child(SharedString::from(error))),
            )
            .children(sample)
            .children(self.dialog.notice.clone().map(|notice| {
                // Apart, tinted and edged: a warning is not a line of the body.
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_l_4()
                    .border_color(warning)
                    .bg(warning.opacity(0.15))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(SharedString::from(notice))
            }))
            .children(pages)
            .child(
                // The mark that it goes on floats over its foot.
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(
                        div()
                            .id("body")
                            .flex()
                            .flex_col()
                            .gap_3()
                            .min_h_0()
                            // The names of the pages stay in place from one to the
                            // next.
                            .when(paged, |body| body.h(px(360.0)))
                            .overflow_y_scroll()
                            .track_scroll(&self.body)
                            .children(self.dialog.body.iter().map(|line| {
                                div().flex_none().child(SharedString::from(line.clone()))
                            }))
                            .children(widgets.into_iter().map(|(_, element)| element))
                            .children(preview)
                            // So that the hint follows what is scrolled.
                            .on_scroll(cx.listener(|_, _, _, cx| cx.notify())),
                    )
                    .children(more_below(&self.body, paper)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .children(buttons),
            );

        if self.embedded {
            return div()
                .size_full()
                .min_h_0()
                .text_color(text)
                .text_size(px(13.0))
                .track_focus(&self.focus)
                .key_context("Dialog")
                .on_scroll(|_, _, cx| cx.stop_propagation())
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
            .bg(rgba(if self.dialog.see_through {
                0x0000_0022
            } else {
                0x0000_0066
            }))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Dialog")
            // What happens here is not for the terminal underneath.
            .occlude()
            // A click beside the card, since the card keeps its own.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    cx.stop_propagation();
                    view.outside_click(cx);
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                match (view.picking, event.pressed_button) {
                    (Some(picked), Some(MouseButton::Left)) => {
                        view.pick(picked, event.position, cx)
                    }
                    (Some(_), _) => view.picking = None,
                    _ => {}
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.picking = None),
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

/// Says that a list goes on under what is seen of it. It floats over the foot
/// of the list, in a container of its own that is `relative`: it takes no room,
/// so that the window does not change size when it appears or goes.
fn more_below(scroll: &ScrollHandle, paper: gpui::Hsla) -> Option<gpui::Div> {
    let below = geometry::more_below(scroll.max_offset().y.into(), scroll.offset().y.into());
    below.then(|| {
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px_2()
                    .rounded_full()
                    .bg(paper)
                    .text_size(px(15.0))
                    .line_height(px(14.0))
                    .opacity(0.9)
                    .child("▾"),
            )
    })
}

/// What is cut off is known once drawn, and what is drawn changes (a page, a
/// line added): draws again, once, when the extent seen now is not the one the
/// hint was told from.
fn settle(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<DialogView>) {
    let told = scroll.max_offset().y;
    let scroll = scroll.clone();
    cx.on_next_frame(window, move |_, _, cx| {
        if scroll.max_offset().y != told {
            cx.notify();
        }
    });
}

text_input!(DialogView);

/// Text composed by the input method goes to the focused field once committed.
impl TextInput for DialogView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        // Over a choice, typing reaches one of its options.
        if let Target::Choice(rank) = self.dialog.target() {
            if self.dialog.opened().is_none() {
                if text.trim().is_empty() {
                    return;
                }
                self.dialog.open_choice(rank);
            }
            self.dialog.seek(text);
            self.reveal();
            cx.notify();
            return;
        }
        if !self.edit_area(|area| area.insert(text), cx) {
            self.edit(|field| field.insert(text), cx);
        }
    }
}

/// A few lines of a terminal in the colours of a theme, and the sixteen colours
/// of its palette numbered.
fn sample_terminal(theme: Theme, family: SharedString) -> gpui::Div {
    let colour = appearance::colour;
    let span = |text: &'static str, tint| div().text_color(colour(tint)).child(text);
    let line = || div().flex().flex_none().whitespace_nowrap();
    let numbers = (0..16).map(|index| {
        let shade = theme.ansi[index];
        // The number is read on its own colour.
        let on = if shade.contrast(theme.background) > shade.contrast(theme.foreground) {
            theme.background
        } else {
            theme.foreground
        };
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(20.0))
            .rounded_sm()
            .bg(colour(shade))
            .text_color(colour(on))
            .text_size(px(10.0))
            .child(SharedString::from(index.to_string()))
    });
    // The background lets be seen what is behind the window: stripes stand there.
    let content = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .p_3()
        .bg(appearance::translucent(theme.background, theme.opacity))
        .text_color(colour(theme.foreground))
        .font_family(family)
        .child(
            line()
                .child(span("alice@web", theme.ansi[2]))
                .child(":")
                .child(span("~/docs", theme.ansi[4]))
                .child("$ ls"),
        )
        .child(
            line()
                .gap_3()
                .child(span("docs/", theme.ansi[4]))
                .child(span("run.sh", theme.ansi[2]))
                .child(span("link", theme.ansi[6]))
                .child(span("photo.png", theme.ansi[5]))
                .child("notes.txt"),
        )
        .child(line().child(span("error: file not found", theme.ansi[1])))
        .child(line().child(span("warning: disk almost full", theme.ansi[3])))
        .child(
            line()
                .items_center()
                .child(div().bg(colour(theme.selection)).child("selected text"))
                .child(" ")
                .child(div().w(px(8.0)).h(px(15.0)).bg(colour(theme.cursor))),
        )
        .child(div().flex().flex_wrap().gap_1().children(numbers));
    div()
        .relative()
        .flex_none()
        .rounded_md()
        .overflow_hidden()
        .border_1()
        .border_color(colour(theme.border()))
        .child(stripes(px(12.0)))
        .child(content)
}

/// Stripes of two greys, as what is behind a window that is see-through.
fn stripes(width: Pixels) -> gpui::Div {
    let tone = |index: usize| {
        let grey = if index.is_multiple_of(2) { 0.62 } else { 0.38 };
        div()
            .h_full()
            .w(width)
            .flex_none()
            .bg(gpui::hsla(0.0, 0.0, grey, 1.0))
    };
    div()
        .absolute()
        .size_full()
        .flex()
        .overflow_hidden()
        .children((0..80).map(tone))
}
