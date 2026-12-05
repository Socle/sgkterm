// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The content of the vault, the keys of the user and the workspaces, drawn
//! over the terminals.

use std::{env, path::PathBuf};

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    ScrollHandle, SharedString, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    i18n::Text,
    inventory::Catalog,
    key_files::{self, KeyInfo},
    panel::{Panel, key_rows, name_places, vault_rows, workspace_rows},
    vault::SecretId,
};

use crate::{
    Preferences, appearance, saved,
    secrets::{self, Secrets},
    servers,
    servers::Servers,
    ui::{self, Look},
};

/// Which list is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// What the vault keeps.
    Vault,
    /// The private keys.
    Keys,
    /// The workspaces.
    Workspaces,
}

/// What the list tells the window.
pub enum PanelEvent {
    /// The user is done.
    Closed,
    /// The user wants a new key.
    NewKey,
    /// The user wants to write a password into the vault.
    AddPassword,
    /// The user wants another value for a password of the vault.
    ChangeKept(SecretId),
    /// The user wants Touch ID to open the vault.
    TrustTouchId,
    /// The user wants Touch ID to stop opening the vault.
    DistrustTouchId,
    /// The user wants another master password.
    ChangePassword,
    /// The user wants a workspace opened.
    OpenWorkspace(String),
    /// The user wants the tab shown kept as a workspace.
    SaveTab,
    /// The user wants a workspace renamed.
    RenameWorkspace(String),
}

/// A list on screen.
pub struct PanelView {
    pub kind: PanelKind,
    list: Panel,
    entries: Vec<SecretId>,
    keys: Vec<KeyInfo>,
    /// The names of the workspaces.
    names: Vec<String>,
    /// What the last action did.
    status: Option<String>,
    /// Whether Touch ID could be used when the list was opened: asking macOS at
    /// each drawing would be wasteful.
    touch_id: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<PanelEvent> for PanelView {}

impl Focusable for PanelView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The folder where the keys of the user are.
pub fn key_folder() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".ssh")
}

