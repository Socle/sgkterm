// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening several servers at once: those selected, or of a folder or a tag.

use gpui::{Context, Window, prelude::*};
use sgkterm_core::{
    arrangement::Arrangement,
    dialog::{Dialog, Role},
    group_run::{GroupRun, Member, Refusal},
    i18n::Text,
    inventory::Group,
    openings::{GroupOpening, MOST_AT_ONCE, group_opening},
    recent::Destination,
    ssh::SshRequest,
};

use super::{
    MainWindow, Overlay,
    panes::{Place, Tab},
};
use crate::{
    Preferences,
    dialog_view::{DialogEvent, DialogView},
    group_run_view::{GroupRunEvent, GroupRunView},
    servers,
};

impl MainWindow {
    /// Opens every server of a folder or of a tag.
    pub(super) fn open_group(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let defaults = match servers::defaults(cx) {
            Ok(defaults) => defaults,
            Err(error) => return self.tell(&language.route_error(&error), cx),
        };
        let members = defaults.catalog.members(&group);
        let name = match &group {
            Group::Folder(folder) => defaults.catalog.path(*folder),
            Group::Tag(tag) => tag.clone(),
        };
        self.open_several(Some(&name), members, window, cx);
    }

    /// Asks the command to run on every server of a folder or of a tag.
    pub(super) fn ask_group_command(
        &mut self,
        group: Group,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let defaults = match servers::defaults(cx) {
            Ok(defaults) => defaults,
            Err(error) => return self.tell(&language.route_error(&error), cx),
        };
        let members = defaults.catalog.members(&group);
        if members.is_empty() {
            return;
        }
        let dialog =
            cx.new(|cx| DialogView::new(Dialog::group_command(language, members.len()), cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let command = dialog.read(cx).dialog.typed_name().to_owned();
            main.dismiss(window, cx);
            if *role == Role::Accept {
                main.prepare_group_run(&command, &members, window, cx);
            }
        })
        .detach();
        self.show(Overlay::OpenGroup(dialog), window, cx);
    }

    /// Checks a command and its servers, confirms the sensitive ones, runs it.
    fn prepare_group_run(
        &mut self,
        command: &str,
        names: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let mut servers = Vec::new();
        for name in names {
            match self.connection(&Destination::new(name, "", ""), cx) {
                Ok((request, opening)) => servers.push((
                    Member {
                        name: name.clone(),
                        sensitive: opening.sensitive,
                    },
                    request,
                )),
                Err(problem) => return self.tell(&problem, cx),
            }
        }
        let members: Vec<Member> = servers.iter().map(|(member, _)| member.clone()).collect();
        let asked = match GroupRun::new(command, members) {
            Ok(run) => run,
            Err(refusal) => {
                let text = match refusal {
                    Refusal::NoCommand => language.text(Text::GroupNoCommand).to_owned(),
                    Refusal::BadCommand => language.text(Text::GroupBadCommand).to_owned(),
                    Refusal::NoServer => return,
                    Refusal::TooMany => language
                        .too_many_to_open(names.len(), sgkterm_core::group_run::MOST_AT_ONCE),
                };
                return self.tell(&text, cx);
            }
        };
        let command = asked.command().to_owned();
        let sensitive: Vec<String> = asked
            .to_confirm()
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let requests: Vec<SshRequest> = servers.into_iter().map(|(_, request)| request).collect();
        if sensitive.is_empty() {
            return self.run_group(asked, requests, window, cx);
        }
        let listed: Vec<&str> = sensitive.iter().map(String::as_str).collect();
        let dialog = cx
            .new(|cx| DialogView::new(Dialog::confirm_group_run(language, &command, &listed), cx));
        let ready = std::cell::RefCell::new(Some((asked, requests)));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if *role == Role::Accept
                && let Some((run, requests)) = ready.take()
            {
                main.run_group(run, requests, window, cx);
            }
        })
        .detach();
        self.show(Overlay::CloseTab(dialog), window, cx);
    }

    /// Shows the command running on the servers.
    fn run_group(
        &mut self,
        run: GroupRun,
        requests: Vec<SshRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| GroupRunView::start(run, requests, window, cx));
        cx.subscribe_in(&view, window, |main, _, event, window, cx| {
            let GroupRunEvent::Closed = event;
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::GroupRun(view), window, cx);
    }

    /// Opens several servers, after asking whether they share tabs.
    pub(super) fn open_several(
        &mut self,
        name: Option<&str>,
        members: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        match group_opening(members.len()) {
            GroupOpening::Nothing => {}
            GroupOpening::TooMany => {
                self.tell(&language.too_many_to_open(members.len(), MOST_AT_ONCE), cx);
            }
            GroupOpening::AtOnce => self.open_in_panes(members, window, cx),
            GroupOpening::Asked => {
                let each = Arrangement::<()>::per_tab(members.len(), self.room(cx));
                let tabs = members.len().div_ceil(each);
                let dialog = Dialog::open_group(language, name, members.len(), tabs);
                let dialog = cx.new(|cx| DialogView::new(dialog, cx));
                cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
                    let DialogEvent::Chosen(role) = event;
                    main.dismiss(window, cx);
                    match role {
                        Role::Accept => main.open_in_panes(members.clone(), window, cx),
                        Role::Apart => main.open_apart(&members, window, cx),
                        _ => {}
                    }
                })
                .detach();
                self.show(Overlay::OpenGroup(dialog), window, cx);
            }
        }
    }

    /// Opens servers in tabs holding as many panes as the window takes, and
    /// shows the first of them.
    fn open_in_panes(&mut self, members: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let each = Arrangement::<()>::per_tab(members.len(), self.room(cx));
        let first = self.tabs.len();
        for batch in members.chunks(each) {
            if let Err(problem) = self.open_servers(batch.to_vec(), Place::NewTab, window, cx) {
                self.tell(&problem, cx);
                break;
            }
        }
        if self.tabs.len() > first {
            self.select(first, window, cx);
        }
    }

    /// Opens each server in a tab of its own, and shows the first of them.
    fn open_apart(&mut self, members: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let first = self.tabs.len();
        let views = self.server_views(members, window, cx);
        for view in &views {
            self.add_tab(Tab::of(view.clone()), window, cx);
        }
        self.queue(&views, window, cx);
        if self.tabs.len() > first {
            self.select(first, window, cx);
        }
    }

    /// Says what prevents something, on the page or in the terminal in sight.
    fn tell(&mut self, problem: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.active_view() {
            view.update(cx, |view, cx| view.announce(problem, cx));
        } else {
            self.home.update(cx, |view, cx| {
                view.browser.error = Some(problem.to_owned());
                cx.notify();
            });
        }
    }
}
