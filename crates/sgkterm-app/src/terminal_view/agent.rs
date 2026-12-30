// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a shared pane shows of agents: the mark of the share, their requests
//! and the buttons that answer them, which only a click reaches.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{AnyElement, ClipboardItem, Context, Div, SharedString, Window, div, prelude::*, px};
use sgkterm_core::{
    agent::{
        check::{Risk, risk},
        diff::{Change, changes},
        proposals::{Proposal, State, What},
    },
    i18n::{Language, Text},
    mcp::MAX_BYTES,
    origin::Origin,
    sftp::{Expect, Way},
    shell_marks::Unfollowed,
    sync::Typed,
    terminal::Readiness,
    theme::Theme,
    transfers::{News, local_name},
};

use super::{TerminalView, TerminalViewEvent, unfollowed_text};
use crate::{
    agents, appearance, editing,
    preferences::{self, Preferences},
    ui::{self, Look},
};

/// Past this, a command is read at the prompt before being run.
const LONG: usize = 1200;
/// Lines kept around a change.
const AROUND: usize = 2;

/// The files handled for agents in this pane.
#[derive(Default)]
pub struct AgentFiles {
    /// The fetch under way.
    fetch: Option<Fetch>,
    /// The former content of the file a request would change.
    former: Option<Former>,
    /// The writing under way: its transfer and what to do if it fails.
    write: Option<Writing>,
}

struct Fetch {
    transfer: u64,
    request: u64,
    folder: PathBuf,
    local: PathBuf,
}

struct Former {
    request: u64,
    content: String,
    expect: Option<Expect>,
}

struct Writing {
    transfer: u64,
    folder: PathBuf,
    path: String,
    local: PathBuf,
    /// Whether it is already the copy sent aside for `sudo`.
    aside: bool,
}

/// The folder and name of a path of a server.
fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((folder, name)) => (folder, name),
        None => (".", path),
    }
}

/// A text small enough, from a file.
fn small_text(file: &Path) -> Option<String> {
    let mut content = String::new();
    fs::File::open(file)
        .ok()?
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut content)
        .ok()?;
    (content.len() <= MAX_BYTES).then_some(content)
}

/// A path as a shell takes it whatever it holds.
fn quoted(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Keeps what a file held before an agent's change, for its owner only.
fn keep_former(name: &str, content: &str) -> Option<PathBuf> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};

    let folder = preferences::folder()?.join("mcp/backups");
    fs::create_dir_all(&folder).ok()?;
    let file = folder.join(format!("{}-{name}", now()));
    let mut written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .ok()?;
    written.write_all(content.as_bytes()).ok()?;
    Some(file)
}

fn warning(language: Language, found: Risk) -> &'static str {
    language.text(match found {
        Risk::Deletes => Text::RiskDeletes,
        Risk::Disk => Text::RiskDisk,
        Risk::Stops => Text::RiskStops,
        Risk::RunsDownload => Text::RiskRunsDownload,
        Risk::Rights => Text::RiskRights,
        Risk::Data => Text::RiskData,
        Risk::Network => Text::RiskNetwork,
    })
}

impl TerminalView {
    /// Puts a command of an agent at the prompt of this pane alone, and runs it
    /// when `run`.
    pub(crate) fn agent_type(&mut self, command: &str, run: bool, cx: &mut Context<Self>) {
        self.deliver(&Typed::Paste(command.to_owned()), cx);
        if run {
            self.send_input(b"\r".to_vec(), cx);
        }
    }

    /// Whether a command, or a program filling the screen, runs there.
    pub(crate) fn agent_runs(&self) -> bool {
        self.terminal.full_screen() || self.terminal.readiness() == Readiness::Busy
    }

    /// Ctrl+C, as typed.
    pub(crate) fn agent_interrupt(&mut self, cx: &mut Context<Self>) {
        self.send_input(vec![3], cx);
    }

