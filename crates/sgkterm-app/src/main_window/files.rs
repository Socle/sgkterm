// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of files: opening it, and keeping it on the pane in front.

use gpui::{Context, Window, prelude::*};

use super::{MainWindow, Overlay, side::SidePanel};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    files_view::{FilesEvent, FilesView},
};
use gpui::Entity;
use sgkterm_core::dialog::{Dialog, NameFor, Role};

impl MainWindow {
    /// Shows the panel of files, asks the server of the pane in front for its
    /// own, and gives the panel the keyboard.
    pub(super) fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::Themes(_))) {
            return;
        }
        if !matches!(self.side, Some(SidePanel::Files(_))) {
            let view = cx.new(FilesView::new);
            cx.subscribe_in(
                &view,
                window,
                |main, panel, event, window, cx| match event {
                    FilesEvent::Closed => main.close_side(window, cx),
                    FilesEvent::Leave => main.focus_active(window, cx),
                    FilesEvent::AskName { purpose, current } => {
                        main.ask_file_name(panel.clone(), *purpose, current, window, cx);
                    }
                },
            )
            .detach();
            self.side = Some(SidePanel::Files(view));
        }
        self.focus_side(window, cx);
        self.follow_files(cx);
        // Asked for by the user: a pane merely walked to is not.
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| view.browse_files(cx));
        }
    }

    /// Asks for a name, then gives it to the panel of files.
    pub(super) fn ask_file_name(
        &mut self,
        panel: Entity<FilesView>,
        purpose: NameFor,
        current: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        let language = cx.global::<Preferences>().language;
        let dialog =
            cx.new(|cx| DialogView::new(Dialog::file_name(language, purpose, current), cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let name = dialog.read(cx).dialog.typed_name().to_owned();
            main.dismiss(window, cx);
            if *role == Role::Accept {
                panel.update(cx, |panel, cx| panel.named(purpose, &name, cx));
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// Has the panel of files show those of the pane in front.
    pub(super) fn follow_files(&mut self, cx: &mut Context<Self>) {
        if let Some(SidePanel::Files(panel)) = &self.side {
            let front = self.active_view();
            panel.update(cx, |panel, cx| panel.follow(front.as_ref(), cx));
        }
    }
}
