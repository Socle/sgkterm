// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The content of the vault, the keys of the user and the workspaces, drawn
//! over the terminals.

use std::{collections::BTreeMap, env, path::PathBuf};

use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementInputHandler, EventEmitter, FocusHandle,
    Focusable, KeyDownEvent, MouseButton, ScrollHandle, SharedString, Window, canvas, div,
    prelude::*, px, rgba,
};
use sgkterm_core::{
    dialog::TextField,
    i18n::Text,
    inventory::{Catalog, SudoScope},
    key_files::{self, KeyInfo},
    panel::{Panel, VaultGroup, key_rows, vault_list, workspace_rows},
    vault::{SecretId, VaultState},
};

use crate::{
    Preferences, appearance,
    field_line::{FieldLine, Pointer},
    icons::{self, Icon},
    keys, saved,
    secrets::{self, Secrets},
    servers::{self, Servers},
    text_input::{TextInput, text_input},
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
    /// Asks for an identity, which belongs to a folder or a server.
    AddIdentity,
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
    /// What the vault is searched for.
    search: TextField,
    /// Whether what is typed goes to the search.
    searching: bool,
    /// Text being composed by the input method.
    composing: String,
    /// How many secrets the vault holds, whatever is searched.
    held: usize,
    /// Whether the selection is to be brought into sight.
    reveal: bool,
}

impl TextInput for PanelView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.searching {
            self.edit_search(|search| search.insert(text), cx);
        }
    }
}

