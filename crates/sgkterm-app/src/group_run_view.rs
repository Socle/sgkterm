// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A command run on several servers, and what each of them wrote.

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    ScrollHandle, SharedString, Task, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    group_run::GroupRun,
    i18n::Text,
    session::{Session, SessionEnd, SessionEvent},
    ssh::{Answer, SshRequest, execute},
};

use crate::{
    Preferences, appearance,
    ui::{self, Look},
};

/// What the view tells its window.
pub enum GroupRunEvent {
    /// The user is done with it.
    Closed,
}

/// A command being run on servers.
pub struct GroupRunView {
    run: GroupRun,
    requests: Vec<SshRequest>,
    /// Each running session; dropped, and so closed, when it ends or on stop.
    sessions: Vec<Option<Session>>,
    /// Each reads its session.
    readers: Vec<Option<Task<()>>>,
    copied: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<GroupRunEvent> for GroupRunView {}

impl Focusable for GroupRunView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl GroupRunView {
    /// Runs `command` on the servers, each with the way to reach it. The
    /// sensitive ones must have been confirmed.
    pub fn start(
        mut run: GroupRun,
        requests: Vec<SshRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        run.confirm();
        let count = requests.len();
        let mut view = Self {
            run,
            requests,
            sessions: (0..count).map(|_| None).collect(),
            readers: (0..count).map(|_| None).collect(),
            copied: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        view.pump(window, cx);
        view
    }

    /// Starts the servers whose turn has come.
    fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for rank in self.run.to_start() {
            let session = execute(self.requests[rank].clone(), self.run.command().to_owned());
            let events = session.events().clone();
            self.sessions[rank] = Some(session);
            self.readers[rank] = Some(cx.spawn_in(window, async move |view, cx| {
                while let Ok(event) = events.recv().await {
                    if view
                        .update_in(cx, |view, window, cx| view.receive(rank, event, window, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
    }

    fn receive(
        &mut self,
        rank: usize,
        event: SessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        match event {
            SessionEvent::Output(bytes) => self.run.output(rank, &bytes),
            // Nobody answers for a server here: it is to be opened by hand.
            SessionEvent::Question { id, .. } => {
                self.run
                    .asked(rank, language.text(Text::GroupAsked).to_owned());
                if let Some(Some(session)) = self.sessions.get(rank) {
                    session.answer(id, Answer::Cancel);
                }
            }
            SessionEvent::Closed(end) => {
                let result = match end {
                    SessionEnd::Exited(code) => Ok(code),
                    SessionEnd::Failed(error) => Err(language.ssh_error(&error)),
                };
                self.run.ended(rank, result);
                self.sessions[rank] = None;
                self.readers[rank] = None;
                self.pump(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Stops what runs and leaves the others unstarted.
    fn stop(&mut self, cx: &mut Context<Self>) {
        for rank in self.run.stop() {
            if let Some(Some(session)) = self.sessions.get(rank) {
                session.close();
            }
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        cx.write_to_clipboard(ClipboardItem::new_string(self.run.report(language)));
        self.copied = true;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.stop(cx);
            cx.emit(GroupRunEvent::Closed);
        }
        cx.stop_propagation();
    }
}

impl Render for GroupRunView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let language = cx.global::<Preferences>().language;
        let finished = self.run.finished();

        let rows = self.run.rows(language).into_iter().map(|row| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_1()
                .pb_2()
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(div().flex_none().child(SharedString::from(row.name)))
                        .child(
                            div()
                                // A long reason goes on the next lines.
                                .flex_1()
                                .min_w_0()
                                .font_weight(gpui::FontWeight::NORMAL)
                                .when(row.problem, |said| said.text_color(danger))
                                .child(SharedString::from(row.said)),
                        ),
                )
                .when(!row.output.is_empty(), |card| {
                    card.child(
                        div()
                            .max_h(px(160.0))
                            .overflow_hidden()
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .whitespace_normal()
                            .child(SharedString::from(row.output)),
                    )
                })
        });
        let button = |id: &'static str, label: Text| {
            ui::button(id, language.text(label), Look::Plain, false, theme)
        };
        let actions = div()
            .flex()
            .gap_2()
            .when(!finished, |bar| {
                bar.child(
                    button("stop", Text::GroupStopButton)
                        .on_click(cx.listener(|view, _, _, cx| view.stop(cx))),
                )
            })
            .child(
                button("copy", Text::GroupCopyButton)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
            );
        let close = button("close", Text::Close).on_click(cx.listener(|view, _, _, cx| {
            view.stop(cx);
            cx.emit(GroupRunEvent::Closed);
        }));
        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(720.0))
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
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(format!("$ {}", self.run.command()))),
            )
            .child(
                div()
                    .id("results")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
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
            .key_context("GroupRun")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .child(card)
    }
}
