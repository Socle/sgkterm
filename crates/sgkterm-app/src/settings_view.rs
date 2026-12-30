// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings in one place: the categories on the left, the search above
//! them, and on the right what the category holds. Themes, fonts and shortcuts
//! are drawn in place; the rest are the forms of the settings file, and buttons
//! to the windows of the vault and the ticket.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    SharedString, Subscription, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Text,
    menu::Command,
    settings::Settings,
    settings_page::{Category, matching},
};

use crate::{
    Preferences,
    agents_view::AgentsView,
    appearance::{self, Themes},
    dialog_view::{DialogEvent, DialogView},
    font_view::{FontEvent, FontView},
    shortcuts_view::{ShortcutsEvent, ShortcutsView},
    theme_view::{ThemeEvent, ThemeView},
    ui::{self, Look},
    updater,
};

/// What the page tells the window.
pub enum SettingsEvent {
    /// The user is done.
    Closed,
    /// A page was saved: these are the settings now.
    Saved(Settings),
    /// A button of the page leads to a window of its own, which replaces it.
    Run(Command),
    /// The size of the text: one step more or less, or its usual size.
    TextSize(Option<i16>),
    /// The font was chosen; none is the one shipped.
    Font(Option<String>),
    /// The theme of this name is to be changed or customised.
    EditTheme(String),
    /// The list of highlighted words is to be changed.
    EditWords,
}

/// Where the page opens.
pub enum Start {
    /// On a category.
    Category(Category),
    /// On the list of themes, with one highlighted if a name is given.
    Themes(Option<String>),
    /// On the list of fonts.
    Fonts,
}

/// What the category of the appearance shows.
enum Appearance {
    /// What is chosen, with the buttons to change it.
    Summary,
    /// The list of themes.
    Themes(Entity<ThemeView>),
    /// The list of fonts.
    Fonts(Entity<FontView>),
}

/// The page.
pub struct SettingsView {
    /// The settings as they are kept.
    settings: Settings,
    category: Category,
    /// What is searched.
    query: String,
    /// The form of the category, when it has one, and how it looked when shown.
    form: Option<Entity<DialogView>>,
    appearance: Appearance,
    shortcuts: Option<Entity<ShortcutsView>>,
    agents: Option<Entity<AgentsView>>,
    focus: FocusHandle,
    /// The subscriptions to what the lists tell.
    _heard: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsView {
    pub fn new(
        settings: Settings,
        start: Start,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            settings,
            category: Category::General,
            query: String::new(),
            form: None,
            appearance: Appearance::Summary,
            shortcuts: None,
            agents: None,
            focus: cx.focus_handle(),
            _heard: Vec::new(),
        };
        match start {
            Start::Category(category) => view.open(category, window, cx),
            Start::Themes(name) => {
                view.open(Category::Appearance, window, cx);
                view.show_themes(name.as_deref(), window, cx);
            }
            Start::Fonts => {
                view.open(Category::Appearance, window, cx);
                view.show_fonts(window, cx);
            }
        }
        view
    }

    /// The category in view.
    pub fn category(&self) -> Category {
        self.category
    }

    /// Whether a theme is being previewed, which another window would leave
    /// behind.
    pub fn previewing(&self) -> bool {
        matches!(self.appearance, Appearance::Themes(_)) && self.category == Category::Appearance
    }

    /// Whether a font is being previewed.
    pub fn choosing_font(&self) -> bool {
        matches!(self.appearance, Appearance::Fonts(_)) && self.category == Category::Appearance
    }