text_input!(PanelView);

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
            search: TextField::default(),
            searching: false,
            composing: String::new(),
            held: 0,
            reveal: false,
        };
        // Once, as the vault is opened to be looked at, not at each redrawing.
        if kind == PanelKind::Vault {
            Self::move_to_identities(cx);
        }
        view.reload(cx);
        let rank = selected.and_then(|file| view.keys.iter().position(|key| key.file == *file));
        if let Some(rank) = rank {
            view.list.select(rank);
            view.scroll.scroll_to_item(rank);
        }
        view
    }

    /// Moves the passwords kept for an account of a server or a folder to the
    /// identity that now stands for it, when the vault is open. One that the
    /// identity already holds the same is not kept twice; a different one is
    /// left where it is.
    fn move_to_identities(cx: &mut Context<Self>) {
        let servers = cx.global::<Servers>();
        let catalog = Catalog::new(&servers.inventory, &servers.organisation);
        cx.global::<Secrets>().vault.with(|vault| {
            if vault.state() != VaultState::Open {
                return;
            }
            for (from, to) in catalog.legacy_moves(&vault.entries()) {
                let Some(secret) = vault.secret(&from) else {
                    continue;
                };
                match vault.secret(&to) {
                    None => {
                        if vault.remember(to, &secret).is_ok() {
                            let _ = vault.forget(&from);
                        }
                    }
                    Some(held) if held == secret => {
                        let _ = vault.forget(&from);
                    }
                    Some(_) => {}
                }
            }
        });
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let rows = match self.kind {
            PanelKind::Vault => {
                let entries = cx.global::<Secrets>().vault.with(|vault| vault.entries());
                self.held = entries.len();
                let servers = cx.global::<Servers>();
                let catalog = Catalog::new(&servers.inventory, &servers.organisation);
                // The folder of the servers to be filed has no path to say.
                let named = |place: &str| {
                    let name = catalog.place_name(place)?;
                    Some(if name.is_empty() {
                        language.text(Text::Unsorted).to_owned()
                    } else {
                        name
                    })
                };
                let scopes: BTreeMap<String, SudoScope> = servers
                    .organisation
                    .sudo_scopes()
                    .map(|(account, scope)| (account.to_owned(), scope.clone()))
                    .collect();
                let (entries, rows) =
                    vault_list(language, &entries, named, &scopes, self.search.text());
                self.entries = entries;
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
        } else if let SecretId::Sudo(account) = &entry {
            // Where it was offered goes with it.
            servers::forget_sudo_scope(account, cx);
        }
        self.reload(cx);
        cx.notify();
    }

    /// Edits the search and lists what it now finds.
    fn edit_search(&mut self, edit: impl FnOnce(&mut TextField), cx: &mut Context<Self>) {
        edit(&mut self.search);
        self.status = None;
        self.reload(cx);
        self.list.select(0);
        cx.notify();
    }

    /// Gives up the search.
    fn end_search(&mut self, cx: &mut Context<Self>) {
        self.searching = false;
        self.composing.clear();
        self.edit_search(|search| *search = TextField::default(), cx);
    }

    /// The keys of the search; the others type it. Says whether the key was
    /// dealt with here.
    fn search_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.composing.is_empty() {
            return true;
        }
        match event.keystroke.key.as_str() {
            "up" | "down" | "enter" => false,
            "escape" => {
                self.end_search(cx);
                cx.stop_propagation();
                true
            }
            _ => {
                if let Some(edit) = keys::field_edit(&event.keystroke) {
                    self.edit_search(
                        |search| {
                            search.apply(edit);
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }
                true
            }
        }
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
        if self.kind == PanelKind::Vault {
            self.reveal = true;
        } else if let Some(rank) = self.list.selected() {
            self.scroll.scroll_to_item(rank);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.searching && self.search_key(event, cx) {
            return;
        }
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
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let kind = self.kind;
        let selected = self.list.selected();

        if kind == PanelKind::Vault {
            return self.vault_card(window, cx).into_any_element();
        }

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

        self.over(card.into_any_element(), window, cx)
            .into_any_element()
    }
}

impl PanelView {
    /// Puts a card over the terminals, which gets the keyboard.
    fn over(
        &self,
        card: AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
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

    /// The window of the vault: what it keeps by kind, then its settings.
    fn vault_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = appearance::interface(window.appearance(), cx);
        let paper = appearance::colour(theme.background);
        let chrome = appearance::colour(theme.chrome);
        let border = appearance::colour(theme.border());
        let ring = appearance::colour(theme.focus_ring());
        let danger = appearance::colour(theme.ansi[1]);
        let muted = appearance::colour(theme.muted());
        let selection = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;
        let selected = self.list.selected();
        let armed = self.list.armed();
        let changeable = self.chosen_password().is_some();

        let button = |id: &'static str, label: Text, look: Look| {
            ui::button(id, language.text(label), look, false, theme)
        };

        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(language.text(Text::VaultTitle)),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(muted)
                    .child(SharedString::from(language.vault_holds(self.held))),
            )
            .child(
                button("lock", Text::Lock, Look::Plain).on_click(cx.listener(|_, _, _, cx| {
                    secrets::lock(cx);
                    cx.emit(PanelEvent::Closed);
                })),
            );

        let composing = if self.searching {
            self.composing.as_str()
        } else {
            ""
        };
        let (shown, cursor) = self.search.shown(composing);
        let placeholder = (!self.searching && self.search.text().is_empty())
            .then(|| language.text(Text::VaultSearch).into());
        let line = FieldLine {
            id: ("vault-search", 0),
            text: shown,
            placeholder,
            cursor,
            active: self.searching,
            selected: self
                .search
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
            view.searching = true;
            pointer.act_on(&mut view.search, cx);
            cx.notify();
        }))
        .size_full();
        // Only a search being typed takes the input method: the letters are
        // otherwise shortcuts of the list.
        let input = self.searching.then(|| {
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
        });
        let search = div()
            .id("vault-search-box")
            .relative()
            .flex_none()
            .h(px(28.0))
            .rounded_md()
            .border_1()
            .border_color(if self.searching { ring } else { chrome })
            .bg(paper)
            .children(input)
            .child(line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    window.focus(&view.focus, cx);
                    view.searching = true;
                    cx.notify();
                }),
            );

        let mut lines: Vec<AnyElement> = Vec::new();
        let mut headed: Option<Text> = None;
        // Which line of the list each row is, headings counted.
        let mut places = Vec::new();
        for (rank, row) in self.list.rows.iter().enumerate() {
            let heading = row.group.map(VaultGroup::text);
            if heading != headed {
                headed = heading;
                lines.extend(headed.map(|text| {
                    div()
                        .flex_none()
                        .pt_2()
                        .px_2()
                        .text_size(px(11.0))
                        .text_color(muted)
                        .child(language.text(text))
                        .into_any_element()
                }));
            }
            places.push(lines.len());
            let drawing = match row.group {
                Some(VaultGroup::Folders) => Icon::Folder,
                Some(VaultGroup::Sudo) => Icon::Terminal,
                Some(VaultGroup::Keys) => Icon::File,
                Some(VaultGroup::Kerberos | VaultGroup::Identities) => Icon::Info,
                Some(VaultGroup::Servers) | None => Icon::Server,
            };
            let chosen = selected == Some(rank);
            let words = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .truncate()
                        .child(SharedString::from(row.title.clone())),
                )
                .children((!row.detail.is_empty()).then(|| {
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(muted)
                        .child(SharedString::from(row.detail.clone()))
                }));
            // What acts on a secret stands on its line.
            let change = (chosen && changeable).then(|| {
                button("change", Text::ChangeKept, Look::Plain)
                    .on_click(cx.listener(|view, _, _, cx| view.change_chosen(cx)))
            });
            let forget = chosen.then(|| {
                let label = if armed {
                    Text::ConfirmForget
                } else {
                    Text::Forget
                };
                button("forget", label, Look::Plain)
                    .when(armed, |button| button.text_color(danger))
                    .on_click(cx.listener(|view, _, _, cx| view.forget(cx)))
            });
            lines.push(
                div()
                    .id(("row", rank))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(chosen, |line| line.bg(selection))
                    .when(!chosen, |line| line.hover(|style| style.bg(chrome)))
                    .child(icons::icon(drawing, 16.0, theme.muted()))
                    .child(words)
                    .children(change)
                    .children(forget)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        window.focus(&view.focus, cx);
                        if view.list.selected() != Some(rank) {
                            view.list.select(rank);
                            view.status = None;
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if std::mem::take(&mut self.reveal)
            && let Some(&line) = selected.and_then(|rank| places.get(rank))
        {
            // The first one keeps its heading in sight.
            self.scroll.scroll_to_item(if line == 1 { 0 } else { line });
        }
        let empty = lines.is_empty().then(|| {
            language.text(if self.held == 0 {
                Text::VaultEmpty
            } else {
                Text::VaultNothingFound
            })
        });

        let tick = |id: &'static str, label: Text, on: bool| {
            div()
                .id(id)
                .flex()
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
                        .border_color(muted)
                        .when(on, |tick| tick.child("✓")),
                )
                .child(div().flex_1().min_w(px(0.0)).child(language.text(label)))
        };
        let trusted = cx
            .global::<Secrets>()
            .vault
            .with(|vault| vault.trusts_device());
        let touch_id = (trusted || self.touch_id).then(|| {
            tick("touch-id", Text::TouchIdOpens, trusted).on_click(cx.listener(
                move |_, _, _, cx| {
                    cx.emit(if trusted {
                        PanelEvent::DistrustTouchId
                    } else {
                        PanelEvent::TrustTouchId
                    });
                },
            ))
        });
        let settings = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(border)
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(language.text(Text::VaultSettings)),
            )
            .children(touch_id)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(
                        button("password", Text::ChangeMasterPassword, Look::Plain).on_click(
                            cx.listener(|_, _, _, cx| cx.emit(PanelEvent::ChangePassword)),
                        ),
                    )
                    .child(
                        button("close", Text::Close, Look::Plain)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::Closed))),
                    ),
            );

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
            .child(header)
            .child(search)
            .child(
                div()
                    .id("rows")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(lines),
            )
            .children(empty.map(|empty| div().text_color(muted).child(empty)))
            .children(
                self.status
                    .clone()
                    .map(|status| div().child(SharedString::from(status))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("add-identity", Text::AddIdentityButton, Look::Main).on_click(
                            cx.listener(|view, _, _, cx| {
                                let language = cx.global::<Preferences>().language;
                                if sgkterm_core::dialog::Dialog::add_linked_identity(
                                    language,
                                    &servers::catalog(cx),
                                )
                                .is_none()
                                {
                                    view.status =
                                        Some(language.text(Text::NoPlaceForIdentity).to_owned());
                                    cx.notify();
                                } else {
                                    cx.emit(PanelEvent::AddIdentity);
                                }
                            }),
                        ),
                    )
                    .child(
                        button("add", Text::AddPassword, Look::Plain)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PanelEvent::AddPassword))),
                    ),
            )
            .child(settings);

        self.over(card.into_any_element(), window, cx)
    }
}
