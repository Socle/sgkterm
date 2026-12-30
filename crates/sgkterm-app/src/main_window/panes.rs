// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panes of the tabs: opening, dividing, closing and drawing them.

use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Entity, MouseButton, MouseMoveEvent, Pixels,
    SharedString, Window, canvas, div, prelude::*, px, relative,
};
use sgkterm_core::{
    arrangement::{Arrangement, Axis, Direction, DividerId, PaneId, Refusal},
    dialog::{Dialog, Role},
    i18n::Text,
    inventory::{Alert, AlertColour},
    origin::Origin,
    pane_choice::{PaneChoice, PaneChooser},
    recent::Destination,
    session::{LocalShell, spawn_local},
    settings_page::Category,
    sftp::Way,
    ssh::{Opening, SshRequest, answers, destination_as},
    tabs,
    terminal::TerminalSize,
    theme::alert_colours,
    unseen::{self, Sign},
};

use super::{MainWindow, Overlay};
use crate::{
    Preferences, appearance,
    chooser_view::{ChooserEvent, ChooserView},
    dialog_view::{DialogEvent, DialogView},
    preferences,
    secrets::Secrets,
    servers::{self, Servers},
    settings_view::Start,
    terminal_view::{TerminalView, TerminalViewEvent},
    tickets::{self, Tickets},
};

/// Width of a cell assumed before any terminal is drawn.
const CELL_WIDTH: f32 = 8.4;
/// Width of what can be grabbed around a divider.
const GRIP: f32 = 7.0;
/// What surrounds a terminal in its pane: its borders and margins, across, and
/// downwards with the warning above it.
const SIDES: f32 = 10.0;
const ENDS: f32 = 32.0;

/// A tab: the terminals shown together.
pub struct Tab {
    /// What designates it, wherever it moves in the bar.
    pub id: u64,
    pub panes: Arrangement<Entity<TerminalView>>,
}

impl Tab {
    pub(super) fn of(view: Entity<TerminalView>) -> Self {
        Self::holding(Arrangement::new(view))
    }

    pub(super) fn holding(panes: Arrangement<Entity<TerminalView>>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            panes,
        }
    }

    /// What the tab is called: the title its terminal gives when it holds one,
    /// or else the names of those it holds.
    pub fn title(&self, cx: &App) -> String {
        let held: Vec<&TerminalView> = self
            .panes
            .panes()
            .map(|(_, view)| view.read(cx))
            .filter(|view| !view.is_empty_pane())
            .collect();
        if let [only] = held.as_slice() {
            return only.title().to_owned();
        }
        let names: Vec<&str> = held.iter().map(|view| view.name()).collect();
        tabs::title(&names).unwrap_or_else(|| {
            let language = cx.global::<Preferences>().language;
            language.text(Text::NewPane).to_owned()
        })
    }

    pub(super) fn views(&self) -> Vec<Entity<TerminalView>> {
        self.panes.panes().map(|(_, view)| view.clone()).collect()
    }

    /// A chip for each colour warning of one of its sessions.
    pub fn chips(&self, cx: &App) -> Vec<gpui::Div> {
        let mut shown: Vec<AlertColour> = Vec::new();
        self.panes
            .panes()
            .filter_map(|(_, view)| view.read(cx).alert.clone())
            .filter(|alert| {
                let new = !shown.contains(&alert.colour);
                shown.push(alert.colour);
                new
            })
            .filter_map(|alert| appearance::chip(&alert, cx))
            .collect()
    }

    /// What it says of what happened while it was not looked at.
    pub fn sign(&self, cx: &App) -> Option<Sign> {
        unseen::of_tab(
            self.panes
                .panes()
                .map(|(_, view)| view.read(cx).unseen.sign()),
        )
    }

    /// Whether a command runs in one of its panes.
    pub fn is_working(&self, cx: &App) -> bool {
        self.panes
            .panes()
            .any(|(_, view)| view.read(cx).is_working())
    }

    /// Whether a session asks something of a pane without the keyboard.
    pub fn asks_elsewhere(&self, active: bool, cx: &App) -> bool {
        self.panes.panes().any(|(id, view)| {
            view.read(cx).has_question() && !(active && id == self.panes.focused())
        })
    }
}

/// Where a session asked for goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In a tab of its own.
    NewTab,
    /// Beside the focused pane.
    Beside,
}

/// Where in the tab shown the panes of another one go.
pub enum Spot<'a> {
    /// In place of an empty pane.
    Fill(&'a Entity<TerminalView>),
    /// On one side of a pane.
    Beside(PaneId, Direction),
}

/// Where the panes were last drawn, and the divider being dragged.
#[derive(Default)]
pub struct DrawnArea {
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragged: Option<DividerId>,
}

/// The warning of a session, across what is above it.
fn band(alert: &Alert, title: &str, cx: &App) -> Option<gpui::Div> {
    let (background, text) = alert_colours(alert.colour)?;
    let language = cx.global::<Preferences>().language;
    let label = language.alert_label(&alert.label);
    let said = format!("{label} — {title}");
    Some(
        div()
            .flex_none()
            .px_3()
            .py_0p5()
            .truncate()
            .bg(appearance::colour(background))
            .text_color(appearance::colour(text))
            .text_size(px(13.0))
            .font_weight(gpui::FontWeight::BOLD)
            .child(SharedString::from(said)),
    )
}