    /// Highlights the theme of a name.
    pub fn choose_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Appearance::Themes(themes) = &self.appearance {
            themes.update(cx, |themes, cx| themes.choose(name, cx));
        }
    }

    /// The settings were changed from outside the page.
    pub fn refresh(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings;
        cx.notify();
    }

    /// Leaves what the category in view holds, saving its form when it was
    /// changed; says whether it may be left.
    fn leave(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(form) = &self.form else {
            return true;
        };
        if !form.read(cx).dialog.unwritten() {
            return true;
        }
        self.save(cx)
    }

    /// Writes the form in view; what cannot be understood is said in it.
    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(form) = &self.form else {
            return true;
        };
        let base = self.settings.clone();
        let read = form.update(cx, |form, cx| {
            cx.notify();
            form.dialog.settings_form(&base)
        });
        let Some(settings) = read else {
            return false;
        };
        form.update(cx, |form, _| form.dialog.kept());
        if settings != self.settings {
            self.settings = settings.clone();
            cx.emit(SettingsEvent::Saved(settings));
        }
        true
    }

    /// Opens a category, with its form.
    fn open(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        self.category = category;
        self.appearance = Appearance::Summary;
        self.shortcuts = None;
        self.agents = None;
        self.form = None;
        self._heard.clear();
        let language = cx.global::<Preferences>().language;
        match category {
            Category::Keyboard => {
                let shortcuts = cx.new(|cx| {
                    let mut view = ShortcutsView::new(window, cx);
                    view.embed();
                    view
                });
                let heard = cx.subscribe(&shortcuts, |_, _, event, cx| {
                    let ShortcutsEvent::Closed = event;
                    cx.emit(SettingsEvent::Closed);
                });
                self._heard.push(heard);
                window.focus(&shortcuts.focus_handle(cx), cx);
                self.shortcuts = Some(shortcuts);
            }
            Category::Appearance => {}
            Category::Agents => self.agents = Some(cx.new(|_| AgentsView::new())),
            _ => {
                let dialog = Dialog::settings_page(language, category, &self.settings);
                let form = cx.new(|cx| {
                    let mut view = DialogView::new(dialog, cx);
                    view.embed();
                    view
                });
                let heard = cx.subscribe(&form, |view, _, event, cx| {
                    let DialogEvent::Chosen(role) = event;
                    if *role == Role::Accept {
                        view.save(cx);
                    }
                });
                self._heard.push(heard);
                // The button that closes the page says whether it saves.
                self._heard.push(cx.observe(&form, |_, _, cx| cx.notify()));
                self.form = Some(form);
            }
        }
        cx.notify();
    }

    fn go_to(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        if category == self.category && !matches!(self.appearance, Appearance::Summary) {
            // Back to what the category shows first.
            self.back(window, cx);
            return;
        }
        if category == self.category || !self.leave(cx) {
            return;
        }
        self.drop_previews(cx);
        self.open(category, window, cx);
        window.focus(&self.focus, cx);
    }

    /// What was previewed goes with its list.
    fn drop_previews(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<Themes>().preview = None;
        cx.global_mut::<appearance::Fonts>().preview = None;
        cx.refresh_windows();
    }

    fn show_themes(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let themes = cx.new(|cx| {
            let mut view = ThemeView::new(window, cx);
            view.embed();
            view
        });
        if let Some(name) = name {
            themes.update(cx, |themes, cx| themes.choose(name, cx));
        }
        let heard = cx.subscribe_in(&themes, window, |view, _, event, window, cx| match event {
            ThemeEvent::Closed => view.back(window, cx),
            ThemeEvent::Edit(name) => cx.emit(SettingsEvent::EditTheme(name.clone())),
        });
        self._heard.push(heard);
        window.focus(&themes.focus_handle(cx), cx);
        self.appearance = Appearance::Themes(themes);
        cx.notify();
    }

    fn show_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.settings.font.clone();
        let fonts = cx.new(|cx| {
            let mut view = FontView::new(chosen.as_deref(), cx);
            view.embed();
            view
        });
        let heard = cx.subscribe_in(&fonts, window, |view, _, event, window, cx| {
            if let FontEvent::Chosen(font) = event {
                cx.emit(SettingsEvent::Font(font.clone()));
            }
            view.back(window, cx);
        });
        self._heard.push(heard);
        window.focus(&fonts.focus_handle(cx), cx);
        self.appearance = Appearance::Fonts(fonts);
        cx.notify();
    }

    /// From a list of the appearance to what it shows first.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_previews(cx);
        self.appearance = Appearance::Summary;
        self._heard.clear();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The categories shown, those that have what is searched.
    fn categories(&self, cx: &App) -> Vec<Category> {
        matching(cx.global::<Preferences>().language, &self.query)
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let held = stroke.modifiers;
        let own = self.focus.is_focused(window);
        match stroke.key.as_str() {
            "escape" if !own => {
                // From what a category holds back to the list of categories.
                window.focus(&self.focus, cx);
            }
            "escape" if !self.query.is_empty() => self.query.clear(),
            "escape" => self.close(cx),
            "up" | "down" if own => {
                let shown = self.categories(cx);
                let at = shown.iter().position(|c| *c == self.category);
                let next = match (at, stroke.key.as_str()) {
                    (Some(rank), "up") => rank.checked_sub(1),
                    (Some(rank), _) => Some(rank + 1).filter(|&next| next < shown.len()),
                    (None, _) => Some(0),
                };
                if let Some(category) = next.and_then(|rank| shown.get(rank)).copied() {
                    self.go_to(category, window, cx);
                }
            }
            "backspace" if own => {
                self.query.pop();
                self.follow_search(window, cx);
            }
            "tab" | "right" | "enter" if own => self.focus_content(window, cx),
            _ if own => {
                if let Some(letter) = stroke.key_char.as_deref().and_then(|text| {
                    let mut letters = text.chars();
                    letters.next().filter(|_| letters.next().is_none())
                }) && !held.control
                    && !held.platform
                    && !held.alt
                    && !letter.is_control()
                {
                    self.query.push(letter);
                    self.follow_search(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Leaves the page, saving the form in view; it stays when that form says
    /// what cannot be understood.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.leave(cx) {
            self.drop_previews(cx);
            cx.emit(SettingsEvent::Closed);
        }
    }

    /// Takes the page to the first category that has what is searched.
    fn follow_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.categories(cx);
        if !shown.contains(&self.category)
            && let Some(first) = shown.first().copied()
        {
            self.go_to(first, window, cx);
        }
    }

    /// Hands the keyboard to what the category holds.
    fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = match (&self.form, &self.shortcuts, &self.appearance) {
            (_, _, Appearance::Themes(view)) => view.focus_handle(cx),
            (_, _, Appearance::Fonts(view)) => view.focus_handle(cx),
            (_, Some(view), _) => view.focus_handle(cx),
            (Some(view), _, _) => view.focus_handle(cx),
            _ => return,
        };
        window.focus(&target, cx);
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let text = appearance::colour(theme.foreground);
        let selection = appearance::colour(theme.selection);
        let border = appearance::colour(theme.border());
        let shown = self.categories(cx);

        let search = div()
            .flex_none()
            .px_2()
            .py_1()
            .opacity(if self.query.is_empty() { 0.5 } else { 1.0 })
            .child(SharedString::from(if self.query.is_empty() {
                format!("⌕ {}", language.text(Text::TypeToSearch))
            } else {
                format!("⌕ {}", self.query)
            }));
        let list = shown.iter().map(|&category| {
            div()
                .id(("category", category as usize))
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .when(category == self.category, |line| line.bg(selection))
                .child(language.text(category.text()))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.go_to(category, window, cx);
                }))
        });
        let nothing = shown.is_empty().then(|| {
            div()
                .px_2()
                .py_1()
                .opacity(0.5)
                .child(language.text(Text::VaultNothingFound))
        });
        // A form with changes is written on leaving.
        let edited = self
            .form
            .as_ref()
            .is_some_and(|form| form.read(cx).dialog.unwritten());
        let sidebar = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .w(px(180.0))
            .pr_3()
            .border_r_1()
            .border_color(border)
            .child(search)
            .children(list)
            .children(nothing)
            .child(div().flex_1())
            .child(
                ui::button(
                    "close",
                    language.text(if edited {
                        Text::SaveAndClose
                    } else {
                        Text::Close
                    }),
                    if edited { Look::Main } else { Look::Plain },
                    false,
                    theme,
                )
                .on_click(cx.listener(|view, _, _, cx| view.close(cx))),
            );

        let found = !shown.is_empty();
        let heading = div()
            .flex_none()
            .text_size(px(16.0))
            .font_weight(gpui::FontWeight::BOLD)
            .child(language.text(self.category.text()));
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .children(found.then_some(heading))
            .children(found.then(|| self.content(theme, cx)));

        let card = div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .gap_3()
            .w(px(860.0))
            .h(px(560.0))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(border)
            .bg(appearance::colour(theme.background))
            .shadow_lg()
            .child(sidebar)
            .child(content);

        let lightly = self.previewing() || self.choosing_font();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            // Light enough for what is previewed to show beneath.
            .bg(rgba(if lightly { 0x0000_0022 } else { 0x0000_0066 }))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Settings")
            .occlude()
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
    }
}

