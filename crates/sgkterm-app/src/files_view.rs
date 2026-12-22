// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the files of a server, at the side of the terminals: those of
//! the pane in front of it. The core says what it shows and asks for.

use crate::file_window;
use std::{collections::HashSet, ops::Range, time::SystemTime};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, DragMoveEvent, Entity, EntityId,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, PathPromptOptions, Pixels, Point, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, WeakEntity, Window, anchored, canvas, deferred, div, prelude::*, px,
    relative, uniform_list,
};
use sgkterm_core::{
    dialog::NameFor,
    file_list::{
        AccountLine, FileAction, FileList, Standing, Step, TerminalButton, folders_apart, standing,
    },
    i18n::{Language, Text},
    sftp::Kind,
    theme::Theme,
    transfers::{Choice, TransferRow, Transfers},
};

use crate::{
    Preferences,
    actions::ClosePane,
    appearance,
    icons::{self, Icon},
    side_view,
    terminal_view::TerminalView,
};

/// The height of the line of a file.
const ROW: f32 = 24.0;
/// The share of the panel the transfers do not go beyond: a question about one
/// takes room.
const TRANSFERS: f32 = 0.6;

/// What the panel tells the window.
pub enum FilesEvent {
    /// The user closes it.
    Closed,
    /// A name is wanted: the new one of something, or that of a new folder.
    AskName {
        /// What it is for.
        purpose: NameFor,
        /// The name now borne, for a renaming.
        current: String,
    },
    /// The user wants the keyboard back in the terminal.
    Leave,
}

/// The files on screen. What is browsed stays with each terminal.
pub struct FilesView {
    /// The terminal in front of the panel.
    target: Option<WeakEntity<TerminalView>>,
    watching: Option<Subscription>,
    /// The folder last drawn, whose choice was brought into sight.
    drawn: Option<String>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Where the menu of a right click is open, and whether it fell on a file.
    menu: Option<(Point<Pixels>, bool)>,
    /// The transfers whose next answer holds for those chosen with them.
    for_all: HashSet<(EntityId, u64)>,
    /// Files being dragged over the panel, from the system: where it is, and
    /// what they are.
    incoming: Option<(Bounds<Pixels>, Vec<std::path::PathBuf>)>,
}

impl EventEmitter<FilesEvent> for FilesView {}

