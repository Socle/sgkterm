// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page of the settings for agents: whether they are allowed, the agents of
//! this computer, and what is never shared.

use std::{collections::BTreeSet, env, path::PathBuf};

use gpui::{ClipboardItem, Context, SharedString, Window, div, prelude::*, px};
use sgkterm_core::{
    agent::{
        Settings,
        connect::{AGENTS, Agent, State, connect, disconnect, state},
    },
    i18n::Text,
};

use crate::{
    agents, appearance,
    preferences::Preferences,
    servers,
    ui::{self, Look},
};

pub struct AgentsView {
    /// What became of the last change.
    said: Option<Text>,
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

/// The folders and tags of the inventory, and those already listed.
fn choices(settings: &Settings, cx: &gpui::App) -> (BTreeSet<String>, BTreeSet<String>) {
    let catalog = servers::catalog(cx);
    let mut folders: BTreeSet<String> = settings.never_folders.iter().cloned().collect();
    folders.extend(catalog.folders().map(|folder| folder.name.clone()));
    let mut tags: BTreeSet<String> = settings.never_tags.iter().cloned().collect();
    for folder in catalog.folders() {
        tags.extend(folder.tags.iter().cloned());
    }
    for entry in catalog.entries() {
        for found in [&entry.tags, &entry.ruled, &entry.groups] {
            tags.extend(found.iter().cloned());
        }
    }
    (folders, tags)
}

impl AgentsView {
    pub fn new() -> Self {
        Self { said: None }
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = agents::settings(cx);
        change(&mut settings);
        self.said = agents::keep(settings, cx)
            .err()
            .map(|_| Text::AgentWriteFailed);
        cx.notify();
    }

    fn write(&mut self, agent: Agent, add: bool, cx: &mut Context<Self>) {
        let done = home().zip(agents::server()).map(|(home, server)| {
            if add {
                connect(agent, &home, &server)
            } else {
                disconnect(agent, &home)
            }
        });
        self.said = Some(match done {
            Some(Ok(())) => Text::AgentRestart,
            _ => Text::AgentWriteFailed,
        });
        cx.notify();
    }

    fn save_report(cx: &mut Context<Self>) {
        let report = agents::report(cx);
        let Some(folder) = home() else {
            return;
        };
        let chosen = cx.prompt_for_new_path(&folder, Some("sgkterm-agent-report.md"));
        cx.background_executor()
            .spawn(async move {
                if let Ok(Ok(Some(file))) = chosen.await {
                    // A file the user chose: an earlier one is replaced.
                    let _ = std::fs::write(file, report);
                }
            })
            .detach();
    }
}

impl Render for AgentsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let settings = agents::settings(cx);
        let button =
            |id: SharedString, label: String, look: Look| ui::button(id, label, look, false, theme);
        let fixed = |name: &'static str, text: Text, look: Look| {
            button(name.into(), language.text(text).to_owned(), look)
        };
        let heading = |text: Text| {
            div()
                .pt_2()
                .font_weight(gpui::FontWeight::BOLD)
                .child(SharedString::from(language.text(text)))
        };
        let line = |text: Text| div().child(SharedString::from(language.text(text)));
        let row = || div().flex().flex_wrap().items_center().gap_2();

        let enabled = settings.enabled;
        let mark = if enabled { "☑" } else { "☐" };
        let mut page = div()
            .id("agents-page")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .overflow_y_scroll()
            .child(
                row()
                    .child(
                        button(
                            "agents-enabled".into(),
                            format!("{mark} {}", language.text(Text::AgentsAllowed)),
                            Look::Plain,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.change(|settings| settings.enabled = !enabled, cx);
                        })),
                    )
                    .child(
                        fixed("agents-stop", Text::StopAllSharing, Look::Plain)
                            .on_click(cx.listener(|_, _, _, cx| agents::stop_all(cx))),
                    )
                    .child(
                        fixed("agents-report", Text::SaveReport, Look::Plain)
                            .on_click(cx.listener(|_, _, _, cx| Self::save_report(cx))),
                    ),
            )
            .child(line(Text::AllowAgentsReads))
            .child(line(Text::AllowAgentsActs))
            .child(line(Text::AllowAgentsProvider));

        if let Some((home, server)) = home().zip(agents::server()).filter(|_| enabled) {
            page = page.child(heading(Text::AgentConnect));
            for (rank, agent) in AGENTS.into_iter().enumerate() {
                let found = state(agent, &home, &server);
                let said = language.text(match found {
                    State::Connected => Text::AgentConnected,
                    State::NotFound => Text::AgentNotFound,
                    State::Outdated => Text::AgentOutdated,
                    State::Unreadable => Text::AgentUnreadable,
                    State::Absent => Text::NoShortcut,
                });
                let said = if found == State::Absent { "—" } else { said };
                let block = agent.block(&server);
                let file = agent.file(&home).display().to_string();
                let mut entry = row().child(
                    div()
                        .flex_1()
                        .min_w(px(220.0))
                        .child(SharedString::from(format!("{} : {said}", agent.name())))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .opacity(0.7)
                                .child(SharedString::from(file)),
                        ),
                );
                if matches!(found, State::Absent | State::Outdated) {
                    entry = entry.child(
                        button(
                            format!("connect-{rank}").into(),
                            language.text(Text::AgentAdd).to_owned(),
                            Look::Main,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| view.write(agent, true, cx))),
                    );
                }
                if matches!(found, State::Connected | State::Outdated) {
                    entry = entry.child(
                        button(
                            format!("remove-{rank}").into(),
                            language.text(Text::AgentRemove).to_owned(),
                            Look::Plain,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| view.write(agent, false, cx))),
                    );
                }
                entry = entry.child(
                    button(
                        format!("block-{rank}").into(),
                        language.text(Text::CopyBlock).to_owned(),
                        Look::Plain,
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(block.clone()));
                    })),
                );
                page = page.child(entry);
            }
        }
        if let Some(said) = self.said {
            page = page.child(line(said));
        }

        page = page.child(heading(Text::NeverShared));
        let (folders, tags) = choices(&settings, cx);
        if folders.is_empty() && tags.is_empty() {
            page = page.child(line(Text::NothingToForbid));
        }
        let mut chips = row();
        for (rank, (folder, name)) in folders
            .into_iter()
            .map(|name| (true, name))
            .chain(tags.into_iter().map(|name| (false, name)))
            .enumerate()
        {
            let list = if folder {
                &settings.never_folders
            } else {
                &settings.never_tags
            };
            let never = list.contains(&name);
            let label = format!(
                "{} {}{name}",
                if never { "☑" } else { "☐" },
                if folder { "📁 " } else { "# " },
            );
            chips = chips.child(
                button(format!("never-{rank}").into(), label, Look::Plain).on_click(cx.listener(
                    move |view, _, _, cx| {
                        view.change(
                            |settings| {
                                let list = if folder {
                                    &mut settings.never_folders
                                } else {
                                    &mut settings.never_tags
                                };
                                if never {
                                    list.retain(|other| *other != name);
                                } else {
                                    list.push(name.clone());
                                }
                            },
                            cx,
                        );
                    },
                )),
            );
        }
        page.child(chips)
    }
}