impl SettingsView {
    /// What the category in view holds.
    fn content(
        &mut self,
        theme: sgkterm_core::theme::Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let language = cx.global::<Preferences>().language;
        match self.category {
            Category::Keyboard => match &self.shortcuts {
                Some(view) => div()
                    .flex_1()
                    .min_h_0()
                    .child(view.clone())
                    .into_any_element(),
                None => div().into_any_element(),
            },
            Category::Agents => match &self.agents {
                Some(view) => view.clone().into_any_element(),
                None => div().into_any_element(),
            },
            Category::Appearance => match &self.appearance {
                Appearance::Themes(view) => div()
                    .flex_1()
                    .min_h_0()
                    .child(view.clone())
                    .into_any_element(),
                Appearance::Fonts(view) => div()
                    .flex_1()
                    .min_h_0()
                    .child(view.clone())
                    .into_any_element(),
                Appearance::Summary => self.appearance_summary(theme, cx),
            },
            category => {
                let buttons = self.command_buttons(category, theme, cx);
                let explanation = (category == Category::Security)
                    .then(|| language.text(Text::SecurityExplanation));
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .children(
                        self.form
                            .as_ref()
                            .map(|form| div().flex_1().min_h_0().child(form.clone())),
                    )
                    .children(explanation.map(|said| div().flex_none().opacity(0.7).child(said)))
                    .child(div().flex().flex_wrap().gap_2().children(buttons))
                    .into_any_element()
            }
        }
    }

