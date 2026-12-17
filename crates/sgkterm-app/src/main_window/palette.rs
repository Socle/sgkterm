// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening the command palette, and doing what was chosen in it.

use gpui::{Context, Window, prelude::*};
use sgkterm_core::{
    inventory::Catalog,
    menu::TerminalPlace,
    palette::{Palette, Sources, Target},
    recent::Destination,
    vault::VaultState,
};

use super::{MainWindow, Overlay, panes::Place};
use crate::{
    Preferences,
    actions::{self, Keys},
    appearance::Themes,
    palette_view::{PaletteEvent, PaletteView},
    saved,
    secrets::Secrets,
    servers, updater,
};

impl MainWindow {
    /// Shows the palette over the terminals, or takes it away.
    pub(super) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        if let Some(Overlay::Palette(_)) = self.overlay {
            return self.dismiss(window, cx);
        }
        let language = cx.global::<Preferences>().language;
        // What cannot be read is said, and the rest listed.
        let mut problem = None;
        let mut note = |said: String| {
            problem.get_or_insert(said);
        };
        let catalog = match servers::defaults(cx) {
            Ok(defaults) => defaults.catalog,
            Err(error) => {
                note(language.route_error(&error));
                Catalog::default()
            }
        };
        let workspaces = saved::workspaces(language).map_err(&mut note);
        let snippets = saved::snippets(language).map_err(&mut note);
        let (tunnels, unread) = self.offered_tunnels(cx);
        if let Some(unread) = unread {
            note(unread);
        }
        let place = TerminalPlace {
            vault_open: cx.global::<Secrets>().state() == VaultState::Open,
            ..self
                .active_view()
                // The home page shows no terminal, whichever is behind it.
                .filter(|_| !self.at_home)
                .map_or_else(TerminalPlace::default, |view| view.read(cx).holds())
        };
        let palette = Palette::new(
            language,
            &Sources {
                shortcuts: &cx.global::<Keys>().shortcuts,
                place,
                catalog: &catalog,
                workspaces: workspaces.as_ref().map_or(&[], |kept| kept.all()),
                snippets: snippets.as_ref().map_or(&[], |kept| kept.all()),
                tunnels: &tunnels,
                themes: cx.global::<Themes>().library.themes(),
                updates: updater::state(cx),
            },
        );
        let view = cx.new(|cx| PaletteView::new(palette, problem, cx));
        cx.subscribe_in(&view, window, |main, _, event, window, cx| {
            main.dismiss(window, cx);
            if let PaletteEvent::Chosen(target) = event {
                main.go_to(target, window, cx);
            }
        })
        .detach();
        self.show(Overlay::Palette(view), window, cx);
    }

    /// Does what a line of the palette stands for. A server and a workspace
    /// open; a snippet, a tunnel and a theme lead to their screen, where
    /// nothing is sent, started nor kept yet.
    fn go_to(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            // To the focused terminal, which has the keyboard again.
            Target::Command(command) => window.dispatch_action(actions::of(*command), cx),
            Target::Server(server) => {
                let chosen = vec![server.clone()];
                if let Err(problem) = self.open_servers(chosen, Place::NewTab, window, cx)
                    && let Some(view) = self.active_view()
                {
                    view.update(cx, |view, cx| view.announce(&problem, cx));
                }
            }
            Target::ServerAs { server, identity } => {
                let typed = Destination::new(server, "", "").with_identity(identity);
                if let Err(problem) = self.open_destination(typed, Place::NewTab, window, cx)
                    && let Some(view) = self.active_view()
                {
                    view.update(cx, |view, cx| view.announce(&problem, cx));
                }
            }
            Target::Group(group) => self.open_group(group.clone(), window, cx),
            Target::Workspace(name) => self.open_workspace(name, window, cx),
            Target::Snippet(id) => self.show_snippets(Some(*id), window, cx),
            Target::Tunnel(key) => self.show_tunnels(Some(key.clone()), None, window, cx),
            Target::Theme(name) => {
                self.choose_theme(window, cx);
                if let Some(Overlay::Settings(settings)) = &self.overlay {
                    settings.update(cx, |settings, cx| settings.choose_theme(name, cx));
                }
            }
        }
    }
}
