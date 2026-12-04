// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeping the tab shown as a workspace, and opening one again.

use gpui::{Context, Entity, Window, prelude::*};
use sgkterm_core::{
    arrangement::{Arrangement, Shape},
    dialog::{Dialog, Role},
    origin::Origin,
};

use super::{MainWindow, Overlay, panes::Tab};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    panel_view::PanelKind,
    saved, servers,
    terminal_view::TerminalView,
};

impl MainWindow {
    /// Shows the workspaces, on the one of a name when given.
    pub(super) fn show_workspaces(
        &mut self,
        chosen: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(PanelKind::Workspaces, None, window, cx);
        if let (Some(name), Some(Overlay::Panel(panel))) = (chosen, &self.overlay) {
            panel.update(cx, |panel, cx| {
                panel.choose_name(name);
                cx.notify();
            });
        }
    }

    /// Asks for a name, then keeps the tab shown under it, or renames the
    /// workspace `renamed`.
    pub(super) fn name_workspace(
        &mut self,
        renamed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::workspace_name(language, renamed.as_deref());
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        let room = self.room(cx);
        // What the tab holds now, whatever it does while the name is typed.
        let tab = self.tabs.active().map(|tab| {
            // Panes still empty are not kept, unless nothing else is there.
            let mut kept = tab.panes.clone();
            while let Some(empty) = kept.find(|view| view.read(cx).is_empty_pane()) {
                if kept.close(empty, room).is_none() {
                    break;
                }
            }
            kept.shape()
                .map(&mut |view: Entity<TerminalView>| view.read(cx).origin.clone())
        });
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role != Role::Accept {
                main.show_workspaces(renamed.as_deref(), window, cx);
                return;
            }
            let name = dialog.read(cx).dialog.workspace_form().to_owned();
            let done = match (&renamed, &tab) {
                (Some(old), _) => saved::rename(old, &name, language),
                (None, Some(tab)) => saved::keep(&name, tab.clone(), language),
                (None, None) => Ok(()),
            };
            match done {
                Ok(()) => main.show_workspaces(Some(&name), window, cx),
                Err(problem) => dialog.update(cx, |view, cx| {
                    view.dialog.error = Some(problem);
                    cx.notify();
                }),
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// A terminal for what a pane of a workspace came from: a pane saying why
    /// when it can no longer be opened.
    pub(super) fn reopened(
        &mut self,
        origin: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let language = cx.global::<Preferences>().language;
        let typed = match servers::defaults(cx) {
            Ok(defaults) => origin
                .destination(&defaults.catalog)
                .map_err(|gone| language.server_gone(&gone.0)),
            Err(error) => Err(language.route_error(&error)),
        };
        let view = match typed {
            Ok(None) => Ok(self.local_view(window, cx)),
            Ok(Some(typed)) => self.server_view(typed, window, cx),
            Err(problem) => Err(problem),
        };
        view.unwrap_or_else(|problem| {
            let name = match &origin {
                Origin::Local => String::new(),
                Origin::Remote { typed, .. } => typed.server.clone(),
            };
            // Kept as it was, so that saving the tab again loses nothing.
            self.refusal_view(name, origin, &problem, window, cx)
        })
    }

    /// Opens the tabs of a workspace.
    pub(super) fn open_workspace(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let tabs: Vec<Shape<Origin>> = match saved::workspaces(language) {
            Ok(kept) => kept
                .all()
                .iter()
                .find(|one| one.name == name)
                .map(|one| one.tabs.clone())
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        if tabs.is_empty() {
            // The list says what became of it.
            self.show_workspaces(None, window, cx);
            return;
        }
        self.overlay = None;
        let first = self.tabs.len();
        let mut opened = Vec::new();
        for shape in tabs {
            let shape = shape.map(&mut |origin| {
                let view = self.reopened(origin, window, cx);
                opened.push(view.clone());
                view
            });
            // Checked when the file was read.
            if let Some(panes) = Arrangement::from_shape(shape) {
                self.add_tab(Tab::holding(panes), window, cx);
            }
        }
        self.select(first, window, cx);
        self.queue(&opened, window, cx);
    }
}