impl PanelView {
    /// Shows a list; `selected` names the key to start on.
    pub fn new(kind: PanelKind, selected: Option<&PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            kind,
            list: Panel::default(),
            entries: Vec::new(),
            keys: Vec::new(),
            names: Vec::new(),
            status: None,
            touch_id: kind == PanelKind::Vault && sgkterm_macos::touch_id_available(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        view.reload(cx);
        let rank = selected.and_then(|file| view.keys.iter().position(|key| key.file == *file));
        if let Some(rank) = rank {
            view.list.select(rank);
            view.scroll.scroll_to_item(rank);
        }
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let rows = match self.kind {
            PanelKind::Vault => {
                self.entries = cx.global::<Secrets>().vault.with(|vault| vault.entries());
                let mut rows = vault_rows(language, &self.entries);
                let servers = cx.global::<Servers>();
                let catalog = Catalog::new(&servers.inventory, &servers.organisation);
                name_places(&mut rows, &self.entries, &catalog);
                rows
            }
            PanelKind::Keys => {
                self.keys = key_files::list(&key_folder());
                key_rows(language, &self.keys)
            }
            PanelKind::Workspaces => match saved::workspaces(language) {
                Ok(workspaces) => {
                    let all = workspaces.all();
                    self.names = all.iter().map(|one| one.name.clone()).collect();
                    workspace_rows(language, all)
                }
                Err(problem) => {
                    self.status = Some(problem);
                    self.names = Vec::new();
                    Vec::new()
                }
            },
        };
        self.list.replace(rows);
    }

    /// Puts the selection on the workspace of a name.
    pub fn choose_name(&mut self, name: &str) {
        let rank = self
            .names
            .iter()
            .position(|own| own.to_lowercase() == name.trim().to_lowercase());
        if let Some(rank) = rank {
            self.list.select(rank);
            self.scroll.scroll_to_item(rank);
        }
    }

    /// The workspace selected.
    fn chosen_name(&self) -> Option<String> {
        self.names.get(self.list.selected()?).cloned()
    }

    fn open_chosen(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.chosen_name() {
            cx.emit(PanelEvent::OpenWorkspace(name));
        }
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        let Some(rank) = self.list.request_removal() else {
            cx.notify();
            return;
        };
        if self.kind == PanelKind::Workspaces {
            let language = cx.global::<Preferences>().language;
            if let Some(name) = self.names.get(rank) {
                self.status = saved::remove(name, language).err();
            }
            self.reload(cx);
            cx.notify();
            return;
        }
        let Some(entry) = self.entries.get(rank).cloned() else {
            return;
        };
        let secrets = cx.global::<Secrets>();
        if let Err(error) = secrets.vault.with(|vault| vault.forget(&entry)) {
            let language = cx.global::<Preferences>().language;
            self.status = Some(language.vault_error(&error));
        }
        self.reload(cx);
        cx.notify();
    }

    /// Asks for another value of the selected password, if it is one.
    fn change_chosen(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.chosen_password() {
            cx.emit(PanelEvent::ChangeKept(entry));
        }
    }

    /// The selected secret of the vault, unless it is a passphrase, which is
    /// changed with its key.
    fn chosen_password(&self) -> Option<SecretId> {
        let entry = self.entries.get(self.list.selected()?)?;
        (!matches!(entry, SecretId::Passphrase(_))).then(|| entry.clone())
    }

    /// Turns on or off offering the passwords on every server.
    fn toggle_everywhere(&mut self, cx: &mut Context<Self>) {
        let everywhere = !servers::fills_everywhere(cx);
        let language = cx.global::<Preferences>().language;
        let said = if everywhere {
            Text::FillEverywhereOn
        } else {
            Text::FillEverywhereOff
        };
        self.status = Some(
            servers::fill_everywhere(everywhere, cx)
                .unwrap_or_else(|| language.text(said).to_owned()),
        );
        cx.notify();
    }

    fn copy_key(&mut self, cx: &mut Context<Self>) {
        let key = self.list.selected().and_then(|rank| self.keys.get(rank));
        if let Some(key) = key {
            cx.write_to_clipboard(ClipboardItem::new_string(key.public.clone()));
            let language = cx.global::<Preferences>().language;
            self.status = Some(language.text(Text::PublicKeyCopied).to_owned());
            cx.notify();
        }
    }

    fn move_by(&mut self, step: fn(&mut Panel), cx: &mut Context<Self>) {
        step(&mut self.list);
        self.status = None;
        if let Some(rank) = self.list.selected() {
            self.scroll.scroll_to_item(rank);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.move_by(Panel::previous, cx),
            "down" => self.move_by(Panel::next, cx),
            "backspace" | "delete" if self.kind != PanelKind::Keys => self.forget(cx),
            "enter" if self.kind == PanelKind::Keys => self.copy_key(cx),
            "enter" if self.kind == PanelKind::Workspaces => self.open_chosen(cx),
            "enter" if self.kind == PanelKind::Vault => self.change_chosen(cx),
            "n" if self.kind == PanelKind::Vault => cx.emit(PanelEvent::AddPassword),
            "s" if self.kind == PanelKind::Workspaces => cx.emit(PanelEvent::SaveTab),
            "r" if self.kind == PanelKind::Workspaces => {
                if let Some(name) = self.chosen_name() {
                    cx.emit(PanelEvent::RenameWorkspace(name));
                }
            }
            "escape" if self.list.armed() => {
                self.list.withdraw();
                cx.notify();
            }
            "escape" => cx.emit(PanelEvent::Closed),
            _ => {}
        }
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
    }
}

impl Render for PanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let kind = self.kind;
        let vault = kind == PanelKind::Vault;
        let selected = self.list.selected();

