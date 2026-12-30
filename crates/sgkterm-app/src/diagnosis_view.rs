// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A connection followed step by step, over what it was asked from.

use std::time::{Instant, SystemTime};

use gpui::{
    App, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, ScrollHandle, SharedString, Task, Window, div, prelude::*, px, rgba,
};
use sgkterm_core::{
    diagnosis::{Diagnosis, Outcome},
    dialog::{Dialog, Role},
    i18n::Text,
    inventory::ServerId,
    recent::Destination,
    session::{Session, SessionEvent},
    ssh::{Answer, Defaults, Question, SshRequest, diagnose},
};

use crate::{
    Preferences,
    actions::Copy,
    appearance,
    dialog_view::{DialogEvent, DialogView},
    preferences,
    tickets::Tickets,
    ui::{self, Look},
};

/// What a diagnosis tells its window.
pub enum DiagnosisEvent {
    /// The user is done with it.
    Closed,
}

/// A diagnosis on screen.
pub struct DiagnosisView {
    /// The connection, to follow it again.
    request: SshRequest,
    /// The server of the inventory diagnosed, with what applies to it.
    settings: Option<Box<(ServerId, Destination, Defaults)>>,
    diagnosis: Diagnosis,
    /// When it started, to time its steps.
    started: Instant,
    /// Dropped, and so closed, with the view.
    session: Session,
    /// The question the connection is asking, over its steps.
    question: Option<Entity<DialogView>>,
    /// Whether a report was just copied.
    copied: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Reads the session; dropped, and so stopped, with the view.
    reading: Task<()>,
}

impl EventEmitter<DiagnosisEvent> for DiagnosisView {}

impl Focusable for DiagnosisView {
    /// Where the keyboard goes: the pending question, or else the diagnosis.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.question
            .as_ref()
            .map_or_else(|| self.focus.clone(), |question| question.focus_handle(cx))
    }
}

/// The diagnosis of a destination as typed.
fn fresh(destination: &str, cx: &App) -> Diagnosis {
    let settings = &cx.global::<Preferences>().settings;
    let ticket = cx.global::<Tickets>().status.clone();
    Diagnosis::new(destination, &preferences::plain_defaults(settings).home)
        .with_ticket(ticket, SystemTime::now())
}

impl DiagnosisView {
    /// Starts to follow the connection `request` makes to `destination`.
    pub fn new(
        destination: &str,
        request: SshRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let session = diagnose(request.clone());
        let reading = Self::read(&session, window, cx);
        Self {
            diagnosis: fresh(destination, cx),
            request,
            settings: None,
            started: Instant::now(),
            session,
            question: None,
            copied: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            reading,
        }
    }

    /// Also tells where the settings of a server of the inventory come from.
    pub fn with_settings(
        mut self,
        server: ServerId,
        typed: Destination,
        defaults: Defaults,
    ) -> Self {
        self.settings = Some(Box::new((server, typed, defaults)));
        self.diagnosis = self.told(self.diagnosis.clone());
        self
    }

    /// A diagnosis not yet followed, with the settings that apply.
    fn told(&self, diagnosis: Diagnosis) -> Diagnosis {
        match self.settings.as_deref() {
            Some((server, typed, defaults)) => diagnosis.with_settings(server, typed, defaults),
            None => diagnosis,
        }
    }