    /// Says in the tab that a request waits here.
    pub(crate) fn signal_request(&mut self, cx: &mut Context<Self>) {
        if self.unseen.output() {
            cx.emit(TerminalViewEvent::Unseen);
        }
    }

    pub(crate) fn forget_agent_files(&mut self) {
        if let Some(fetch) = self.agent_files.fetch.take() {
            editing::end(&fetch.folder, false);
        }
        self.agent_files.former = None;
    }

    /// Reads a file the user let be read or changed.
    fn agent_read(&mut self, request: u64, path: &str, cx: &mut Context<Self>) {
        if !agents::answerable(request, cx) {
            return;
        }
        if self.origin == Origin::Local {
            // A terminal of this computer: the file is here.
            let content = small_text(Path::new(path));
            self.agent_got(request, content, None, cx);
            return;
        }
        let Ok(folder) = editing::new_folder() else {
            self.agent_got(request, None, None, cx);
            return;
        };
        let remote = path.as_bytes().to_vec();
        let local = folder.join(local_name(split(path).1.as_bytes()));
        let transfer = self.transfers.edit_fetch(remote, folder.clone());
        self.agent_files.fetch = Some(Fetch {
            transfer,
            request,
            folder,
            local,
        });
        self.carry_transfers();
        cx.notify();
    }

    fn agent_got(
        &mut self,
        request: u64,
        content: Option<String>,
        expect: Option<Expect>,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let Some(proposal) = agents::request(request, cx) else {
            return;
        };
        let Some(content) = content else {
            self.note(language.text(Text::FileUnavailable), cx);
            agents::settle(request, State::Refused, cx);
            return;
        };
        match proposal.what {
            What::Read { .. } => agents::give_read(request, content, cx),
            _ => {
                self.agent_files.former = Some(Former {
                    request,
                    content,
                    expect,
                });
                cx.notify();
            }
        }
    }

    /// Takes what a transfer says when it is one made for an agent.
    pub(super) fn agent_told(&mut self, id: u64, news: &News, cx: &mut Context<Self>) {
        let News::Ended(ended) = news else {
            return;
        };
        if self
            .agent_files
            .fetch
            .as_ref()
            .is_some_and(|fetch| fetch.transfer == id)
            && let Some(fetch) = self.agent_files.fetch.take()
        {
            let (content, expect) = match ended {
                Ok(arrived) => (
                    small_text(&fetch.local),
                    editing::stamp(&fetch.local).map(|stamp| Expect {
                        size: Some(stamp.size),
                        modified: arrived.modified,
                    }),
                ),
                Err(_) => (None, None),
            };
            editing::end(&fetch.folder, false);
            self.agent_got(fetch.request, content, expect, cx);
        }
        if self
            .agent_files
            .write
            .as_ref()
            .is_some_and(|write| write.transfer == id)
            && let Some(write) = self.agent_files.write.take()
        {
            let number = self.agent_number;
            if ended.is_err() && !write.aside {
                self.agent_write_aside(write, cx);
                return;
            }
            editing::end(&write.folder, false);
            if ended.is_ok()
                && write.aside
                && let Some(pane) = number
            {
                // The rights are the user's to use, by a command they approve.
                let aside = format!("\"$HOME\"/{}", quoted(split_name(&write.local)));
                let path = quoted(&write.path);
                let command =
                    format!("sudo cp -p {path} {path}.bak && sudo cp {aside} {path} && rm {aside}");
                let language = cx.global::<Preferences>().language;
                self.note(language.text(Text::FileNotWritten), cx);
                agents::propose(
                    What::Commands {
                        pane,
                        commands: vec![command],
                    },
                    write.path,
                    cx,
                );
            }
        }
    }

    /// Sends the new content beside the account, for `sudo` to put in place.
    fn agent_write_aside(&mut self, write: Writing, cx: &mut Context<Self>) {
        let name = format!("sgkterm-{}-{}", now(), split(&write.path).1);
        let aside = write.folder.join(&name);
        if fs::rename(&write.local, &aside).is_err() {
            editing::end(&write.folder, false);
            return;
        }
        let transfer =
            self.transfers
                .edit_send(aside.clone(), b".", name.as_bytes(), Way::Rename, None);
        self.agent_files.write = Some(Writing {
            transfer,
            local: aside,
            aside: true,
            ..write
        });
        self.carry_transfers();
        cx.notify();
    }

