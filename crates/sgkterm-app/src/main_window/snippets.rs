// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing snippets, and sending them to the panes that are to receive.

use gpui::{Context, Entity, Window, prelude::*};
use sgkterm_core::{
    arrangement::PaneId,
    dialog::{Dialog, Role},
    i18n::Text,
    snippets::{Sending, Warning, asks_first, asks_first_together, sent, variables},
};

use super::{
    MainWindow, Overlay,
    side::SidePanel,
    synchronize::{names, states},
};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    saved,
    snippets_view::{SnippetsEvent, SnippetsView},
};

impl MainWindow {
    /// Shows the panel of the snippets, on one of them when given, and gives it
    /// the keyboard.
    pub(super) fn show_snippets(
        &mut self,
        chosen: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.overlay, Some(Overlay::Themes(_))) {
            return;
        }
        if let Some(SidePanel::Snippets(view)) = &self.side {
            // What is searched stays.
            view.update(cx, |view, cx| view.reload(chosen, cx));
        } else {
            let view = cx.new(|cx| SnippetsView::new(chosen, cx));
            cx.subscribe_in(&view, window, |main, _, event, window, cx| match event {
                SnippetsEvent::Closed => main.close_side(window, cx),
                SnippetsEvent::Leave => main.focus_active(window, cx),
                SnippetsEvent::New => main.write_snippet(None, window, cx),
                SnippetsEvent::Edit(id) => main.write_snippet(Some(*id), window, cx),
                SnippetsEvent::Send(id, sending) => main.use_snippet(*id, *sending, window, cx),
            })
            .detach();
            self.side = Some(SidePanel::Snippets(view));
        }
        self.focus_side(window, cx);
    }

    /// The form of a snippet, then the list again.
    fn write_snippet(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        // A file that cannot be read is said on the list, and left alone.
        let Ok(snippets) = saved::snippets(language) else {
            return;
        };
        let dialog = Dialog::snippet_form(language, id, &snippets);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role != Role::Accept {
                main.show_snippets(id, window, cx);
                return;
            }
            // Read anew: only this snippet is changed.
            let written = saved::snippets(language).and_then(|mut snippets| {
                let before: Vec<u64> = snippets.all().iter().map(|one| one.id).collect();
                let kept = dialog.update(cx, |view, cx| {
                    cx.notify();
                    view.dialog.save_snippet(language, &mut snippets)
                });
                if !kept {
                    return Ok(None);
                }
                saved::write_snippets(&snippets, language)?;
                let new = snippets
                    .all()
                    .iter()
                    .map(|one| one.id)
                    .find(|id| !before.contains(id));
                Ok(Some(id.or(new)))
            });
            match written {
                Ok(Some(chosen)) => main.show_snippets(chosen, window, cx),
                Ok(None) => {}
                Err(problem) => dialog.update(cx, |view, cx| {
                    view.dialog.error = Some(problem);
                    cx.notify();
                }),
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// Asks for the variables of a snippet, if it has any, then sends it.
    fn use_snippet(
        &mut self,
        id: u64,
        sending: Sending,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let Some((name, text)) = saved::snippets(language).ok().and_then(|snippets| {
            let snippet = snippets.get(id)?;
            Some((snippet.name.clone(), snippet.text.clone()))
        }) else {
            self.show_snippets(None, window, cx);
            return;
        };
        if variables(&text).is_empty() {
            // Written braces are still to be read.
            let text = sgkterm_core::snippets::fill(&text, &[]);
            self.send_text(text.clone(), text, sending, window, cx);
            return;
        }
        let dialog = Dialog::snippet_variables(language, &name, &text, sending);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role != Role::Accept {
                main.show_snippets(Some(id), window, cx);
                return;
            }
            let dialog = &dialog.read(cx).dialog;
            let text = dialog.snippet_text();
            let shown = dialog.preview.clone().unwrap_or_default();
            main.send_text(text, shown, sending, window, cx);
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// Sends a text to the focused pane, or to the synchronized ones, after
    /// asking when it would do more than be written. `shown` is the text with
    /// its secrets hidden.
    fn send_text(
        &mut self,
        text: String,
        shown: String,
        sending: Sending,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlay = None;
        self.focus_active(window, cx);
        let Some((recipients, together)) = self.receiving(cx) else {
            self.note_active(Text::PaneNotReady, cx);
            return;
        };
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let bracketed: Vec<bool> = recipients
            .iter()
            .filter_map(|&pane| tab.panes.get(pane))
            .map(|view| view.read(cx).terminal.mode().bracketed_paste)
            .collect();
        let warning = if together {
            asks_first_together(&text, sending, &bracketed)
        } else {
            asks_first(&text, sending, &bracketed)
        };
        match warning {
            Some(warning) => {
                self.confirm_snippet(text, &shown, sending, warning, recipients, window, cx);
            }
            None => self.send_to(&text, sending, &recipients, cx),
        }
    }

    fn send_to(
        &mut self,
        text: &str,
        sending: Sending,
        recipients: &[PaneId],
        cx: &mut Context<Self>,
    ) {
        for typed in sent(text, sending) {
            self.deliver(&typed, recipients, cx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn confirm_snippet(
        &mut self,
        text: String,
        shown: &str,
        sending: Sending,
        warning: Warning,
        recipients: Vec<PaneId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let asked = tab.id;
        let sensitive: Vec<PaneId> = states(tab, cx)
            .iter()
            .filter(|pane| recipients.len() > 1 && pane.sensitive && recipients.contains(&pane.id))
            .map(|pane| pane.id)
            .collect();
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::snippet_confirm(
            language,
            shown,
            warning,
            recipients.len(),
            &names(tab, &sensitive, cx),
        );
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(
            &dialog,
            window,
            move |main, _: &Entity<DialogView>, event, window, cx| {
                let DialogEvent::Chosen(role) = event;
                main.overlay = None;
                main.focus_active(window, cx);
                if *role != Role::Accept || main.tabs.active().is_none_or(|tab| tab.id != asked) {
                    return;
                }
                // To those the question counted that would still receive it.
                if let Some((now, _)) = main.receiving(cx) {
                    let still: Vec<PaneId> = recipients
                        .iter()
                        .copied()
                        .filter(|pane| now.contains(pane))
                        .collect();
                    main.send_to(&text, sending, &still, cx);
                }
            },
        )
        .detach();
        self.show(Overlay::Sync(dialog), window, cx);
    }
}