impl MainWindow {
    /// The terminal that has the keyboard in the tab shown.
    /// The terminal that has the keyboard, when the tabs are shown.
    pub(super) fn active_view(&self) -> Option<Entity<TerminalView>> {
        let tab = self.tabs.active().filter(|_| !self.at_home)?;
        Some(tab.panes.focused_content().clone())
    }

    /// The cells the panes of a tab share.
    pub(super) fn room(&self, cx: &App) -> TerminalSize {
        let Some(bounds) = self.area.bounds.get() else {
            return TerminalSize::new(80, 24);
        };
        let cell = self
            .active_view()
            .and_then(|view| view.read(cx).cell_width())
            .unwrap_or(CELL_WIDTH);
        // The smallest pane, of 20 columns and 5 rows, must hold them within
        // its edges: each cell is counted that much larger. Truncation is the
        // intent: only whole cells count.
        TerminalSize::new(
            (f32::from(bounds.size.width) / (cell + SIDES / 20.0)) as u16,
            (f32::from(bounds.size.height) / (appearance::line_height(cx) + ENDS / 5.0)) as u16,
        )
    }

    /// Has the window follow a terminal.
    fn watch(&mut self, view: &Entity<TerminalView>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(view, window, |main, view, event, window, cx| match event {
            // The window looks at what it shows when it is drawn.
            TerminalViewEvent::Unseen => cx.notify(),
            TerminalViewEvent::Changed => {
                main.offer_tabs(cx);
                main.refresh_sync(cx);
            }
            TerminalViewEvent::Typed(typed) => {
                main.typed(view, typed.clone(), window, cx);
            }
            TerminalViewEvent::Reconnect => main.reconnect(view, window, cx),
            TerminalViewEvent::AgentTrust(panes) => {
                main.ask_agent_trust(panes.clone(), window, cx);
            }
            TerminalViewEvent::CommandSettings => {
                main.open_settings(Start::Category(Category::Terminal), window, cx);
            }
            TerminalViewEvent::FillEach => main.fill_each(view, cx),
            TerminalViewEvent::AddSudoPassword(account) => {
                main.write_password(None, Some(account), window, cx);
            }
            TerminalViewEvent::Focused => {
                for tab in main.tabs.iter_mut() {
                    if let Some(pane) = tab.panes.find(|own| own == view) {
                        tab.panes.focus(pane);
                    }
                }
                main.follow_files(cx);
                cx.notify();
            }
            TerminalViewEvent::Settled => {
                main.openings.settled(&view.entity_id());
                main.start_openings(window, cx);
                main.refresh_sync(cx);
            }
            TerminalViewEvent::Finished => main.close_view(view, window, cx),
            TerminalViewEvent::AskEditWay { edit, name } => {
                main.ask_edit_way(view.clone(), *edit, name, window, cx);
            }
        })
        .detach();
    }