    /// Writes the content the user approved, the former one kept.
    fn agent_write(&mut self, request: u64, path: &str, content: &str, cx: &mut Context<Self>) {
        if !agents::answerable(request, cx) {
            return;
        }
        let language = cx.global::<Preferences>().language;
        let Some(former) = self
            .agent_files
            .former
            .take()
            .filter(|former| former.request == request)
        else {
            return;
        };
        let (directory, name) = split(path);
        let kept = keep_former(name, &former.content);
        if self.origin == Origin::Local {
            // The file must still be the one whose difference was shown.
            let unchanged = small_text(Path::new(path)).as_deref() == Some(&former.content);
            let written = kept.is_some() && unchanged && fs::write(path, content).is_ok();
            agents::settle(
                request,
                if written {
                    State::Accepted
                } else {
                    State::Refused
                },
                cx,
            );
            return;
        }
        let folder = editing::new_folder().ok();
        let local = folder
            .as_ref()
            .map(|folder| folder.join(local_name(name.as_bytes())));
        let (Some(folder), Some(local), Some(kept)) = (folder, local, kept) else {
            self.note(language.text(Text::FileUnavailable), cx);
            return;
        };
        if fs::write(&local, content).is_err() {
            editing::end(&folder, false);
            return;
        }
        self.note(&format!("{path} → {}", kept.display()), cx);
        let transfer = self.transfers.edit_send(
            local.clone(),
            directory.as_bytes(),
            name.as_bytes(),
            Way::InPlace,
            former.expect,
        );
        self.agent_files.write = Some(Writing {
            transfer,
            folder,
            path: path.to_owned(),
            local,
            aside: false,
        });
        self.carry_transfers();
        agents::settle(request, State::Accepted, cx);
    }