    /// Follows what the session says as long as the view lasts.
    fn read(session: &Session, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let events = session.events().clone();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(event) = events.recv().await {
                if view
                    .update_in(cx, |view, window, cx| view.receive(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    fn receive(&mut self, event: SessionEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.diagnosis.follow(&event, self.started.elapsed());
        match event {
            SessionEvent::Question { id, question } => self.ask(id, &question, window, cx),
            SessionEvent::Closed(_) => self.forget_question(window, cx),
            _ => {}
        }
        // The last step is the one to read.
        let last = self
            .diagnosis
            .lines(cx.global::<Preferences>().language)
            .len();
        self.scroll.scroll_to_item(last.saturating_sub(1));
        cx.notify();
    }

    /// Takes the question off the screen, with the keyboard it held.
    fn forget_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(question) = self.question.take()
            && question.focus_handle(cx).is_focused(window)
        {
            window.focus(&self.focus, cx);
        }
    }

    /// Shows a question of the connection, and sends back the answer.
    fn ask(&mut self, id: u64, question: &Question, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::question(language, question);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |view, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            // A diagnosis takes nothing from the vault.
            let answer = match role {
                Role::Vault => Answer::Skip,
                role => dialog.update(cx, |dialog, _| dialog.dialog.answer(*role)),
            };
            view.session.answer(id, answer);
            view.diagnosis.answered(view.started.elapsed());
            view.forget_question(window, cx);
            cx.notify();
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.question = Some(dialog);
    }

    /// Follows the same connection from its start again.
    fn run_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_question(window, cx);
        self.diagnosis = self.told(fresh(self.diagnosis.destination(), cx));
        self.started = Instant::now();
        self.session = diagnose(self.request.clone());
        self.reading = Self::read(&self.session, window, cx);
        self.copied = false;
        cx.notify();
    }

    /// Puts the report in the clipboard, `masked` hiding whom it is about.
    fn copy(&mut self, masked: bool, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let version = env!("CARGO_PKG_VERSION");
        let report = self.diagnosis.report(language, version, masked);
        cx.write_to_clipboard(ClipboardItem::new_string(report));
        self.copied = true;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keys of a question are its own.
        if self.question.is_some() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(DiagnosisEvent::Closed),
            "r" => self.run_again(window, cx),
            _ => {}
        }
        // Nothing typed here is for the terminal.
        cx.stop_propagation();
    }
}

impl Render for DiagnosisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let paper = appearance::colour(theme.background);
        let border = appearance::colour(theme.border());
        let danger = appearance::colour(theme.ansi[1]);
        let language = cx.global::<Preferences>().language;
        let outcome = self.diagnosis.outcome();

        let lines = self.diagnosis.lines(language);
        let count = lines.len();
        let lines = lines.into_iter().enumerate().map(|(rank, line)| {
            div()
                .flex_none()
                // The last line says how it ended.
                .when(rank + 1 == count && outcome != Outcome::Running, |line| {
                    line.font_weight(gpui::FontWeight::BOLD)
                        .when(outcome == Outcome::Failed, |line| line.text_color(danger))
                })
                .child(SharedString::from(line))
        });

        let button = |id: &'static str, label: Text| {
            let look = Look::Plain;
            ui::button(id, language.text(label), look, false, theme)
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                button("again", Text::RunAgain)
                    .on_click(cx.listener(|view, _, window, cx| view.run_again(window, cx))),
            )
            .child(
                button("copy", Text::CopyReport)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(true, cx))),
            )
            .child(
                button("copy-full", Text::CopyFullReport)
                    .on_click(cx.listener(|view, _, _, cx| view.copy(false, cx))),
            )
            .when(crate::agents::settings(cx).enabled, |actions| {
                actions.child(
                    button("to-agent", Text::DiagnosisToAgent).on_click(cx.listener(
                        |view, _, _, cx| {
                            let language = cx.global::<Preferences>().language;
                            let version = env!("CARGO_PKG_VERSION");
                            let report = view.diagnosis.report(language, version, true);
                            crate::agents::give_diagnosis(report, cx);
                        },
                    )),
                )
            });
        let close = button("close", Text::Close)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DiagnosisEvent::Closed)));

        let heading = format!(
            "{} — {}",
            language.text(Text::DiagnosisHeading),
            self.diagnosis.destination()
        );
        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(640.0))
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
                    .child(SharedString::from(heading)),
            )
            .child(
                div()
                    .id("steps")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(lines),
            )
            .children((outcome == Outcome::Running).then(|| {
                div()
                    .opacity(0.7)
                    .child(language.text(Text::DiagnosisRunning))
            }))
            .child(
                div()
                    .text_size(px(11.0))
                    .opacity(0.6)
                    .child(language.text(Text::ReportExplained)),
            )
            .children(
                self.copied
                    .then(|| div().child(language.text(Text::ReportCopied))),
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
            .key_context("Diagnosis")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|view, _: &Copy, _, cx| view.copy(true, cx)))
            .child(card)
            .children(self.question.clone())
    }
}