impl Focusable for FilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FilesView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            target: None,
            watching: None,
            drawn: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            menu: None,
            for_all: HashSet::new(),
            incoming: None,
        }
    }

    /// Shows the files of another terminal, or of none.
    pub fn follow(&mut self, target: Option<&gpui::Entity<TerminalView>>, cx: &mut Context<Self>) {
        let wanted = target.map(gpui::Entity::downgrade);
        if self.target == wanted {
            return;
        }
        self.watching = target.map(|target| cx.observe(target, |_, _, cx| cx.notify()));
        self.target = wanted;
        self.drawn = None;
        self.menu = None;
        cx.notify();
    }

    /// Does something to the list of files of the terminal, and asks its server
    /// for the folder that wants.
    fn with_files(
        &mut self,
        act: impl FnOnce(&mut FileList) -> Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.target.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        target.update(cx, |view, cx| view.with_files(act, cx));
        cx.notify();
    }

    fn go(&mut self, step: Step, cx: &mut Context<Self>) {
        self.with_files(|list| list.go(step), cx);
    }

    /// Goes where the shell of the terminal says it is, if it says so.
    fn go_to_terminal(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let folder = self
            .target
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .and_then(|target| target.read(cx).folder_button(language).folder);
        if let Some(folder) = folder {
            self.with_files(|list| list.visit(folder), cx);
        }
    }

    fn terminal(&self) -> Option<Entity<TerminalView>> {
        self.target.as_ref().and_then(WeakEntity::upgrade)
    }

    /// Asks for a folder, then fetches the chosen file into it.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.terminal() else {
            return;
        };
        let chosen_ones = target
            .read(cx)
            .files()
            .map(FileList::selection)
            .unwrap_or_default();
        if chosen_ones.is_empty() || chosen_ones.iter().any(|one| one.kind == Kind::Other) {
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        // For the terminal asked about, whatever is in front by then.
        let target = target.downgrade();
        cx.spawn(async move |_, cx| {
            let Some(folders) = file_window::chosen(chosen, cx).await else {
                return;
            };
            let Some(folder) = folders.into_iter().next() else {
                return;
            };
            let _ = target.update(cx, |view, cx| {
                view.with_transfers(
                    |transfers| {
                        // The files together, each folder counted on its own.
                        let (folders, files): (Vec<_>, Vec<_>) = chosen_ones
                            .into_iter()
                            .partition(|one| one.kind == Kind::Folder);
                        let files: Vec<_> = files.into_iter().map(|one| one.path).collect();
                        if !files.is_empty() {
                            transfers.fetch(&files, folder.clone());
                        }
                        for one in folders {
                            transfers.fetch_folder(one.path, folder.clone());
                        }
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    /// Does something to the terminal in front of the panel.
    fn with_terminal(
        &mut self,
        act: impl FnOnce(&mut TerminalView, &mut Context<TerminalView>),
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.terminal() {
            target.update(cx, act);
            cx.notify();
        }
    }

    /// Opens the chosen file to edit it, and writes it back when saved.
    fn edit_chosen(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.terminal() else {
            return;
        };
        let chosen = target
            .read(cx)
            .files()
            .map(FileList::selection)
            .unwrap_or_default();
        if let [one] = &chosen[..]
            && one.kind == Kind::File
        {
            let path = one.path.clone();
            target.update(cx, |view, cx| view.edit_file(path, cx));
        }
    }

    /// Offers the chosen file or folder for removal from the server: it goes
    /// only once the question in the list of transfers is answered.
    fn remove_chosen(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.terminal() else {
            return;
        };
        let (folder, chosen) = {
            let Some(files) = target.read(cx).files() else {
                return;
            };
            (files.folder().map(<[u8]>::to_vec), files.selection())
        };
        let Some(folder) = folder else {
            return;
        };
        // Asked about once for all that is chosen.
        let items: Vec<_> = chosen
            .into_iter()
            .map(|one| (one.name, one.kind == Kind::Folder))
            .collect();
        self.with_transfers(|transfers| transfers.remove_many(&folder, &items), cx);
    }

    /// Asks for the new name of what is chosen, when one thing is.
    fn rename_chosen(&mut self, cx: &mut Context<Self>) {
        let name = self
            .terminal()
            .and_then(|target| target.read(cx).files().and_then(FileList::rename_target));
        if let Some(name) = name {
            cx.emit(FilesEvent::AskName {
                purpose: NameFor::Rename,
                current: String::from_utf8_lossy(&name).into_owned(),
            });
        }
    }

    /// Takes the name the user gave: what it names or the new folder.
    pub fn named(&mut self, purpose: NameFor, given: &str, cx: &mut Context<Self>) {
        let Some(target) = self.terminal() else {
            return;
        };
        let (folder, old) = {
            let Some(files) = target.read(cx).files() else {
                return;
            };
            (files.folder().map(<[u8]>::to_vec), files.rename_target())
        };
        let Some(folder) = folder else {
            return;
        };
        let given = given.trim().as_bytes().to_vec();
        self.with_transfers(
            |transfers| match (purpose, old) {
                (NameFor::NewFolder, _) => transfers.new_folder(&folder, &given),
                (NameFor::Rename, Some(old)) => transfers.rename(&folder, &old, &given),
                (NameFor::Rename, None) => {}
            },
            cx,
        );
    }

    /// Asks for files and folders, then sends them into the folder shown. Where
    /// one window cannot take both, as under Linux, `folders` says which.
    fn send(&mut self, folders: bool, cx: &mut Context<Self>) {
        let Some(target) = self.terminal() else {
            return;
        };
        if !target.read(cx).can_receive_files() {
            return;
        }
        let mixed = cx.can_select_mixed_files_and_dirs();
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: mixed || !folders,
            directories: mixed || folders,
            multiple: true,
            prompt: None,
        });
        let target = target.downgrade();
        cx.spawn(async move |_, cx| {
            let Some(paths) = file_window::chosen(chosen, cx).await else {
                return;
            };
            let _ = target.update(cx, |view, cx| view.send_paths(&paths, cx));
        })
        .detach();
    }

    /// Notes files dragged over the panel, which would be sent where it points.
    fn dragged_over(
        &mut self,
        bounds: Bounds<Pixels>,
        at: Point<Pixels>,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        let receives = self
            .terminal()
            .is_some_and(|target| target.read(cx).can_receive_files());
        let over = (receives && bounds.contains(&at)).then(|| (bounds, paths.paths().to_vec()));
        if over.is_some() != self.incoming.is_some() {
            cx.notify();
        }
        self.incoming = over;
    }

    /// Takes the files dropped at a point of the window: they are sent into the
    /// folder shown when it is over the panel.
    fn drop_at(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((bounds, paths)) = self.incoming.take() else {
            return;
        };
        if !bounds.contains(&at) {
            return;
        }
        self.menu = None;
        if let Some(target) = self.terminal() {
            target.update(cx, |view, cx| view.send_paths(&paths, cx));
        }
        cx.notify();
    }

    /// Carries out an entry of a menu or a button.
    fn perform(&mut self, action: FileAction, cx: &mut Context<Self>) {
        self.menu = None;
        match action {
            FileAction::Open => self.go(Step::Open, cx),
            FileAction::Edit => self.edit_chosen(cx),
            FileAction::Fetch => self.fetch(cx),
            FileAction::Send => self.send(false, cx),
            FileAction::SendFolder => self.send(true, cx),
            FileAction::Copy => self.with_terminal(|view, cx| view.copy_chosen(cx), cx),
            FileAction::Paste => self.with_terminal(|view, cx| view.paste_here(cx), cx),
            FileAction::Remove => self.remove_chosen(cx),
            FileAction::Rename => self.rename_chosen(cx),
            FileAction::NewFolder => cx.emit(FilesEvent::AskName {
                purpose: NameFor::NewFolder,
                current: String::new(),
            }),
            FileAction::Refresh => self.go(Step::Refresh, cx),
        }
        cx.notify();
    }

    /// Does something to the transfers of the terminal.
    fn with_transfers(&mut self, act: impl FnOnce(&mut Transfers), cx: &mut Context<Self>) {
        if let Some(target) = self.terminal() {
            target.update(cx, |view, cx| view.with_transfers(act, cx));
            cx.notify();
        }
    }

    /// Asks the server of the terminal for its files.
    fn browse(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.target.as_ref().and_then(WeakEntity::upgrade) {
            target.update(cx, |view, cx| view.browse_files(cx));
            cx.notify();
        }
    }

    /// Brings the chosen file into sight.
    fn reveal(&self, cx: &App) {
        let chosen = self
            .target
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .and_then(|target| target.read(cx).files().and_then(FileList::selected));
        if let Some(rank) = chosen {
            self.scroll.scroll_to_item(rank, ScrollStrategy::Top);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        match keystroke.key.as_str() {
            // As the Finder does: command and delete.
            "backspace" if keystroke.modifiers.platform => self.remove_chosen(cx),
            // Left to the shortcuts of the window.
            _ if command => return,
            "delete" => self.remove_chosen(cx),
            "f2" => self.rename_chosen(cx),
            // The shift key chooses a run, as in a list of files anywhere.
            "up" | "down" if keystroke.modifiers.shift => {
                let by = if keystroke.key == "up" { -1 } else { 1 };
                self.with_files(
                    |list| {
                        list.extend_by(by);
                        None
                    },
                    cx,
                );
            }
            "up" => self.with_files(
                |list| {
                    list.previous();
                    None
                },
                cx,
            ),
            "down" => self.with_files(
                |list| {
                    list.next();
                    None
                },
                cx,
            ),
            "enter" => self.go(Step::Open, cx),
            "backspace" => self.go(Step::Up, cx),
            "escape" if self.menu.is_some() => {
                self.menu = None;
                cx.notify();
            }
            "escape" => cx.emit(FilesEvent::Leave),
            _ => {}
        }
        self.reveal(cx);
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
    }

    /// The lines of the files in `range`.
    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let Some(target) = self.target.as_ref().and_then(WeakEntity::upgrade) else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let (folder, rows) = {
            let Some(list) = target.read(cx).files() else {
                return Vec::new();
            };
            let rows: Vec<_> = range
                .filter_map(|rank| Some((rank, list.row(rank, language, now)?)))
                .collect();
            (list.path().unwrap_or_default(), rows)
        };
        let hover = appearance::colour(theme.selection);
        rows.into_iter()
            .map(|(rank, row)| {
                let drawing = match row.kind {
                    Kind::Folder => Icon::Folder,
                    Kind::File => Icon::File,
                    Kind::Link => Icon::FileLink,
                    Kind::Other => Icon::Info,
                };
                let colour = if row.kind == Kind::Folder {
                    theme.accent()
                } else {
                    theme.muted()
                };
                let said = format!("{} · {}", row.name, row.detail);
                // Another file at the same place is another line: what it says
                // when pointed at is read anew.
                let id = SharedString::from(format!("file {folder}/{}", row.name));
                div()
                    .id((id, rank))
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .h(px(ROW))
                    .px_2()
                    .rounded_md()
                    .map(|line| {
                        if row.chosen {
                            line.bg(hover)
                        } else {
                            line.hover(|style| style.bg(appearance::colour(theme.chrome)))
                        }
                    })
                    .child(icons::icon(drawing, 14.0, colour))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(row.name)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(appearance::colour(theme.muted()))
                            .child(SharedString::from(row.size)),
                    )
                    // A tooltip would lie over the menu.
                    .when(self.menu.is_none(), |line| line.tooltip(icons::tip(said)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            // On what is chosen, the menu is for all of it.
                            view.with_files(
                                |list| {
                                    if !list.is_chosen(rank) {
                                        list.choose(rank);
                                    }
                                    None
                                },
                                cx,
                            );
                            window.focus(&view.focus, cx);
                            view.menu = Some((event.position, true));
                            // The list underneath opens no other.
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                        let modifiers = event.modifiers();
                        view.with_files(
                            |list| {
                                if modifiers.platform || modifiers.control {
                                    // Added to what is chosen, or taken off.
                                    list.toggle(rank);
                                    return None;
                                }
                                if modifiers.shift {
                                    list.extend_to(rank);
                                    return None;
                                }
                                list.choose(rank);
                                (event.click_count() == 2)
                                    .then(|| list.go(Step::Open))
                                    .flatten()
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// What the panel says when it lists nothing, with the button asking for the
    /// files when that may be done.
    fn waiting(
        standing: Standing,
        server: Option<String>,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = match standing {
            Standing::NoServer => Some(Text::FilesNoServer),
            Standing::Waiting => Some(Text::FilesWaiting),
            Standing::Over => Some(Text::FilesOver),
            Standing::Offered | Standing::Browsing => None,
        };
        let browse = (standing == Standing::Offered).then(|| {
            let hover = appearance::colour(theme.selection);
            div()
                .id("browse-files")
                .px_3()
                .py_1()
                .rounded_full()
                .border_1()
                .border_color(appearance::colour(theme.accent()))
                .hover(|style| style.bg(hover))
                .child(language.text(Text::FilesBrowse))
                .on_click(cx.listener(|view, _, _, cx| view.browse(cx)))
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .gap_2()
            .px_4()
            .pt_6()
            .children(server.map(|server| {
                div()
                    .max_w_full()
                    .truncate()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(server))
            }))
            .children(words.map(|words| {
                div()
                    .text_center()
                    .text_color(appearance::colour(theme.muted()))
                    .child(language.text(words))
            }))
            .children(browse)
            .into_any_element()
    }

    /// The buttons moving files between this disk and the folder shown.
    fn actions(
        fetchable: bool,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let button = |id: &'static str, text, enabled: bool| {
            let hover = appearance::colour(theme.selection);
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded_md()
                .border_1()
                .border_color(appearance::colour(theme.border()))
                .map(|button| {
                    if enabled {
                        button.hover(|style| style.bg(hover))
                    } else {
                        button.opacity(0.4)
                    }
                })
                .child(language.text(text))
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_2()
            .py_1()
            .child(
                button("files-fetch", Text::FilesFetch, fetchable)
                    .on_click(cx.listener(|view, _, _, cx| view.perform(FileAction::Fetch, cx))),
            )
            .child(
                button("files-send", Text::FilesSend, true)
                    .on_click(cx.listener(|view, _, _, cx| view.perform(FileAction::Send, cx))),
            )
            .when(!cx.can_select_mixed_files_and_dirs(), |bar| {
                bar.child(
                    button("files-send-folder", Text::FilesSendFolder, true).on_click(
                        cx.listener(|view, _, _, cx| view.perform(FileAction::SendFolder, cx)),
                    ),
                )
            })
            .into_any_element()
    }

    /// The menu of a right click, kept inside the window.
    fn draw_menu(
        &self,
        position: Point<Pixels>,
        on_file: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let language = cx.global::<Preferences>().language;
        let target = self.terminal()?;
        let can_paste = target.read(cx).can_paste();
        let mut entries = target.read(cx).files()?.menu(on_file, can_paste, language);
        if !cx.can_select_mixed_files_and_dirs() {
            entries = folders_apart(entries, language);
        }
        let hover = appearance::colour(theme.selection);
        let entries = entries.into_iter().enumerate().map(|(rank, entry)| {
            let action = entry.action;
            div()
                .id(("file-menu", rank))
                .px_3()
                .py_1()
                .hover(|style| style.bg(hover))
                .child(SharedString::from(entry.label))
                .on_click(cx.listener(move |view, _, _, cx| view.perform(action, cx)))
        });
        let list = div()
            .flex()
            .flex_col()
            .min_w(px(180.0))
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(appearance::colour(theme.border()))
            .bg(appearance::colour(theme.background))
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                view.menu = None;
                cx.notify();
            }))
            .children(entries);
        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.0))
                    .child(list),
            )
            .into_any_element(),
        )
    }

    /// One transfer: what it is, where it stands, and what may be said to it.
    fn transfer(
        &self,
        terminal: EntityId,
        row: TransferRow,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let muted = appearance::colour(theme.muted());
        let said = if row.problem {
            appearance::colour(theme.ansi[1])
        } else {
            muted
        };
        let drawing = match (row.removes, row.copies, row.sends) {
            (true, ..) => Icon::Remove,
            (false, true, _) => Icon::Copy,
            (false, false, true) => Icon::Up,
            (false, false, false) => Icon::Fetch,
        };
        let stop = row.can_stop.then(|| {
            side_view::button(
                ("transfer-stop", id as usize),
                Icon::Close,
                language.text(Text::TransferStop).to_owned(),
                false,
                theme,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(target) = view.terminal() {
                    target.update(cx, |view, cx| view.stop_transfer(id, cx));
                    cx.notify();
                }
            }))
        });
        let retry = row.can_retry.then(|| {
            side_view::button(
                ("transfer-retry", id as usize),
                Icon::Refresh,
                language.text(Text::TransferRetry).to_owned(),
                false,
                theme,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.with_transfers(|transfers| transfers.retry(id), cx);
            }))
        });
        let bar = row.fraction.map(|fraction| {
            div()
                .h(px(3.0))
                .w_full()
                .rounded_full()
                .bg(appearance::colour(theme.chrome))
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(appearance::colour(theme.accent())),
                )
        });
        let explained = row.explained.into_iter().map(|line| {
            div()
                .text_size(px(11.0))
                .text_color(muted)
                .child(SharedString::from(line))
        });
        let for_all = (!row.choices.is_empty() && row.grouped).then(|| {
            let chosen = self.for_all.contains(&(terminal, id));
            div()
                .id(("transfer-all", id as usize))
                .flex()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .flex_none()
                        .size(px(12.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(appearance::colour(theme.accent()))
                        .when(chosen, |tick| tick.bg(appearance::colour(theme.accent()))),
                )
                .child(language.text(Text::TransferForAll))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if !view.for_all.remove(&(terminal, id)) {
                        view.for_all.insert((terminal, id));
                    }
                    cx.notify();
                }))
        });
        let choices: Vec<_> = row
            .choices
            .into_iter()
            .enumerate()
            .map(|(rank, offered)| {
                let choice = offered.choice;
                let hover = appearance::colour(theme.selection);
                div()
                    .id(SharedString::from(format!("transfer-choice {id} {rank}")))
                    .max_w_full()
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(appearance::colour(if choice == Choice::Delete {
                        theme.ansi[1]
                    } else {
                        theme.accent()
                    }))
                    .when(choice == Choice::Delete, |button| {
                        button.text_color(appearance::colour(theme.ansi[1]))
                    })
                    .hover(|style| style.bg(hover))
                    .child(SharedString::from(offered.label))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let all = view.for_all.remove(&(terminal, id));
                        view.with_transfers(|transfers| transfers.answer(id, choice, all), cx);
                    }))
            })
            .collect();
        div()
            .id(("transfer", id as usize))
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_1()
            .child(
                div()
                    .id(("transfer-name", id as usize))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icons::icon(drawing, 14.0, theme.muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(row.name)),
                    )
                    .children(retry)
                    .children(stop)
                    .tooltip(icons::tip(row.route)),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(said)
                    .child(SharedString::from(row.said)),
            )
            .children(bar)
            .children(explained)
            .children(for_all)
            .when(!choices.is_empty(), |line| {
                line.child(div().flex().flex_wrap().gap_1().children(choices))
            })
            .into_any_element()
    }

    /// The transfers of the terminal, under its files.
    fn transfers(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let target = self.terminal()?;
        let (rows, ended) = {
            let transfers = target.read(cx).transfers();
            let rows: Vec<_> = (0..transfers.len())
                .filter_map(|rank| transfers.row(rank, language))
                .collect();
            (rows, transfers.has_ended())
        };
        if rows.is_empty() {
            return None;
        }
        let terminal = target.entity_id();
        let clear = ended.then(|| {
            let hover = appearance::colour(theme.selection);
            div()
                .id("transfers-clear")
                .px_2()
                .rounded_md()
                .text_size(px(11.0))
                .hover(|style| style.bg(hover))
                .child(language.text(Text::TransfersClear))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.with_transfers(Transfers::clear, cx);
                }))
        });
        let rows: Vec<_> = rows
            .into_iter()
            .map(|row| self.transfer(terminal, row, language, theme, cx))
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .max_h(relative(TRANSFERS))
                .border_t_1()
                .border_color(appearance::colour(theme.border()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(language.text(Text::TransfersTitle)),
                        )
                        .children(clear),
                )
                .child(
                    div()
                        .id("transfers")
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    /// The server and the folder shown, with the buttons leaving it.
    fn place(
        server: String,
        path: Option<String>,
        has_above: bool,
        (terminal, account): (TerminalButton, Option<AccountLine>),
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let up = side_view::button(
            "files-up",
            Icon::Up,
            language.text(Text::FilesUp).to_owned(),
            false,
            theme,
        )
        .when(!has_above, |button| button.opacity(0.4))
        .on_click(cx.listener(|view, _, _, cx| {
            view.go(Step::Up, cx);
            view.reveal(cx);
        }));
        let home = side_view::button(
            "files-home",
            Icon::Home,
            language.text(Text::FilesHome).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|view, _, _, cx| view.go(Step::Home, cx)));
        let terminal =
            side_view::button("files-terminal", Icon::Terminal, terminal.tip, false, theme)
                .when(terminal.folder.is_none(), |button| button.opacity(0.4))
                .on_click(cx.listener(|view, _, _, cx| view.go_to_terminal(cx)));
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap_1()
            .px_2()
            .py_1p5()
            .border_b_1()
            .border_color(appearance::colour(theme.border()))
            .child(up)
            .child(home)
            .child(terminal)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .pl_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(appearance::colour(theme.muted()))
                            .child(SharedString::from(server)),
                    )
                    .children(account.map(|line| {
                        // Another account than the files have is worth a look.
                        let colour = if line.differs {
                            theme.ansi[3]
                        } else {
                            theme.muted()
                        };
                        div()
                            .id("files-account")
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(appearance::colour(colour))
                            .child(SharedString::from(line.text))
                            .tooltip(icons::tip(line.tip))
                    }))
                    // Whole, on as many lines as it takes.
                    .children(path.map(|path| div().child(SharedString::from(path)))),
            )
            .into_any_element()
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let target = self.target.as_ref().and_then(WeakEntity::upgrade);
        let (stands, server, browsed) = {
            let view = target.as_ref().map(|target| target.read(cx));
            let files = view.and_then(TerminalView::files);
            let stands = standing(view.map(TerminalView::files_pane), files.is_some());
            let server = view
                .filter(|_| stands != Standing::NoServer)
                .map(|view| view.name().to_owned());
            let shown = view.filter(|_| stands == Standing::Browsing);
            let browsed = shown.zip(files).map(|(view, list)| {
                (
                    list.path(),
                    list.has_above(),
                    view.folder_button(language),
                    view.account_line(language),
                    list.fetchable().is_some(),
                    list.notices(language),
                    list.len(),
                )
            });
            (stands, server, browsed)
        };
        let path = browsed.as_ref().and_then(|(path, ..)| path.clone());
        if self.drawn != path {
            self.drawn = path;
            self.reveal(cx);
        }

        let refresh = side_view::button(
            "files-refresh",
            Icon::Refresh,
            language.text(Text::FilesRefresh).to_owned(),
            false,
            theme,
        )
        .when(browsed.is_none(), |button| button.opacity(0.4))
        .on_click(cx.listener(|view, _, _, cx| view.go(Step::Refresh, cx)));
        let close = side_view::button(
            "close-files",
            Icon::Close,
            language.text(Text::Close).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(FilesEvent::Closed)));

        let body = match browsed {
            Some((path, has_above, terminal, account, fetchable, notices, count)) => {
                let notices = notices.into_iter().map(|notice| {
                    let colour = if notice.problem {
                        theme.ansi[1]
                    } else {
                        theme.muted()
                    };
                    div()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .text_color(appearance::colour(colour))
                        .child(SharedString::from(notice.text))
                });
                let server = server.unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(Self::place(
                        server,
                        path,
                        has_above,
                        (terminal, account),
                        language,
                        theme,
                        cx,
                    ))
                    .child(Self::actions(fetchable, language, theme, cx))
                    .children(notices)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            // Away from the files: what concerns the folder.
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                                    window.focus(&view.focus, cx);
                                    view.menu = Some((event.position, false));
                                    cx.notify();
                                }),
                            )
                            .child(
                                uniform_list("file-rows", count, cx.processor(Self::rows))
                                    .flex_1()
                                    .p_1()
                                    .track_scroll(&self.scroll),
                            ),
                    )
                    .into_any_element()
            }
            None => Self::waiting(stands, server, language, theme, cx),
        };

        let transfers = self.transfers(language, theme, cx);
        let menu = self
            .menu
            .and_then(|(position, on_file)| self.draw_menu(position, on_file, theme, cx));

        // A drag over, from the system, which ended without a drop is forgotten.
        if !cx.has_active_drag() {
            self.incoming = None;
        }
        let incoming = self.incoming.is_some();
        let drop_colour = appearance::colour(theme.accent());
        let drop_fill = appearance::colour(theme.selection);
        // Where a drop is heard: the toolkit tells hover only after the mouse,
        // which a drag from another application never moves.
        let this = cx.entity();
        let hearing = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let this = this.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && cx.has_active_drag() {
                        this.update(cx, |view, cx| view.drop_at(event.position, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0();

        side_view::frame(theme)
            .track_focus(&self.focus)
            // Files dragged over are sent, once dropped, into the folder shown.
            // The shortcuts of copying and pasting, here, are those of the files.
            .on_action(cx.listener(|view, _: &crate::actions::Copy, _, cx| {
                view.perform(FileAction::Copy, cx);
            }))
            .on_action(cx.listener(|view, _: &crate::actions::Paste, _, cx| {
                view.perform(FileAction::Paste, cx);
            }))
            .on_action(cx.listener(|view, _: &crate::actions::SelectAll, _, cx| {
                view.with_files(
                    |list| {
                        list.select_all();
                        None
                    },
                    cx,
                );
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |view, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let paths = event.drag(cx).clone();
                    view.dragged_over(event.bounds, event.event.position, &paths, cx);
                },
            ))
            .when(incoming, |frame| {
                frame.bg(drop_fill).border_2().border_color(drop_colour)
            })
            .child(hearing)
            .key_context("Files")
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            // Here, the shortcut closing a pane closes the panel.
            .on_action(cx.listener(|_, _: &ClosePane, _, cx| cx.emit(FilesEvent::Closed)))
            .child(side_view::header(
                language.text(Text::FilesTitle),
                [refresh, close],
                theme,
            ))
            .child(body)
            .children(transfers)
            .children(menu)
            .child(side_view::keys(language.text(Text::FilesKeys), theme))
    }
}