    /// The mark of a shared pane, and the request waiting on it.
    pub(super) fn agent_lines(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(number) = self.agent_number else {
            return Vec::new();
        };
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let (background, text) = theme.banner();
        let unfollowed = self.terminal.readiness() == Readiness::Unfollowed;
        let mut said = language.shared_as(number);
        if unfollowed {
            said = format!("{said} — {}", language.text(Text::WithoutTracking));
        }
        let outlined = |id: &'static str, label: Text| {
            div()
                .id(id)
                .flex_none()
                .px_2()
                .rounded_sm()
                .border_1()
                .border_color(appearance::colour(text))
                .child(SharedString::from(language.text(label)))
        };
        let mark = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .bg(appearance::colour(background))
            .text_color(appearance::colour(text))
            .text_size(px(11.0))
            .occlude()
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .child(div().flex_1().min_w_0().child(SharedString::from(said)))
            .when(unfollowed && self.origin != Origin::Local, |mark| {
                mark.child(outlined("agent-tracking", Text::SettingsMenu).on_click(
                    cx.listener(|_, _, _, cx| cx.emit(TerminalViewEvent::CommandSettings)),
                ))
            })
            .child(
                outlined("agent-stop", Text::StopSharing).on_click(cx.listener(|_, _, _, cx| {
                    let view = cx.entity();
                    cx.defer(move |cx| agents::unshare(&view, cx));
                })),
            );
        let mut lines = Vec::new();
        if !agents::shares_tab(number, cx) {
            lines.push(mark.into_any_element());
        }
        // What is asked of several panes is drawn once, across the window.
        if let Some(proposal) = agents::pending(number, cx)
            && proposal.what.panes().len() == 1
        {
            lines.push(self.agent_request(number, &proposal, theme, cx));
        }
        lines
    }

    pub(crate) fn agent_unfollowed(&self) -> bool {
        self.terminal.readiness() == Readiness::Unfollowed
    }

    /// The number of the pane in its corner, where several panes of a tab are
    /// shared and a mark on each would repeat the same.
    pub(super) fn agent_badge(&self, window: &Window, cx: &gpui::App) -> Option<AnyElement> {
        let number = self.agent_number?;
        if !agents::shares_tab(number, cx) {
            return None;
        }
        let theme = appearance::interface(window.appearance(), cx);
        let (background, text) = theme.banner();
        let badge = div()
            .absolute()
            .right_0()
            .bottom_0()
            .px_1()
            .rounded_sm()
            .bg(appearance::colour(background))
            .text_color(appearance::colour(text))
            .text_size(px(11.0))
            .child(SharedString::from(if self.agent_unfollowed() {
                let without = cx
                    .global::<Preferences>()
                    .language
                    .text(Text::WithoutTracking);
                format!("{number} — {without}")
            } else {
                number.to_string()
            }));
        Some(badge.into_any_element())
    }

    /// The request waiting on this pane among several, for the window to draw.
    pub(crate) fn agent_wide(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let number = self.agent_number?;
        let proposal = agents::pending(number, cx)?;
        let theme = appearance::interface(window.appearance(), cx);
        (proposal.what.panes().len() > 1).then(|| self.agent_request(number, &proposal, theme, cx))
    }

    fn agent_request(
        &self,
        number: u32,
        proposal: &Proposal,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = cx.global::<Preferences>().language;
        let id = proposal.id;
        let card = div()
            .id("agent-request")
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .max_h(px(360.0))
            .overflow_y_scroll()
            .p_2()
            .border_t_1()
            .border_color(appearance::colour(theme.border()))
            .bg(appearance::colour(theme.background))
            .text_color(appearance::colour(theme.foreground))
            .text_size(px(12.0))
            .occlude()
            // A click answers and leaves the keyboard where it is.
            .on_any_mouse_down(|_, window, _| window.prevent_default());
        let button = |name: &'static str, label: Text| {
            ui::button(name, language.text(label), Look::Plain, false, theme)
        };
        let refuse = button("agent-refuse", Text::RefuseRequest).on_click(cx.listener(
            move |_, _, _, cx| {
                cx.defer(move |cx| agents::settle(id, State::Refused, cx));
            },
        ));
        let said = |text: String| div().child(SharedString::from(text));
        let danger = appearance::colour(theme.ansi[1]);
        let buttons = div().flex().flex_wrap().gap_2();
        // Offered where the clicks are: beside the answers, while a pane asked
        // is followed and not yet trusted.
        let trustable = proposal.what.panes().iter().any(|&pane| {
            let followed = if pane == number {
                !self.agent_unfollowed()
            } else {
                agents::view_of(pane, cx).is_some_and(|view| !view.read(cx).agent_unfollowed())
            };
            followed && !agents::trusts(pane, cx)
        });
        // What is asked here, and no other pane.
        let asked = proposal.what.panes().to_vec();
        let trust =
            trustable.then(|| {
                button("agent-trust", Text::RunUnasked).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(TerminalViewEvent::AgentTrust(asked.clone()))
                }))
            });
        match &proposal.what {
            What::Commands { .. } | What::Group { .. } => {
                let Some(command) = proposal.next_command() else {
                    return card.into_any_element();
                };
                let command = command.to_owned();
                let mut card = card.child(said(language.agent_proposes(&proposal.reason)));
                if let What::Commands { commands, .. } = &proposal.what
                    && commands.len() > 1
                {
                    card = card.child(said(language.plan_step(proposal.done + 1, commands.len())));
                }
                let group = matches!(proposal.what, What::Group { .. });
                if let What::Group { panes, .. } = &proposal.what {
                    let names: Vec<_> = panes
                        .iter()
                        .filter_map(|&pane| {
                            let name = if pane == number {
                                self.name().to_owned()
                            } else {
                                agents::view_of(pane, cx)?.read(cx).name().to_owned()
                            };
                            Some(format!("{pane} ({name})"))
                        })
                        .collect();
                    card = card.child(said(language.for_panes(&names.join(", "))));
                }
                card = card.child(
                    div()
                        .font_family(appearance::font_family(cx))
                        .child(SharedString::from(command.clone())),
                );
                let found = risk(&command);
                if let Some(found) = found {
                    card = card.child(said(warning(language, found).to_owned()).text_color(danger));
                }
                let others = match &proposal.what {
                    What::Group { panes, .. } => panes.clone(),
                    _ => vec![number],
                };
                let possible = |run: bool| {
                    others.iter().all(|&pane| {
                        if pane == number {
                            agents::can_type(pane, self, run, cx)
                        } else {
                            agents::view_of(pane, cx)
                                .is_some_and(|view| agents::can_type(pane, view.read(cx), run, cx))
                        }
                    })
                };
                // The first pane asked whose commands are not followed: none can
                // then be run from here.
                let mute = others.iter().find_map(|&pane| {
                    if pane == number {
                        self.agent_unfollowed().then(|| self.why_unfollowed(cx))
                    } else {
                        let view = agents::view_of(pane, cx)?;
                        let view = view.read(cx);
                        view.agent_unfollowed().then(|| view.why_unfollowed(cx))
                    }
                });
                let unfollowed = mute.is_some();
                let why = mute.flatten();
                let long = command.len() > LONG;
                // A reason already said says it all.
                let note = if unfollowed {
                    why.is_none().then_some(Text::ProposalUnfollowed)
                } else if long {
                    Some(Text::ProposalLong)
                } else if !possible(true) {
                    Some(Text::PromptNotReady)
                } else {
                    None
                };
                // The reason first, and what to do about it.
                if let Some(why) = why {
                    card = card.child(said(language.text(unfollowed_text(why)).to_owned()));
                    if why == Unfollowed::NotAsked {
                        card = card.child(said(language.text(Text::ProposalFollow).to_owned()));
                    }
                }
                if let Some(note) = note {
                    card = card.child(said(language.text(note).to_owned()));
                }
                let armed = agents::is_armed(id, cx);
                let second = group && found.is_some();
                let dim =
                    |button: gpui::Stateful<Div>, on: bool| button.when(!on, |b| b.opacity(0.4));
                let copied = command.clone();
                let mut buttons = buttons;
                // What runs is in the way: one click stops it, then the command
                // may be run.
                let running = others.iter().any(|&pane| {
                    if pane == number {
                        self.agent_runs()
                    } else {
                        agents::view_of(pane, cx).is_some_and(|view| view.read(cx).agent_runs())
                    }
                });
                if running {
                    buttons = buttons.child(
                        button("agent-interrupt", Text::SendInterrupt).on_click(cx.listener(
                            move |_, _, _, cx| cx.defer(move |cx| agents::interrupt(id, cx)),
                        )),
                    );
                }
                if !unfollowed {
                    let insert = possible(false);
                    let execute = !long && possible(true);
                    let label = if armed {
                        Text::ConfirmExecute
                    } else {
                        Text::Execute
                    };
                    buttons =
                        buttons
                            .child(dim(button("agent-insert", Text::Insert), insert).on_click(
                                cx.listener(move |_, _, _, cx| {
                                    cx.defer(move |cx| agents::answer_commands(id, false, cx));
                                }),
                            ))
                            .child(dim(button("agent-execute", label), execute).on_click(
                                cx.listener(move |_, _, _, cx| {
                                    if !execute {
                                        return;
                                    }
                                    cx.defer(move |cx| {
                                        if second && !armed {
                                            agents::arm(id, cx);
                                        } else {
                                            agents::answer_commands(id, true, cx);
                                        }
                                    });
                                }),
                            ));
                }
                if matches!(why, Some(Unfollowed::Off | Unfollowed::NotAsked)) {
                    buttons = buttons.child(button("agent-tracking", Text::SettingsMenu).on_click(
                        cx.listener(|_, _, _, cx| cx.emit(TerminalViewEvent::CommandSettings)),
                    ));
                }
                buttons = buttons
                    .child(
                        button("agent-copy", Text::CopyProposed).on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                            },
                        )),
                    )
                    .child(refuse)
                    .children(trust);
                card.child(buttons).into_any_element()
            }
            What::Interrupt { panes } => {
                let numbers: Vec<_> = panes.iter().map(u32::to_string).collect();
                let stop = button("agent-interrupt", Text::SendInterrupt).on_click(cx.listener(
                    move |_, _, _, cx| {
                        cx.defer(move |cx| agents::interrupt(id, cx));
                    },
                ));
                card.child(said(format!(
                    "{} {}",
                    language.text(Text::AgentAsksInterrupt),
                    proposal.reason
                )))
                .when(numbers.len() > 1, |card| {
                    card.child(said(language.for_panes(&numbers.join(", "))))
                })
                .child(buttons.child(stop).child(refuse).children(trust))
                .into_any_element()
            }
            What::Read { path, .. } => {
                let fetching = self
                    .agent_files
                    .fetch
                    .as_ref()
                    .is_some_and(|f| f.request == id);
                let path = path.clone();
                let card = card
                    .child(said(language.asks_file(&path, false)))
                    .child(said(proposal.reason.clone()));
                if fetching {
                    return card
                        .child(said(language.text(Text::Fetching).to_owned()))
                        .into_any_element();
                }
                let allow = button("agent-read", Text::LetRead)
                    .on_click(cx.listener(move |view, _, _, cx| view.agent_read(id, &path, cx)));
                card.child(buttons.child(allow).child(refuse))
                    .into_any_element()
            }
            What::File { path, content, .. } => {
                let path = path.clone();
                let mut card = card
                    .child(said(language.asks_file(&path, true)))
                    .child(said(proposal.reason.clone()));
                let former = self
                    .agent_files
                    .former
                    .as_ref()
                    .filter(|former| former.request == id);
                let Some(former) = former else {
                    if self
                        .agent_files
                        .fetch
                        .as_ref()
                        .is_some_and(|f| f.request == id)
                    {
                        return card
                            .child(said(language.text(Text::Fetching).to_owned()))
                            .into_any_element();
                    }
                    let show = button("agent-diff", Text::ShowDifference).on_click(
                        cx.listener(move |view, _, _, cx| view.agent_read(id, &path, cx)),
                    );
                    return card
                        .child(buttons.child(show).child(refuse))
                        .into_any_element();
                };
                let found = changes(&former.content, content);
                let near: Vec<bool> = (0..found.len())
                    .map(|at| {
                        found[at.saturating_sub(AROUND)..found.len().min(at + AROUND + 1)]
                            .iter()
                            .any(|line| !matches!(line, Change::Same(_)))
                    })
                    .collect();
                let family = appearance::font_family(cx);
                let green = appearance::colour(theme.ansi[2]);
                card = card.children(found.into_iter().zip(near).filter(|(_, near)| *near).map(
                    |(line, _)| {
                        let (sign, line, colour) = match line {
                            Change::Same(line) => (" ", line, None),
                            Change::Gone(line) => ("-", line, Some(danger)),
                            Change::New(line) => ("+", line, Some(green)),
                        };
                        div()
                            .flex_none()
                            .font_family(family.clone())
                            .when_some(colour, |line, colour| line.text_color(colour))
                            .child(SharedString::from(format!("{sign} {line}")))
                    },
                ));
                let content = content.clone();
                let write = button("agent-write", Text::WriteFile).on_click(
                    cx.listener(move |view, _, _, cx| view.agent_write(id, &path, &content, cx)),
                );
                card.child(buttons.child(write).child(refuse))
                    .into_any_element()
            }
            What::Open { .. } => card.into_any_element(),
        }
    }
}

/// The name of a file of this computer, as text.
fn split_name(file: &Path) -> &str {
    file.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}