    /// A terminal of this computer.
    pub(super) fn local_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let language = cx.global::<Preferences>().language;
        let name = language.text(Text::LocalTerminal).to_owned();
        // The size is corrected as soon as the terminal is drawn.
        let mut shell = LocalShell::default();
        if cx.global::<Preferences>().settings.signals_local_commands()
            && let Some(folder) = preferences::folder()
        {
            shell = shell.signalling_commands(folder.join("shell"));
        }
        let session = spawn_local(&shell, TerminalSize::new(80, 24));
        let (session, failure) = match session {
            Ok(session) => (Some(session), None),
            Err(error) => (None, Some(language.cannot_start(&error.to_string()))),
        };
        let view = cx.new(|cx| TerminalView::new(name, Origin::Local, session, window, cx));
        if let Some(failure) = failure {
            view.update(cx, |view, cx| view.announce(&failure, cx));
        }
        self.watch(&view, window, cx);
        view
    }

    /// A terminal that only says why a server is not opened.
    pub(super) fn refusal_view(
        &mut self,
        name: String,
        origin: Origin,
        problem: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let view = cx.new(|cx| TerminalView::new(name, origin, None, window, cx));
        view.update(cx, |view, cx| view.announce(problem, cx));
        self.watch(&view, window, cx);
        view
    }

    /// What it takes to connect to a destination, with what the inventory says
    /// of it, or what prevents it.
    pub(super) fn connection(
        &self,
        typed: &Destination,
        cx: &App,
    ) -> Result<(SshRequest, Opening), String> {
        let opening = servers::defaults(cx).and_then(|defaults| {
            destination_as(
                &typed.server,
                &typed.jumps,
                &typed.key,
                typed.identity.as_deref(),
                &defaults,
            )
        });
        let language = cx.global::<Preferences>().language;
        let (opening, known_hosts) = match (opening, preferences::known_hosts()) {
            (Ok(opening), Some(known_hosts)) => (opening, known_hosts),
            (opening, _) => {
                return Err(opening.map_or_else(
                    |error| language.route_error(&error),
                    |_| language.text(Text::NoHomeFolder).to_owned(),
                ));
            }
        };
        let mut request = SshRequest::new(opening.route.clone(), known_hosts);
        request.summary = opening.summary;
        request.script.clone_from(&opening.script);
        request.tmux_session.clone_from(&opening.tmux_session);
        request.env.clone_from(&opening.env);
        request.proxy.clone_from(&opening.proxy);
        request.vault = Some(cx.global::<Secrets>().vault.clone());
        request.ticket_cache = cx.global::<Tickets>().preferences.cache.clone();
        request.kept_passwords = self.kept_passwords.clone();
        Ok((request, opening))
    }

    /// A terminal for a destination, whose connection waits to be started, or
    /// what prevents it.
    pub(super) fn server_view(
        &mut self,
        typed: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<TerminalView>, String> {
        let (request, opening) = self.connection(&typed, cx)?;
        let language = cx.global::<Preferences>().language;
        let Opening {
            route,
            alert,
            server,
            sensitive,
            summary: _,
            script: _,
            tmux_session: _,
            fill_passwords,
            record,
            proxy: _,
            env: _,
            identity,
            offered: _,
            missing_identity,
        } = opening;
        let name = route
            .last()
            .map(|hop| hop.alias.clone().unwrap_or_else(|| hop.account()))
            .unwrap_or_else(|| typed.server.clone());
        // Which identity a session was opened with is on its tab.
        let name = match &identity {
            Some(identity) => format!("{name} · {identity}"),
            None => name,
        };
        // What the configuration asks and SGKterm does not do is said.
        let mut notes: Vec<String> = route
            .iter()
            .filter(|hop| !hop.ignored.is_empty())
            .map(|hop| {
                let server = hop.alias.clone().unwrap_or_else(|| hop.account());
                language.ignored_options(&server, &hop.ignored)
            })
            .collect();
        // A default identity that cannot serve is not hidden.
        if let Some(missing) = &missing_identity {
            notes.push(language.identity_missing(missing));
        }
        let origin = Origin::Remote {
            typed: typed.clone(),
            server,
        };
        let view = cx.new(|cx| TerminalView::new(name, origin, None, window, cx));
        view.update(cx, |view, cx| {
            view.alert = alert;
            view.sensitive = sensitive;
            view.fill_passwords = fill_passwords;
            view.record = record;
            view.remember_once_connected(typed);
            view.connect_later(request);
            for note in notes {
                view.note(&note, cx);
            }
        });
        self.watch(&view, window, cx);
        Ok(view)
    }

    /// Opens again the session of a pane that ended, in its turn.
    pub(super) fn reconnect(
        &mut self,
        view: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view.update(cx, |view, cx| view.reconnect(cx)) {
            self.queue(std::slice::from_ref(view), window, cx);
        }
    }

    /// Has the connections of new panes open in turn. Those that call for a
    /// Kerberos ticket there is none of wait for the user to say first.
    pub(super) fn queue(
        &mut self,
        views: &[Entity<TerminalView>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Tickets>().status.holds(SystemTime::now()) {
            return self.queue_now(views, window, cx);
        }
        let directory = cx.global::<Servers>().inventory.keys();
        let (waiting, ready): (Vec<_>, Vec<_>) = views
            .iter()
            .cloned()
            .partition(|view| view.read(cx).needs_ticket(&directory));
        self.queue_now(&ready, window, cx);
        if !waiting.is_empty() {
            self.hold(waiting, window, cx);
        }
    }

    /// Keeps connections until the ticket they call for is there, or done
    /// without.
    fn hold(
        &mut self,
        views: Vec<Entity<TerminalView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = cx
            .global::<Preferences>()
            .language
            .text(Text::WaitingForTicket);
        for view in &views {
            view.update(cx, |view, cx| view.note(waiting, cx));
        }
        self.held.extend(views);
        // What was last seen may be old: nothing is asked before looking again.
        let look = tickets::look(cx);
        let requests: Vec<_> = self
            .held
            .iter()
            .filter_map(|view| Some((view.clone(), view.read(cx).waiting_request()?)))
            .collect();
        cx.spawn_in(window, async move |main, cx| {
            look.await;
            // Looked for together: a password is not asked for a server that
            // does not answer.
            let probes: Vec<_> = requests
                .into_iter()
                .map(|(view, request)| {
                    let probe = cx.background_executor().spawn(async move {
                        let server = request.route.first().map(|hop| hop.address.to_string());
                        (!answers(&request)).then_some(server).flatten()
                    });
                    (view, probe)
                })
                .collect();
            let mut silent = Vec::new();
            for (view, probe) in probes {
                if let Some(server) = probe.await {
                    silent.push((view, server));
                }
            }
            let _ = main.update_in(cx, |main, window, cx| {
                main.drop_silent(silent, window, cx);
                main.ask_for_held(window, cx);
            });
        })
        .detach();
    }

    /// Leaves unopened the connections kept whose server does not answer. With a
    /// ticket there meanwhile, they go on with the others.
    fn drop_silent(
        &mut self,
        silent: Vec<(Entity<TerminalView>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Tickets>().status.holds(SystemTime::now()) {
            return;
        }
        let language = cx.global::<Preferences>().language;
        for (view, server) in silent {
            let Some(rank) = self.held.iter().position(|held| *held == view) else {
                continue;
            };
            self.held.remove(rank);
            let why = language.unanswered(&server);
            view.update(cx, |view, cx| view.not_connected(&why, cx));
        }
        // None is left to ask a ticket for.
        if self.held.is_empty() && self.held_dialog.take().is_some() {
            self.dismiss(window, cx);
        }
    }

    /// Asks for the ticket the connections kept call for.
    fn ask_for_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_empty() {
            return;
        }
        if cx.global::<Tickets>().status.holds(SystemTime::now()) {
            return self.release_held(window, cx);
        }
        let shown = matches!((&self.overlay, &self.held_dialog),
            (Some(Overlay::Ticket(shown)), Some(held)) if shown == held);
        if !shown {
            self.show_ticket(window, cx);
        }
        let Some(Overlay::Ticket(dialog)) = &self.overlay else {
            return self.give_up_held(cx);
        };
        let (language, count) = (cx.global::<Preferences>().language, self.held.len());
        dialog.update(cx, |view, cx| {
            view.dialog.holding(language, count);
            cx.notify();
        });
        self.held_dialog = Some(dialog.clone());
    }

    /// Opens the connections kept, with the ticket there is now.
    pub(super) fn release_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.held_dialog = None;
        let mut views = std::mem::take(&mut self.held);
        // A pane closed meanwhile is left alone.
        views.retain(|view| {
            self.tabs
                .iter()
                .flat_map(Tab::views)
                .any(|own| own == *view)
        });
        for view in &views {
            let Origin::Remote { typed, .. } = view.read(cx).origin.clone() else {
                continue;
            };
            // Made again: the account and the cache may follow the new ticket.
            if let Ok((request, _)) = self.connection(&typed, cx) {
                view.update(cx, |view, _| view.connect_later(request));
            }
        }
        self.queue_now(&views, window, cx);
    }

    /// Leaves unopened the connections kept.
    pub(super) fn give_up_held(&mut self, cx: &mut Context<Self>) {
        self.held_dialog = None;
        let why = cx
            .global::<Preferences>()
            .language
            .text(Text::TicketNotObtained);
        for view in std::mem::take(&mut self.held) {
            view.update(cx, |view, cx| view.not_connected(why, cx));
        }
    }

    /// Has connections open in turn.
    fn queue_now(
        &mut self,
        views: &[Entity<TerminalView>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for view in views {
            if view.read(cx).is_live() {
                self.openings.queue(view.entity_id());
            }
        }
        self.start_openings(window, cx);
        let waiting = cx
            .global::<Preferences>()
            .language
            .text(Text::WaitingToConnect);
        for view in views {
            if self.openings.is_waiting(&view.entity_id()) {
                view.update(cx, |view, cx| view.note(waiting, cx));
            }
        }
    }

    /// Starts the connections whose turn has come.
    fn start_openings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for id in self.openings.start() {
            let view = self
                .tabs
                .iter()
                .flat_map(Tab::views)
                .find(|view| view.entity_id() == id);
            match view {
                Some(view) => view.update(cx, |view, cx| view.start(window, cx)),
                None => self.openings.settled(&id),
            }
        }
    }

    /// A local terminal in a new tab.
    pub(super) fn open_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.local_view(window, cx);
        self.add_tab(Tab::of(view), window, cx);
    }

    pub(super) fn add_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.at_home = false;
        self.tabs.open(tab);
        self.focus_active(window, cx);
    }

    fn refused(refusal: Refusal, cx: &App) -> String {
        let language = cx.global::<Preferences>().language;
        language
            .text(match refusal {
                Refusal::TooSmall => Text::NoRoomForPane,
                Refusal::Full => Text::TooManyPanes,
                Refusal::Gone => Text::PaneGone,
            })
            .to_owned()
    }

    /// Connects to a destination, or says what prevents it.
    pub(super) fn open_destination(
        &mut self,
        typed: Destination,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let view = self.server_view(typed, window, cx)?;
        // An empty pane waits for the server chosen, however it was chosen.
        if let Some(empty) = self.empty_pane(cx) {
            self.fill(&empty, &Arrangement::new(view.clone()), window, cx)?;
            self.at_home = false;
            self.focus_active(window, cx);
            self.queue(&[view], window, cx);
            return Ok(());
        }
        match place {
            Place::NewTab => {
                self.overlay = None;
                self.add_tab(Tab::of(view.clone()), window, cx);
            }
            Place::Beside => {
                let room = self.room(cx);
                let Some(tab) = self.tabs.active_mut() else {
                    return Ok(());
                };
                tab.panes
                    .beside(view.clone(), room)
                    .map_err(|refusal| Self::refused(refusal, cx))?;
                self.overlay = None;
                self.at_home = false;
                self.focus_active(window, cx);
            }
        }
        self.queue(&[view], window, cx);
        Ok(())
    }

    /// Opens the servers chosen in the inventory, together when there are
    /// several, or says what prevents it. A server that cannot be opened gets a
    /// pane saying why.
    pub(super) fn open_servers(
        &mut self,
        mut chosen: Vec<String>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let typed = |server: &str| Destination::new(server, "", "");
        if chosen.len() <= 1 {
            return match chosen.pop() {
                Some(server) => self.open_destination(typed(&server), place, window, cx),
                None => Ok(()),
            };
        }
        let count = chosen.len();
        let room = self.room(cx);
        let language = cx.global::<Preferences>().language;
        let empty = self.empty_pane(cx);
        // Whether they fit is known before anything is made.
        let beside = match place {
            _ if empty.is_some() => {
                if count > Arrangement::<()>::LIMIT {
                    return Err(Self::refused(Refusal::Full, cx));
                }
                None
            }
            Place::NewTab => {
                if count > Arrangement::<()>::LIMIT {
                    return Err(Self::refused(Refusal::Full, cx));
                }
                if !Arrangement::<()>::grid_fits(count, room) {
                    return Err(language.too_small_for(count));
                }
                None
            }
            Place::Beside => {
                let Some(tab) = self.tabs.active() else {
                    return Ok(());
                };
                let mut trial = tab.panes.clone();
                let first = trial.focused_content().clone();
                for _ in 0..count {
                    trial
                        .add(first.clone(), room)
                        .map_err(|refusal| Self::refused(refusal, cx))?;
                }
                Some(())
            }
        };
        let views = self.server_views(&chosen, window, cx);
        if let Some(empty) = empty {
            if let Some(panes) = Arrangement::grid(views.clone(), room) {
                self.fill(&empty, &panes, window, cx)?;
                self.queue(&views, window, cx);
            }
            return Ok(());
        }
        self.overlay = None;
        if beside.is_none() {
            if let Some(panes) = Arrangement::grid(views.clone(), room) {
                self.add_tab(Tab::holding(panes), window, cx);
            }
        } else if let Some(tab) = self.tabs.active_mut() {
            for view in &views {
                // Tried just above with as many.
                let _ = tab.panes.add(view.clone(), room);
            }
            self.focus_active(window, cx);
        }
        self.queue(&views, window, cx);
        Ok(())
    }

    /// A terminal for each server, whose connection waits to be started. A
    /// server that cannot be opened gets a pane saying why.
    pub(super) fn server_views(
        &mut self,
        servers: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Entity<TerminalView>> {
        let typed = |server: &str| Destination::new(server, "", "");
        servers
            .iter()
            .map(|server| {
                self.server_view(typed(server), window, cx)
                    .unwrap_or_else(|problem| {
                        let origin = Origin::Remote {
                            typed: typed(server),
                            server: None,
                        };
                        self.refusal_view(server.clone(), origin, &problem, window, cx)
                    })
            })
            .collect()
    }

    /// Divides the focused pane. The new one stays empty, offering what may be
    /// put in it.
    pub(super) fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.empty_pane(cx).is_some() {
            return;
        }
        let Some(focused) = self.active_view() else {
            return;
        };
        let room = self.room(cx);
        // Nothing is made that would not be shown.
        let refusal = self.tabs.active().and_then(|tab| {
            let mut trial = tab.panes.clone();
            trial.split(axis, focused.clone(), room).err()
        });
        if let Some(refusal) = refusal {
            let message = Self::refused(refusal, cx);
            focused.update(cx, |view, cx| view.note(&message, cx));
            return;
        }
        let view = self.empty_view(&focused, window, cx);
        if let Some(tab) = self.tabs.active_mut() {
            // Tried just above.
            let _ = tab.panes.split(axis, view, room);
        }
        self.focus_active(window, cx);
    }

    /// The pane of the tab shown that has the keyboard, when it holds nothing.
    pub(super) fn empty_pane(&self, cx: &App) -> Option<Entity<TerminalView>> {
        // Also from the home page, where it was asked what to hold.
        self.tabs
            .active()
            .map(|tab| tab.panes.focused_content().clone())
            .filter(|view| view.read(cx).is_empty_pane())
    }

    /// A local terminal where the keyboard waits for something, or in a new tab.
    pub(super) fn open_local_or_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(empty) = self.empty_pane(cx) else {
            return self.open_local(window, cx);
        };
        let view = self.local_view(window, cx);
        self.at_home = false;
        match self.fill(&empty, &Arrangement::new(view), window, cx) {
            Ok(()) => self.focus_active(window, cx),
            Err(problem) => empty.update(cx, |empty, cx| empty.note(&problem, cx)),
        }
    }

    /// A pane holding nothing yet, which offers among others to open again what
    /// `divided` holds.
    fn empty_view(
        &mut self,
        divided: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalView> {
        let language = cx.global::<Preferences>().language;
        let divided = divided.read(cx);
        let origin = divided.origin.clone();
        let again = (origin != Origin::Local).then(|| divided.name().to_owned());
        // The tabs offered are set when the window next gives the keyboard.
        let chooser = PaneChooser::new(language, again.as_deref(), &[]);
        let chooser = cx.new(|cx| ChooserView::new(chooser, cx));
        let name = language.text(Text::NewPane).to_owned();
        let view = cx.new(|cx| TerminalView::new(name, Origin::Local, None, window, cx));
        view.update(cx, |view, _| view.leave_empty(chooser.clone()));
        let target = view.downgrade();
        cx.subscribe_in(&chooser, window, move |main, _, event, window, cx| {
            let Some(target) = target.upgrade() else {
                return;
            };
            match event {
                ChooserEvent::Chosen(choice) => {
                    main.put(*choice, &target, &origin, window, cx);
                }
                ChooserEvent::Closed => main.give_up(&target, window, cx),
            }
        })
        .detach();
        self.watch(&view, window, cx);
        view
    }

    /// Removes an empty pane given up with Escape, unless it is all that is
    /// left: one key must not close the window.
    fn give_up(
        &mut self,
        empty: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alone =
            self.tabs.len() == 1 && self.tabs.active().is_some_and(|tab| tab.panes.len() == 1);
        if !alone {
            self.close_view(empty, window, cx);
        }
    }

    /// Does what was chosen for an empty pane.
    fn put(
        &mut self,
        choice: PaneChoice,
        target: &Entity<TerminalView>,
        divided: &Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        // The lists opened next fill the pane that has the keyboard.
        self.focus_pane(target, window, cx);
        let view = match choice {
            PaneChoice::Again => self.reopened(divided.clone(), window, cx),
            PaneChoice::Local => self.local_view(window, cx),
            // The palette finds a server without leaving the pane: a server chosen
            // there opens in the pane that waits.
            PaneChoice::Palette => return self.toggle_palette(window, cx),
            PaneChoice::QuickConnect => return self.ask_destination(window, cx),
            PaneChoice::Tab(tab) => return self.move_into(tab, Spot::Fill(target), window, cx),
        };
        match self.fill(target, &Arrangement::new(view.clone()), window, cx) {
            Ok(()) => self.queue(&[view], window, cx),
            Err(problem) => target.update(cx, |target, cx| target.note(&problem, cx)),
        }
    }

    /// Brings the application forward on the pane a notification was about,
    /// if it is still there.
    /// Says, in the terminal in use, that the system refuses notifications.
    /// False when there is none to say it in.
    pub(super) fn say_notifications_refused(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_view() else {
            return false;
        };
        let language = cx.global::<Preferences>().language;
        view.update(cx, |view, cx| {
            view.note(language.text(Text::NotificationsRefused), cx);
        });
        true
    }

    pub(super) fn show_notified(&mut self, tag: u64, window: &mut Window, cx: &mut Context<Self>) {
        cx.activate(true);
        window.activate_window();
        let view = self
            .tabs
            .iter()
            .flat_map(|tab| tab.views())
            .find(|view| view.entity_id().as_u64() == tag);
        if let Some(view) = view
            && self.overlay.is_none()
        {
            self.at_home = false;
            self.focus_pane(&view, window, cx);
            cx.notify();
        }
    }

    /// Shows the tab of a pane and gives that pane the keyboard.
    fn focus_pane(
        &mut self,
        view: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.tabs.iter().enumerate().find_map(|(rank, tab)| {
            let pane = tab.panes.find(|own| own == view)?;
            Some((rank, pane))
        });
        let Some((rank, pane)) = found else {
            return;
        };
        self.tabs.select(rank);
        if let Some(tab) = self.tabs.active_mut() {
            tab.panes.focus(pane);
        }
        self.focus_active(window, cx);
    }

    /// Puts panes in the place of an empty one, in the tab shown.
    fn fill(
        &mut self,
        empty: &Entity<TerminalView>,
        panes: &Arrangement<Entity<TerminalView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let room = self.room(cx);
        let tab = self
            .tabs
            .active_mut()
            .ok_or_else(|| Self::refused(Refusal::Gone, cx))?;
        let pane = tab.panes.find(|own| own == empty);
        pane.ok_or(Refusal::Gone)
            .and_then(|pane| tab.panes.fill(pane, panes, room))
            .map_err(|refusal| Self::refused(refusal, cx))?;
        self.overlay = None;
        self.focus_active(window, cx);
        Ok(())
    }

    /// Moves the panes of a tab, whose sessions go on, to a place in the tab
    /// shown.
    pub(super) fn move_into(
        &mut self,
        tab: u64,
        spot: Spot<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rank = self.tabs.iter().position(|own| own.id == tab);
        // A tab is not moved into itself.
        let Some(rank) = rank.filter(|&rank| rank != self.tabs.active_index()) else {
            return;
        };
        let Some(moved) = self.tabs.iter().nth(rank).map(|tab| tab.panes.clone()) else {
            return;
        };
        let done = match spot {
            Spot::Fill(empty) => self.fill(empty, &moved, window, cx),
            Spot::Beside(pane, side) => {
                let room = self.room(cx);
                self.tabs
                    .active_mut()
                    .map_or(Err(Refusal::Gone), |tab| {
                        tab.panes.join(pane, side, &moved, room)
                    })
                    .map_err(|refusal| Self::refused(refusal, cx))
            }
        };
        match done {
            Ok(()) => {
                // Its panes are now elsewhere: only the tab goes.
                self.tabs.close(rank);
                self.focus_active(window, cx);
            }
            Err(problem) => {
                if let Some(view) = self.active_view() {
                    view.update(cx, |view, cx| view.note(&problem, cx));
                }
            }
        }
    }

    /// Tells each empty pane which tabs it may take.
    pub(super) fn offer_tabs(&mut self, cx: &mut Context<Self>) {
        let names: Vec<(u64, String)> = self
            .tabs
            .iter()
            .map(|tab| (tab.id, tab.title(cx)))
            .collect();
        let choosers: Vec<(u64, Entity<ChooserView>)> = self
            .tabs
            .iter()
            .flat_map(|tab| {
                tab.views()
                    .into_iter()
                    .filter_map(|view| view.read(cx).chooser().cloned())
                    .map(|chooser| (tab.id, chooser))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (own, chooser) in choosers {
            let others: Vec<(u64, String)> =
                names.iter().filter(|(id, _)| *id != own).cloned().collect();
            chooser.update(cx, |chooser, cx| chooser.offer(&others, cx));
        }
    }

    /// Gives the focused pane a tab of its own, beside the one it leaves. Its
    /// session goes on. A pane alone, or holding nothing, stays.
    pub(super) fn pane_to_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.at_home || self.empty_pane(cx).is_some() {
            return;
        }
        let room = self.room(cx);
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let focused = tab.panes.focused();
        // The last pane is not closed.
        if let Some(view) = tab.panes.close(focused, room) {
            // It keeps the keyboard, so nothing else would close its menu.
            view.update(cx, |view, _| view.close_menu());
            self.tabs.open_next(Tab::of(view));
            self.focus_active(window, cx);
        }
    }

    /// Tells each terminal of the tab shown whether it shares it.
    pub(super) fn tell_shared(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let shared = tab.panes.len() > 1;
        let agent_tab = tab
            .views()
            .iter()
            .map(|view| view.read(cx))
            .filter(|view| !view.is_empty_pane())
            .all(|view| view.agent_number.is_some());
        for view in tab.views() {
            view.update(cx, |view, _| {
                view.shared = shared;
                view.agent_tab = agent_tab;
            });
        }
    }

    /// Gives every pane of the tab shown as much room as the others.
    pub(super) fn balance_panes(&mut self, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.at_home {
            return;
        }
        let room = self.room(cx);
        if let Some(tab) = self.tabs.active_mut()
            && !tab.panes.balance(room)
        {
            self.note_active(Text::NoRoomToBalance, cx);
        }
        cx.notify();
    }

    /// Gives the keyboard to a neighbouring pane.
    pub(super) fn walk(&mut self, towards: Direction, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.at_home {
            return;
        }
        if let Some(tab) = self.tabs.active_mut()
            && tab.panes.focus_towards(towards)
        {
            self.focus_active(window, cx);
        }
    }

    /// Whether a terminal of the window would cut a transfer short if it ended.
    fn is_transferring(&self, cx: &App) -> bool {
        self.tabs
            .iter()
            .flat_map(|tab| tab.views())
            .any(|view| view.read(cx).is_transferring())
    }

    /// Whether the window may close: not while files are being moved, unless
    /// the user says so, which is asked.
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.leaving || !self.is_transferring(cx) {
            return true;
        }
        self.ask_to_leave(false, window, cx);
        false
    }

    /// Asks before the application ends, when that would cut a transfer short;
    /// says whether it asked. `quit` says it is the application that ends, the
    /// window only otherwise.
    pub(crate) fn ask_to_leave(
        &mut self,
        quit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_transferring(cx) {
            return false;
        }
        if self.overlay.is_none() {
            let language = cx.global::<Preferences>().language;
            let dialog = cx.new(|cx| DialogView::new(Dialog::quit_transfers(language), cx));
            cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
                let DialogEvent::Chosen(role) = event;
                main.dismiss(window, cx);
                if *role != Role::Accept {
                    return;
                }
                main.leaving = true;
                if quit {
                    cx.quit();
                } else {
                    window.remove_window();
                }
            })
            .detach();
            self.show(Overlay::CloseTab(dialog), window, cx);
        }
        window.activate_window();
        true
    }

    pub(super) fn close_focused_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        // From the home page: back to the tab left, or out of the window.
        if self.at_home {
            if self.tabs.is_empty() {
                window.remove_window();
            } else {
                self.leave_home(window, cx);
            }
            return;
        }
        let Some(view) = self.active_view() else {
            return;
        };
        if !view.read(cx).is_transferring() {
            let views = vec![view.clone()];
            self.close_asking_tmux(views, window, cx, move |main, window, cx| {
                main.close_view(&view, window, cx);
            });
            return;
        }
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::cut_transfers(language), cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if *role == Role::Accept {
                main.close_view(&view, window, cx);
            }
        })
        .detach();
        self.show(Overlay::CloseTab(dialog), window, cx);
    }

    /// Asks how a file edited is to be written back to its server.
    fn ask_edit_way(
        &mut self,
        view: Entity<TerminalView>,
        edit: u64,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Asked again once what is on screen is answered.
        if self.overlay.is_some() {
            view.update(cx, |view, cx| view.choose_edit_way(edit, None, cx));
            return;
        }
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::edit_way(language, name), cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let way = match role {
                Role::Accept => Some(Way::Rename),
                Role::Apart => Some(Way::InPlace),
                _ => None,
            };
            main.dismiss(window, cx);
            view.update(cx, |view, cx| view.choose_edit_way(edit, way, cx));
        })
        .detach();
        self.show(Overlay::CloseTab(dialog), window, cx);
    }

    /// Removes the pane of a terminal, and its tab with the last one.
    fn close_view(
        &mut self,
        view: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.tabs.iter().enumerate().find_map(|(rank, tab)| {
            let pane = tab.panes.find(|own| own == view)?;
            Some((rank, pane, tab.panes.len()))
        });
        let Some((rank, pane, panes)) = found else {
            return;
        };
        if panes == 1 {
            self.close_tab(rank, window, cx);
            return;
        }
        let active = rank == self.tabs.active_index();
        let room = self.room(cx);
        if let Some(tab) = self.tabs.iter_mut().nth(rank) {
            tab.panes.close(pane, room);
        }
        self.openings.settled(&view.entity_id());
        self.start_openings(window, cx);
        // A hidden tab must not take the keyboard.
        if active {
            self.focus_active(window, cx);
        } else {
            self.refresh_sync(cx);
        }
    }

    /// Closes a tab, after asking when it ends several sessions or cuts
    /// transfers short.
    pub(super) fn ask_to_close_tab(
        &mut self,
        rank: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.previewing(cx) {
            return;
        }
        let Some(tab) = self.tabs.iter().nth(rank) else {
            return;
        };
        let views = tab.views();
        let live = views.iter().filter(|view| view.read(cx).is_live()).count();
        let cuts = views.iter().any(|view| view.read(cx).is_transferring());
        if !cuts && (views.len() < 2 || live < 2) {
            self.close_tab_asking_tmux(views, window, cx);
            return;
        }
        let language = cx.global::<Preferences>().language;
        let asked = if cuts {
            Dialog::cut_transfers(language)
        } else {
            Dialog::close_tab(language, live)
        };
        let dialog = cx.new(|cx| DialogView::new(asked, cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role == Role::Accept {
                main.overlay = None;
                main.close_tab_asking_tmux(views.clone(), window, cx);
                return;
            }
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::CloseTab(dialog), window, cx);
    }

    /// Closes the tab that holds `views`, after asking what to do with the
    /// `tmux` sessions they keep on their servers. The tab may have moved or
    /// gone meanwhile.
    fn close_tab_asking_tmux(
        &mut self,
        views: Vec<Entity<TerminalView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = views.clone();
        self.close_asking_tmux(views, window, cx, move |main, window, cx| {
            let rank = main
                .tabs
                .iter()
                .position(|tab| tab.views().iter().any(|view| held.contains(view)));
            if let Some(rank) = rank {
                main.close_tab(rank, window, cx);
            }
        });
    }

    /// Does `then` once the user said what to do with the `tmux` sessions that
    /// `views` keep on their servers, when there are any: end them, keep them
    /// (the default), or give up, which does nothing.
    fn close_asking_tmux(
        &mut self,
        views: Vec<Entity<TerminalView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let resuming: Vec<_> = views
            .into_iter()
            .filter(|view| view.read(cx).resumes_tmux())
            .collect();
        if resuming.is_empty() {
            then(self, window, cx);
            return;
        }
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::end_tmux(language, resuming.len()), cx));
        let mut then = Some(then);
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if !matches!(role, Role::Accept | Role::Apart) {
                return;
            }
            if *role == Role::Accept {
                for view in &resuming {
                    view.read(cx).end_tmux_on_close();
                }
            }
            if let Some(then) = then.take() {
                then(main, window, cx);
            }
        })
        .detach();
        self.show(Overlay::CloseTab(dialog), window, cx);
    }

    fn close_tab(&mut self, rank: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.close(rank) else {
            return;
        };
        for view in tab.views() {
            self.openings.settled(&view.entity_id());
        }
        if self.tabs.is_empty() {
            self.start_openings(window, cx);
            self.show_servers(window, cx);
            return;
        }
        self.start_openings(window, cx);
        self.focus_active(window, cx);
    }

    /// The warning of the session of a tab of one pane, across the window above
    /// it. Several panes each carry their own.
    pub(super) fn band(&self, cx: &App) -> Option<AnyElement> {
        let tab = self.tabs.active().filter(|tab| tab.panes.len() == 1)?;
        let view = tab.panes.focused_content().read(cx);
        let alert = view.alert.as_ref()?;
        Some(band(alert, view.title(), cx)?.into_any_element())
    }

    fn drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.area.dragged = None;
        }
        let (Some(id), Some(bounds)) = (self.area.dragged.clone(), self.area.bounds.get()) else {
            return;
        };
        let room = self.room(cx);
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let Some(divider) = tab.panes.dividers().into_iter().find(|d| d.id == id) else {
            return;
        };
        let offset = event.position - bounds.origin;
        let position = match divider.axis {
            Axis::Columns => f32::from(offset.x) / f32::from(bounds.size.width),
            Axis::Rows => f32::from(offset.y) / f32::from(bounds.size.height),
        };
        tab.panes.move_divider(&id, position, room);
        cx.notify();
    }

    /// Notes the room the panes have, whether or not they are drawn in it.
    pub(super) fn measure(&self) -> impl IntoElement + use<> {
        let drawn = Rc::clone(&self.area.bounds);
        canvas(
            move |bounds, _, _| drawn.set(Some(bounds)),
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The panes of the tab shown, with what can be dragged between them.
    pub(super) fn panes(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.tabs.active()?;
        let theme = appearance::interface(window.appearance(), cx);
        let ring = appearance::colour(theme.focus_ring());
        let line = appearance::colour(theme.chrome);

        let several = tab.panes.len() > 1;
        let panes: Vec<_> = tab
            .panes
            .areas()
            .into_iter()
            .filter_map(|(id, area)| {
                let view = tab.panes.get(id)?;
                let shown = view.read(cx);
                let warning = shown
                    .alert
                    .as_ref()
                    .filter(|_| several)
                    .and_then(|alert| band(alert, shown.title(), cx));
                let focused = id == tab.panes.focused();
                Some(
                    div()
                        .absolute()
                        .left(relative(area.x))
                        .top(relative(area.y))
                        .w(relative(area.width))
                        .h(relative(area.height))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .when(several, |pane| {
                            pane.border_1()
                                .border_color(if focused { ring } else { line })
                        })
                        .children(warning)
                        .child(div().flex_1().min_h_0().child(view.clone())),
                )
            })
            .collect();
        let grips: Vec<_> = tab
            .panes
            .dividers()
            .into_iter()
            .enumerate()
            .map(|(rank, divider)| {
                let id = divider.id.clone();
                let grip = div().id(("divider", rank)).absolute().occlude();
                let grip = match divider.axis {
                    Axis::Columns => grip
                        .left(relative(divider.position))
                        .ml(px(-GRIP / 2.0))
                        .w(px(GRIP))
                        .top(relative(divider.span.y))
                        .h(relative(divider.span.height))
                        .cursor(CursorStyle::ResizeLeftRight),
                    Axis::Rows => grip
                        .top(relative(divider.position))
                        .mt(px(-GRIP / 2.0))
                        .h(px(GRIP))
                        .left(relative(divider.span.x))
                        .w(relative(divider.span.width))
                        .cursor(CursorStyle::ResizeUpDown),
                };
                grip.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |main, _, window, cx| {
                        // The terminals keep the keyboard.
                        window.prevent_default();
                        cx.stop_propagation();
                        main.area.dragged = Some(id.clone());
                    }),
                )
            })
            .collect();
        Some(
            div()
                .relative()
                .size_full()
                .children(panes)
                .children(grips)
                .children(self.drop_zone(&theme, cx))
                .on_mouse_move(cx.listener(Self::drag))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|main, _, _, _| main.area.dragged = None),
                )
                .into_any_element(),
        )
    }
}