        let rows: Vec<_> = self
            .list
            .rows
            .iter()
            .enumerate()
            .map(|(rank, row)| {
                div()
                    .id(("row", rank))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(selected == Some(rank), |line| line.bg(selection))
                    .child(SharedString::from(row.title.clone()))
                    .children(row.detail.lines().map(|line| {
                        div()
                            .text_size(px(11.0))
                            .opacity(0.7)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(line.to_owned()))
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.list.select(rank);
                        view.status = None;
                        cx.notify();
                    }))
            })
            .collect();
        let empty = (rows.is_empty() && self.status.is_none()).then(|| {
            language.text(match kind {
                PanelKind::Vault => Text::VaultEmpty,
                PanelKind::Keys => Text::NoKeys,
                PanelKind::Workspaces => Text::NoWorkspaces,
            })
        });

        let button = |id: &'static str, label: Text| {
            let look = if id == "open" || id == "new" || id == "add" {
                Look::Main
            } else {
                Look::Plain
            };
            ui::button(id, language.text(label), look, false, theme)
        };
        let mut actions = div().flex().flex_wrap().gap_2();
        if kind == PanelKind::Workspaces {
            if selected.is_some() {
                actions = actions
                    .child(
                        button("open", Text::OpenButton)
                            .on_click(cx.listener(|view, _, _, cx| view.open_chosen(cx))),
                    )
                    .child(button("rename", Text::RenameButton).on_click(cx.listener(
                        |view, _, _, cx| {
                            if let Some(name) = view.chosen_name() {
                                cx.emit(PanelEvent::RenameWorkspace(name));
                            }
                        },
                    )));
                let label = if self.list.armed() {
                    Text::ConfirmRemove
                } else {
                    Text::DeleteButton
                };
                actions = actions.child(
                    button("remove", label)
                        .when(self.list.armed(), |button| button.text_color(danger))
                        .on_click(cx.listener(|view, _, _, cx| view.forget(cx))),
                );
            }
            actions = actions.child(
                button("save-tab", Text::SaveTab)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::SaveTab))),
            );
        } else if vault {
            actions = actions.child(
                button("add", Text::AddPassword)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::AddPassword))),
            );
            if self.chosen_password().is_some() {
                actions = actions.child(
                    button("change", Text::ChangeKept)
                        .on_click(cx.listener(|view, _, _, cx| view.change_chosen(cx))),
                );
            }
            let on = servers::fills_everywhere(cx);
            actions = actions.child(
                div()
                    .id("everywhere")
                    .flex()
                    .w_full()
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
                            .border_color(appearance::colour(theme.muted()))
                            .when(on, |tick| tick.child("✓")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(language.text(Text::FillEverywhere)),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_everywhere(cx))),
            );
            if selected.is_some() {
                let label = if self.list.armed() {
                    Text::ConfirmForget
                } else {
                    Text::Forget
                };
                actions = actions.child(
                    button("forget", label)
                        .when(self.list.armed(), |button| button.text_color(danger))
                        .on_click(cx.listener(|view, _, _, cx| view.forget(cx))),
                );
            }
            actions = actions.child(button("lock", Text::Lock).on_click(cx.listener(
                |_, _, _, cx| {
                    secrets::lock(cx);
                    cx.emit(PanelEvent::Closed);
                },
            )));
            actions = actions.child(
                button("password", Text::ChangeMasterPassword)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::ChangePassword))),
            );
            let secrets = cx.global::<Secrets>();
            if secrets.vault.with(|vault| vault.trusts_device()) {
                actions = actions.child(
                    button("distrust", Text::DisableTouchId)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::DistrustTouchId))),
                );
            } else if self.touch_id {
                actions =
                    actions
                        .child(button("trust", Text::EnableTouchId).on_click(
                            cx.listener(|_, _, _, cx| cx.emit(PanelEvent::TrustTouchId)),
                        ));
            }
        } else {
            if selected.is_some() {
                actions = actions.child(
                    button("copy", Text::CopyPublicKey)
                        .on_click(cx.listener(|view, _, _, cx| view.copy_key(cx))),
                );
            }
            actions = actions.child(
                button("new", Text::Generate)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::NewKey))),
            );
        }
        let close = button("close", Text::Close)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::Closed)));

        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(560.0))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(border)
            .bg(paper)
            .shadow_lg()
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(language.text(match kind {
                        PanelKind::Vault => Text::VaultTitle,
                        PanelKind::Keys => Text::KeysTitle,
                        PanelKind::Workspaces => Text::WorkspacesTitle,
                    })),
            )
            .child(
                div()
                    .id("rows")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .children(empty.map(|empty| div().opacity(0.7).child(empty)))
            .children(
                self.status
                    .clone()
                    .map(|status| div().child(SharedString::from(status))),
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
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .key_context("Panel")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .child(card)
    }
}
