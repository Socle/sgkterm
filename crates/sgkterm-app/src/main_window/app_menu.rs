// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The menu of a desktop that has no bar of menus: a button of the bar opens the
//! names of the sections, and the entries of one beside them.

use gpui::{
    AnyElement, Context, Div, MouseDownEvent, SharedString, Window, anchored, deferred, div, point,
    prelude::*, px,
};
use sgkterm_core::{
    i18n::Text,
    menu::{Command, Entry, TerminalPlace, button_menu, section_lines},
    theme::Theme,
    vault::VaultState,
};

use super::{MainWindow, title_bar, window_frame};
use crate::{
    Preferences,
    actions::{self, CopyData, Keys, Synchronise},
    appearance,
    icons::{self, Icon},
    preferences,
    secrets::Secrets,
    updater,
};

/// Whether the system lays out no menu of its own.
pub(super) const NEEDED: bool = !cfg!(target_os = "macos");
/// The room the button takes on the bar, with what separates it.
pub(super) const BUTTON: f32 = 32.0;
/// Where the button ends, with nothing before it: a click on it is not one beside
/// the menu.
const BUTTON_EDGE: f32 = 44.0;

/// A column of the menu.
fn column(theme: Theme, width: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(width))
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(appearance::colour(theme.chrome))
        .bg(appearance::colour(theme.background))
        .shadow_lg()
}

impl MainWindow {
    /// The button that opens the menu, and closes it.
    pub(super) fn app_menu_button(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let words = cx.global::<Preferences>().language.text(Text::MenuButton);
        title_bar::square("menu", theme)
            .child(icons::icon(Icon::Menu, 16.0, theme.muted()))
            .tooltip(icons::tip(words.to_owned()))
            .on_click(cx.listener(|main, _, _, cx| {
                main.bar.app = match main.bar.app {
                    Some(_) => None,
                    None => Some(0),
                };
                cx.notify();
            }))
            .into_any_element()
    }

    /// The menu, when it is open.
    pub(super) fn app_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.bar.app?;
        let theme = appearance::interface(window.appearance(), cx);
        let hover = appearance::colour(theme.selection);
        let muted = appearance::colour(theme.muted());
        let language = cx.global::<Preferences>().language;
        // The buttons of the window, when on the left, come before this one.
        let before = window_frame::controls(window, cx).0.len() as f32;
        let edge = px(BUTTON_EDGE + before * window_frame::BUTTON);
        let place = TerminalPlace {
            vault_open: cx.global::<Secrets>().state() == VaultState::Open,
            ..self
                .active_view()
                .filter(|_| !self.at_home)
                .map_or_else(TerminalPlace::default, |view| view.read(cx).holds())
        };

        let names: Vec<_> = button_menu()
            .enumerate()
            .map(|(rank, (title, _))| {
                div()
                    .id(("section", rank))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_3()
                    .py_1()
                    .when(rank == open, |name| name.bg(hover))
                    .child(language.text(title))
                    .child(icons::icon(Icon::Next, 12.0, theme.muted()))
                    // The pointer is enough, as in the menus of a desktop.
                    .on_hover(cx.listener(move |main, over: &bool, _, cx| {
                        if *over && main.bar.app.is_some() {
                            main.bar.app = Some(rank);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |main, _, _, cx| {
                        main.bar.app = Some(rank);
                        cx.notify();
                    }))
            })
            .collect();

        let (_, groups) = button_menu().nth(open)?;
        // Only a build that looks for versions has what to say about them.
        let updates = updater::state(cx);
        let groups: Vec<_> = groups
            .iter()
            .copied()
            .filter(|group| updates.is_some() || !group.contains(&Command::CheckForUpdates))
            .collect();
        let lines = section_lines(language, &groups, place, &cx.global::<Keys>().shortcuts);
        let mut entries: Vec<AnyElement> = lines
            .into_iter()
            .enumerate()
            .map(|(rank, (entry, keys))| match entry {
                Entry::Separator => div()
                    .my_1()
                    .h(px(1.0))
                    .bg(appearance::colour(theme.chrome))
                    .into_any_element(),
                Entry::Item {
                    command,
                    label,
                    enabled,
                } => {
                    let keys = if command == Command::AutomaticUpdates && updates == Some(true) {
                        "✓".to_owned()
                    } else {
                        keys
                    };
                    div()
                        .id(("app-menu", rank))
                        .flex()
                        .justify_between()
                        .gap_6()
                        .px_3()
                        .py_1()
                        .child(label)
                        .child(div().text_color(muted).child(SharedString::from(keys)))
                        .when(!enabled, |item| item.opacity(0.4))
                        .when(enabled, |item| {
                            item.hover(|style| style.bg(hover)).on_click(cx.listener(
                                move |main, _, window, cx| {
                                    main.bar.app = None;
                                    window.dispatch_action(actions::of(command), cx);
                                    cx.notify();
                                },
                            ))
                        })
                        .into_any_element()
                }
            })
            .collect();
        // The synchronisation of the files, in the section of the application.
        if open == 0 {
            let synchronise = div()
                .id("app-menu-synchronise")
                .px_3()
                .py_1()
                .child(language.text(Text::SynchroniseMenu))
                .hover(|style| style.bg(hover))
                .on_click(cx.listener(|main, _, window, cx| {
                    main.bar.app = None;
                    window.dispatch_action(Box::new(Synchronise), cx);
                    cx.notify();
                }));
            entries.insert(0, synchronise.into_any_element());
        }
        // The files of another version, in the section of the application.
        if open == 0 && preferences::files_source().is_some() {
            let copy = div()
                .id("app-menu-copy")
                .px_3()
                .py_1()
                .child(language.text(Text::CopyDataMenu))
                .hover(|style| style.bg(hover))
                .on_click(cx.listener(|main, _, window, cx| {
                    main.bar.app = None;
                    window.dispatch_action(Box::new(CopyData), cx);
                    cx.notify();
                }));
            entries.insert(0, copy.into_any_element());
        }

        let menu = div()
            .flex()
            .items_start()
            .gap_1()
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(13.0))
            .occlude()
            // The keyboard stays where the commands are to go.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(move |main, event: &MouseDownEvent, _, cx| {
                let at = event.position;
                if at.x < edge && at.y < px(title_bar::HEIGHT) {
                    return;
                }
                main.bar.app = None;
                cx.notify();
            }))
            .child(column(theme, 150.0).children(names))
            .child(column(theme, 280.0).children(entries));
        Some(
            deferred(
                anchored()
                    .position(point(px(4.0), px(title_bar::HEIGHT)))
                    .snap_to_window_with_margin(px(4.0))
                    .child(menu),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