    /// The buttons that lead to the windows of the category.
    fn command_buttons(
        &self,
        category: Category,
        theme: sgkterm_core::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let language = cx.global::<Preferences>().language;
        let updates = updater::state(cx);
        category
            .commands()
            .iter()
            .copied()
            // Only a build that carries an update engine has what to say.
            .filter(|command| {
                !matches!(
                    command,
                    Command::CheckForUpdates | Command::AutomaticUpdates
                ) || updates.is_some()
            })
            .map(|command| {
                let mut label = language.text(command.label()).to_owned();
                if command == Command::AutomaticUpdates {
                    label = format!("{} {label}", if updates == Some(true) { "✓" } else { "☐" });
                }
                ui::button(
                    ("command", command as usize),
                    label,
                    Look::Plain,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Run(command))))
                .into_any_element()
            })
            .collect()
    }

    /// What is chosen for the look, and what changes it.
    fn appearance_summary(
        &mut self,
        theme: sgkterm_core::theme::Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let language = cx.global::<Preferences>().language;
        let themes = cx.global::<Themes>();
        let theme_name = themes.choice.theme.clone();
        let font = self
            .settings
            .font
            .clone()
            .unwrap_or_else(|| language.text(Text::FontShipped).to_owned());
        let size = self.settings.text_size();
        let words = self.settings.highlight.len();
        let row = |name: Text, value: String, buttons: Vec<gpui::AnyElement>| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(language.text(name)),
                        )
                        .child(
                            div()
                                .opacity(0.7)
                                .truncate()
                                .child(SharedString::from(value)),
                        ),
                )
                .child(div().flex().flex_none().gap_2().children(buttons))
        };
        let plain =
            |id: &'static str, label: String| ui::button(id, label, Look::Plain, false, theme);
        let theme_row = row(
            Text::ThemesTitle,
            theme_name,
            vec![
                plain("theme", language.text(Text::ChooseButton).to_owned())
                    .on_click(cx.listener(|view, _, window, cx| view.show_themes(None, window, cx)))
                    .into_any_element(),
            ],
        );
        let font_row = row(
            Text::FontsTitle,
            font,
            vec![
                plain("font", language.text(Text::ChooseButton).to_owned())
                    .on_click(cx.listener(|view, _, window, cx| view.show_fonts(window, cx)))
                    .into_any_element(),
            ],
        );
        let size_row = row(
            Text::TextSizeSetting,
            format!("{size}"),
            vec![
                plain("smaller", "−".to_owned())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::TextSize(Some(-1)))))
                    .into_any_element(),
                plain("larger", "+".to_owned())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::TextSize(Some(1)))))
                    .into_any_element(),
                plain("usual", language.text(Text::UsualSize).to_owned())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::TextSize(None))))
                    .into_any_element(),
            ],
        );
        let words_row = row(
            Text::HighlightedWords,
            language.highlighted_count(words),
            vec![
                plain("words", language.text(Text::ChangeKept).to_owned())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::EditWords)))
                    .into_any_element(),
            ],
        );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(theme_row)
            .child(font_row)
            .child(size_row)
            .child(words_row)
            .child(div().opacity(0.7).child(language.text(Text::TextSizeScope)))
            .into_any_element()
    }
}
