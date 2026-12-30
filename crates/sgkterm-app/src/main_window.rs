// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The main window: its tabs.

use crate::file_window;
use std::{env, path::PathBuf, time::SystemTime};

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, PathPromptOptions,
    SharedString, Window, div, prelude::*, px,
};
use sgkterm_core::{
    arrangement::{Axis, Direction},
    browser::{BrowserAction, TileKind},
    bundle::Bundle,
    dialog::{Dialog, ExchangeStep, Role, Target},
    i18n::Text,
    instance,
    kerberos::{self, LoginError, TicketCache},
    key_files,
    openings::{GroupOpening, MOST_AT_ONCE, Openings, group_opening},
    origin::Origin,
    recent::{self, Destination},
    settings_page::Category,
    side::{Side, offers_files},
    ssh::{PasswordTurns, Secret},
    tabs::{self, Tabs},
    ticket::{TicketPreferences, TicketStatus},
    updates,
    vault::SharedVault,
    vault::{SecretId, VaultState},
};

use crate::{
    Preferences,
    actions::{
        About, BalancePanes, ChangeMasterPassword, ChooseFont, ChooseTheme, ClosePane, CloseTab,
        CloseWindow, CopyData, Diagnose, Keys, LockVault, MachineSummary, Minimize, NewTab,
        NextTab, PaneDown, PaneLeft, PaneRight, PaneToTab, PaneUp, PreviousTab, QuickConnect,
        Reconnect, ReplaceVault, SaveWorkspace, SelectionToAgent, ShareTabWithAgent,
        ShareWithAgent, ShowFiles, ShowKerberos, ShowKeys, ShowPalette, ShowServers, ShowSettings,
        ShowShortcuts, ShowSnippets, ShowTicket, ShowTunnels, ShowVault, ShowWorkspaces,
        SplitColumns, SplitRows, Synchronise, TextLarger, TextSmaller, TextUsual, ToggleFullScreen,
        TogglePane, ToggleSync, Zoom,
    },
    appearance::{self, Themes},
    diagnosis_view::{DiagnosisEvent, DiagnosisView},
    dialog_view::{DialogEvent, DialogView},
    group_run_view::GroupRunView,
    inventory_view::{InventoryEvent, InventoryView},
    palette_view::PaletteView,
    panel_view::{self, PanelEvent, PanelKind, PanelView},
    preferences::{self, EDITION},
    secrets::{self, Secrets},
    servers::{self, Servers},
    settings_view::{SettingsView, Start},
    terminal_view::TerminalView,
    text_menu::{self, TextMenu},
    tickets::{self, Tickets},
    updater::Updates,
    vault_view::{GateEvent, VaultGate},
};

mod agents;
mod app_menu;
mod file_sync;
mod files;
mod group;
mod kerberos_setup;
mod notified;
mod palette;
mod panes;
mod settings;
mod side;
mod snippets;
mod spinner;
mod synchronize;
mod tab_bar;
mod title_bar;
mod tunnels;
mod window_frame;
mod workspaces;

use panes::{Place, Tab};
pub use title_bar::TRAFFIC_LIGHTS;

/// Tells a form what the vault keeps, or what was noted of it while closed.
fn tell_kept(form: &mut Dialog, vault: &SharedVault, state: VaultState) {
    // With no vault, it is certain that none is kept.
    if state != VaultState::Locked {
        form.set_kept(vault.with(|vault| vault.entries()));
    } else {
        form.set_noted(vault.with(|vault| vault.noted()));
    }
}

/// What is shown over the terminals: one thing at a time.
enum Overlay {
    /// The dialog of a new connection.
    Connect(Entity<DialogView>),
    /// The settings: their categories, the themes, the fonts and the shortcuts.
    Settings(Entity<SettingsView>),
    /// The creation or opening of the vault.
    Gate(Entity<VaultGate>),
    /// The content of the vault, or the keys.
    Panel(Entity<PanelView>),
    /// The description of a key to create.
    NewKey(Entity<DialogView>),
    /// A password being written into the vault.
    KeptPassword(Entity<DialogView>),
    /// The question before Touch ID may open the vault.
    TouchId(Entity<DialogView>),
    /// The master password before Touch ID stops opening the vault.
    TouchIdRemoval(Entity<VaultGate>),
    /// That the master password was changed.
    PasswordChanged(Entity<DialogView>),
    /// The Kerberos ticket.
    Ticket(Entity<DialogView>),
    /// A form being drafted before it is kept: the words the terminals
    /// highlight, the certificates of a realm.
    Draft(Entity<DialogView>),
    /// A form of the inventory, over which it comes back.
    Form(Entity<DialogView>),
    /// The realm and directory.
    DirectorySettings(Entity<DialogView>),
    /// What the application is.
    About(Entity<DialogView>),
    /// The offer to start from the files of another version.
    CopyData(Entity<DialogView>),
    /// The question before closing a tab of running sessions, a pane or the
    /// application that is transferring files.
    CloseTab(Entity<DialogView>),
    /// The question before a whole folder or tag opens.
    OpenGroup(Entity<DialogView>),
    /// A question of synchronized input.
    Sync(Entity<DialogView>),
    /// A connection followed step by step.
    Diagnosis(Entity<DiagnosisView>),
    /// A command run on several servers.
    GroupRun(Entity<GroupRunView>),
    /// The search of everything.
    Palette(Entity<PaletteView>),
}

impl Overlay {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Connect(view)
            | Self::NewKey(view)
            | Self::KeptPassword(view)
            | Self::TouchId(view)
            | Self::PasswordChanged(view)
            | Self::Ticket(view)
            | Self::Draft(view)
            | Self::Form(view)
            | Self::DirectorySettings(view)
            | Self::About(view)
            | Self::CopyData(view)
            | Self::CloseTab(view)
            | Self::OpenGroup(view)
            | Self::Sync(view) => view.focus_handle(cx),
            Self::Settings(view) => view.focus_handle(cx),
            Self::Gate(view) | Self::TouchIdRemoval(view) => view.focus_handle(cx),
            Self::Panel(view) => view.focus_handle(cx),
            Self::Diagnosis(view) => view.focus_handle(cx),
            Self::GroupRun(view) => view.focus_handle(cx),
            Self::Palette(view) => view.focus_handle(cx),
        }
    }

    fn element(&self) -> AnyElement {
        match self {
            Self::Connect(view)
            | Self::NewKey(view)
            | Self::KeptPassword(view)
            | Self::TouchId(view)
            | Self::PasswordChanged(view)
            | Self::Ticket(view)
            | Self::Draft(view)
            | Self::Form(view)
            | Self::DirectorySettings(view)
            | Self::About(view)
            | Self::CopyData(view)
            | Self::CloseTab(view)
            | Self::OpenGroup(view)
            | Self::Sync(view) => view.clone().into_any_element(),
            Self::Settings(view) => view.clone().into_any_element(),
            Self::Gate(view) | Self::TouchIdRemoval(view) => view.clone().into_any_element(),
            Self::Panel(view) => view.clone().into_any_element(),
            Self::Diagnosis(view) => view.clone().into_any_element(),
            Self::GroupRun(view) => view.clone().into_any_element(),
            Self::Palette(view) => view.clone().into_any_element(),
        }
    }
}

/// What a sign-in leaves to keep once the realm accepted it.
struct SignedIn {
    preferences: TicketPreferences,
    /// The password typed, to be kept or forgotten.
    typed: Option<Secret>,
}

/// The content of the main window.
pub struct MainWindow {
    /// Whether to say that the system refuses notifications.
    notifications_refused: bool,
    tabs: Tabs<Tab>,
    /// Turns the signs of the tabs where a command runs.
    spinner: spinner::Spinner,
    focus: FocusHandle,
    /// The page of the servers, which the logo leads to.
    home: Entity<InventoryView>,
    /// Whether that page is shown in the place of the tabs. It always is when
    /// no tab is open.
    at_home: bool,
    /// Whether the vault is shown again once the form opened from one of its
    /// lines is done with.
    back_to_vault: bool,
    /// The category of the settings to come back to once the window a button of
    /// the page opened (the vault, the ticket) is done with.
    settings_return: Option<Category>,
    /// Whether the window lets what is behind it be seen, as last told to the
    /// system.
    see_through: bool,
    overlay: Option<Overlay>,
    /// Whether the user said to end the application whatever is transferred.
    leaving: bool,
    /// The panel at the side of the terminals.
    side: Option<side::SidePanel>,
    /// The sessions opening, and those waiting for their turn.
    openings: Openings<gpui::EntityId>,
    /// The connections waiting for a Kerberos ticket, and the dialog asking it.
    held: Vec<Entity<TerminalView>>,
    held_dialog: Option<Entity<DialogView>>,
    /// Shared by the connections, to try kept passwords one at a time.
    kept_passwords: PasswordTurns,
    /// The panes of the active tab, as last drawn.
    area: panes::DrawnArea,
    /// Synchronized input, in the tab shown when it is on.
    sync: synchronize::Sync,
    /// The tunnels running.
    tunnels: tunnels::Tunnels,
    /// The synchronisation done by itself.
    alone: file_sync::Alone,
    /// The menu and the dragging of the tabs.
    bar: tab_bar::TabBar,
}

impl Focusable for MainWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MainWindow {
    /// A window showing the home page.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let browser = servers::browser(cx);
        let home = cx.new(|cx| InventoryView::new(browser, cx));
        notified::watch(window, cx);
        // Coming back to the window is looking at what it shows.
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        cx.subscribe_in(&home, window, Self::inventory_chosen)
            .detach();
        let mut main = Self {
            notifications_refused: false,
            spinner: spinner::Spinner::default(),
            tabs: Tabs::default(),
            focus: cx.focus_handle(),
            home,
            at_home: true,
            back_to_vault: false,
            settings_return: None,
            see_through: false,
            overlay: None,
            leaving: false,
            side: None,
            openings: Openings::default(),
            held: Vec::new(),
            held_dialog: None,
            kept_passwords: PasswordTurns::default(),
            area: panes::DrawnArea::default(),
            sync: synchronize::Sync::new(cx),
            tunnels: Default::default(),
            alone: Default::default(),
            bar: Default::default(),
        };
        // The close button of the system asks first when files are being moved.
        let this = cx.entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |main, cx| main.may_close(window, cx))
        });
        cx.observe_global::<TextMenu>(|_, cx| cx.notify()).detach();
        // A shortcut closes the menus too.
        cx.observe_keystrokes(|main, _, _, cx| {
            main.close_menus(cx);
        })
        .detach();
        cx.observe_global_in::<Secrets>(window, Self::vault_changed)
            .detach();
        cx.observe_global_in::<Servers>(window, Self::servers_changed)
            .detach();
        cx.observe_global_in::<Tickets>(window, Self::ticket_changed)
            .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        main.watch_synchronisation(window, cx);

        let problems = [
            cx.global::<Preferences>().problem.clone(),
            cx.global::<Keys>().problem.clone(),
        ];
        main.home.update(cx, |view, _| {
            view.told = problems.into_iter().flatten().collect();
        });
        main.focus_active(window, cx);
        main
    }

    fn show(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        // A font shown while choosing goes with its list.
        if !matches!(overlay, Overlay::Settings(_)) {
            cx.global_mut::<appearance::Fonts>().preview = None;
        }
        window.focus(&overlay.focus_handle(cx), cx);
        self.overlay = Some(overlay);
        cx.notify();
    }

    /// Closes the menus open over the window; says whether one was.
    fn close_menus(&mut self, cx: &mut Context<Self>) -> bool {
        let text = text_menu::close(cx);
        let own = self.bar.app.take().is_some();
        if own {
            cx.notify();
        }
        text || own
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Leaving the dialog of the ticket, or what it led to, leaves the
        // connections that waited for it.
        if self.held_dialog.is_some() {
            self.give_up_held(cx);
        }
        // The themes and the font shown while choosing go with their list.
        self.overlay = None;
        cx.global_mut::<appearance::Fonts>().preview = None;
        cx.global_mut::<Themes>().preview = None;
        self.close_menus(cx);
        self.focus_active(window, cx);
        // What a button of the settings opened gives the page back when it ends,
        // unless it went on to another window: that one will.
        if self.settings_return.is_some() {
            cx.defer_in(window, |main, window, cx| {
                main.return_to_settings(window, cx);
            });
        }
    }

    /// Shows the settings page again, where it was left, when nothing else is
    /// shown over the window.
    fn return_to_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_none()
            && let Some(category) = self.settings_return.take()
        {
            self.open_settings(Start::Category(category), window, cx);
        }
    }

    /// Says what the application is, and shows its licences on request.
    fn show_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview would be left behind.
        if self.previewing(cx) {
            return;
        }
        let language = cx.global::<Preferences>().language;
        let licences = env::current_exe()
            .ok()
            .and_then(|executable| Bundle::of(&executable))
            .map(|bundle| bundle.licences())
            .filter(|folder| folder.is_dir());
        let version = env!("CARGO_PKG_VERSION");
        let dialog = Dialog::about(language, version, EDITION, licences.is_some());
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role == Role::Licences
                && let Some(folder) = &licences
            {
                cx.reveal_path(folder);
            }
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::About(dialog), window, cx);
    }

    /// Offers to copy the files of another version into those of this one,
    /// which then starts again.
    pub fn offer_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        let Some(from) = preferences::files_source() else {
            return;
        };
        let name = from.file_name().unwrap_or_default().to_string_lossy();
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::copy_data(language, &name), cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            main.dismiss(window, cx);
            if *role != Role::Accept {
                return;
            }
            let Some(to) = preferences::folder() else {
                return;
            };
            match instance::copy_data(&from, &to) {
                Ok(_) => cx.restart(),
                Err(error) => {
                    let language = cx.global::<Preferences>().language;
                    let problem = language.copy_failed(&error.to_string());
                    if let Some(view) = main.active_view() {
                        view.update(cx, |view, cx| view.announce(&problem, cx));
                    }
                }
            }
        })
        .detach();
        self.show(Overlay::CopyData(dialog), window, cx);
    }

    fn choose_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_themes(None, window, cx);
    }

    /// The list of themes, on the page of the settings, with `name`
    /// highlighted when it is given.
    fn show_themes(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Start::Themes(name.map(str::to_owned)), window, cx);
    }

    /// The form of a theme. Saved, it comes back to the list, on that theme.
    fn edit_theme(&mut self, from: &str, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let library = &cx.global::<Themes>().library;
        let Some(entry) = library.themes().iter().find(|entry| entry.name == from) else {
            self.show_themes(None, window, cx);
            return;
        };
        // A shipped theme stays: its copy is offered under a name of its own.
        let name = if entry.imported {
            entry.name.clone()
        } else {
            library.free_theme_name(&language.customised(&entry.name))
        };
        let form = Dialog::theme_form(language, &name, &entry.theme, !entry.imported);
        let shown = entry.theme;
        let dialog = cx.new(|cx| DialogView::new(form, cx));
        cx.global_mut::<Themes>().preview = Some(shown);
        let from = from.to_owned();
        // What is typed shows at once, as far as it is a theme.
        cx.observe(&dialog, move |_, dialog, cx| {
            if let Ok((_, theme)) = dialog.read(cx).dialog.theme_values(language) {
                cx.global_mut::<Themes>().preview = Some(theme);
                cx.refresh_windows();
            }
        })
        .detach();
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            cx.global_mut::<Themes>().preview = None;
            if *role != Role::Accept {
                main.show_themes(Some(&from), window, cx);
                return;
            }
            let saved = dialog
                .read(cx)
                .dialog
                .theme_values(language)
                .and_then(|(name, theme)| {
                    cx.global_mut::<Themes>().library.save(&from, &name, theme)
                });
            match saved {
                Ok(name) => {
                    let themes = cx.global_mut::<Themes>();
                    // What was chosen under the old name follows the new one.
                    if name != from {
                        for chosen in [
                            &mut themes.choice.theme,
                            &mut themes.choice.light,
                            &mut themes.choice.dark,
                        ] {
                            if *chosen == from {
                                chosen.clone_from(&name);
                            }
                        }
                        if let Some(file) = &themes.file {
                            let _ = themes.choice.save(file);
                        }
                    }
                    cx.refresh_windows();
                    main.show_themes(Some(&name), window, cx);
                }
                Err(error) => dialog.update(cx, |view, cx| {
                    view.dialog.error = Some(language.theme_error("", &error));
                    cx.notify();
                }),
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    fn show_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Start::Category(Category::Keyboard), window, cx);
    }

    fn ask_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview would be left behind.
        if self.previewing(cx) {
            return;
        }
        let language = cx.global::<Preferences>().language;
        let recent = preferences::recent_file().map(|file| recent::load(&file));
        let mut dialog = Dialog::quick_connect(language).recalling(recent.unwrap_or_default());
        match servers::defaults(cx) {
            Ok(defaults) => dialog = dialog.suggesting(defaults.offered_names()),
            Err(error) => dialog.error = Some(language.route_error(&error)),
        }
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, Self::destination_chosen)
            .detach();
        self.show(Overlay::Connect(dialog), window, cx);
    }

    /// Follows the connection to a destination step by step, or says what
    /// prevents it.
    fn diagnose(
        &mut self,
        typed: &Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        // A preview would be left behind.
        if self.previewing(cx) {
            return Ok(());
        }
        let (request, opening) = self.connection(typed, cx)?;
        // Where its settings come from, when it is a server of the inventory.
        let server = opening.server.zip(servers::defaults(cx).ok());
        let view = cx.new(|cx| {
            let view = DiagnosisView::new(&typed.server, request, window, cx);
            match server {
                Some((server, defaults)) => view.with_settings(server, typed.clone(), defaults),
                None => view,
            }
        });
        cx.subscribe_in(&view, window, |main, _, event, window, cx| {
            let DiagnosisEvent::Closed = event;
            main.dismiss(window, cx);
        })
        .detach();
        self.show(Overlay::Diagnosis(view), window, cx);
        Ok(())
    }

    /// The server the focused terminal was opened to, if it is one.
    fn focused_server(&self, cx: &App) -> Option<Destination> {
        match &self.active_view()?.read(cx).origin {
            Origin::Remote { typed, .. } => Some(typed.clone()),
            _ => None,
        }
    }

    /// Whether the terminal in sight has a server to ask what its machine is.
    fn summarizable(&self, cx: &App) -> bool {
        self.active_view().is_some_and(|view| {
            let holds = view.read(cx).holds();
            holds.remote && holds.ready
        })
    }

    fn summarize_focused(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.active_view() {
            view.read(cx).summarize();
        }
    }

    fn diagnose_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typed) = self.focused_server(cx) else {
            return;
        };
        if let Err(problem) = self.diagnose(&typed, window, cx)
            && let Some(view) = self.active_view()
        {
            view.update(cx, |view, cx| view.announce(&problem, cx));
        }
    }

    /// Shows the content of the vault, after opening or creating it if needed.
    fn show_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        if cx.global::<Secrets>().state() == VaultState::Open {
            self.show_panel(PanelKind::Vault, None, window, cx);
            return;
        }
        let gate = cx.new(|cx| VaultGate::new(window, cx));
        cx.subscribe_in(&gate, window, |main, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            if *done {
                tickets::look(cx).detach();
                main.show_panel(PanelKind::Vault, None, window, cx);
            } else {
                main.dismiss(window, cx);
            }
        })
        .detach();
        self.show(Overlay::Gate(gate), window, cx);
    }

    fn show_panel(
        &mut self,
        kind: PanelKind,
        selected: Option<&PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.previewing(cx) {
            return;
        }
        let panel = cx.new(|cx| PanelView::new(kind, selected, cx));
        cx.subscribe_in(&panel, window, |main, _, event, window, cx| match event {
            PanelEvent::Closed => main.dismiss(window, cx),
            PanelEvent::NewKey => main.describe_key(window, cx),
            PanelEvent::AddPassword => main.write_password(None, None, window, cx),
            PanelEvent::AddIdentity => main.add_identity_from_vault(window, cx),
            PanelEvent::ChangeKept(id) => main.write_password(Some(id.clone()), None, window, cx),
            PanelEvent::TrustTouchId => main.ask_about_touch_id(window, cx),
            PanelEvent::DistrustTouchId => main.ask_to_remove_touch_id(window, cx),
            PanelEvent::ChangePassword => main.change_master_password(true, window, cx),
            PanelEvent::OpenWorkspace(name) => main.open_workspace(name, window, cx),
            PanelEvent::SaveTab => main.name_workspace(None, window, cx),
            PanelEvent::RenameWorkspace(name) => {
                main.name_workspace(Some(name.clone()), window, cx);
            }
        })
        .detach();
        self.show(Overlay::Panel(panel), window, cx);
    }

    /// Asks for an identity from the vault: the form of the lists, for a folder
    /// or a server, then the vault again.
    fn add_identity_from_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let catalog = servers::catalog(cx);
        if let Some(form) = Dialog::add_linked_identity(language, &catalog) {
            self.back_to_vault = true;
            let home = self.home.clone();
            self.present(&home, form, None, window, cx);
        }
    }

    /// Asks for a password to keep in the vault: a new one, or another value
    /// for `changed`.
    fn write_password(
        &mut self,
        changed: Option<SecretId>,
        from_terminal: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let asked_by_terminal = from_terminal.is_some();
        // A line of an identity, a folder or a server opens what the lists of
        // the inventory open, with the password among the rest.
        if let Some(SecretId::Inventory { place, .. }) = &changed
            && let Ok(defaults) = servers::defaults(cx)
            && let Some(form) = Dialog::edit_place(language, place, &defaults)
        {
            self.back_to_vault = true;
            let home = self.home.clone();
            self.present(&home, form, None, window, cx);
            return;
        }
        let catalog = servers::catalog(cx);
        let dialog = match &changed {
            Some(SecretId::Sudo(account)) => {
                let scope = servers::sudo_scope(account, cx);
                Dialog::change_kept_sudo(language, account, scope.as_ref(), &catalog)
            }
            Some(id) => Dialog::change_kept_password(language, id),
            None => Dialog::add_password(language, &catalog, from_terminal.unwrap_or_default()),
        };
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role != Role::Accept {
                if asked_by_terminal {
                    main.dismiss(window, cx);
                } else {
                    main.show_panel(PanelKind::Vault, None, window, cx);
                }
                return;
            }
            secrets::activity(cx);
            let vault = cx.global::<Secrets>().vault.clone();
            let kept = dialog.update(cx, |view, cx| {
                cx.notify();
                let (id, secret, scope) = match &changed {
                    Some(id @ SecretId::Sudo(_)) => {
                        let (secret, scope) = view.dialog.kept_sudo_change(language)?;
                        (id.clone(), secret, Some(scope))
                    }
                    Some(id) => (
                        id.clone(),
                        Some(view.dialog.new_kept_value(language)?),
                        None,
                    ),
                    None => {
                        let kept = view.dialog.kept_password(language)?;
                        (kept.id, Some(kept.secret), Some(kept.scope))
                    }
                };
                let id_for_scope = id.clone();
                let written = vault.with(|vault| {
                    if changed.is_none() && vault.secret(&id).is_some() {
                        return Err(language.text(Text::KeptAlready).to_owned());
                    }
                    match &secret {
                        Some(secret) => vault
                            .remember(id, secret)
                            .map_err(|error| language.vault_error(&error)),
                        None => Ok(()),
                    }
                });
                let written = written.and_then(|()| match (&id_for_scope, scope) {
                    (SecretId::Sudo(account), Some(scope)) => {
                        servers::offer_sudo(language, account, scope, cx).map_or(Ok(()), Err)
                    }
                    _ => Ok(()),
                });
                match written {
                    Ok(()) => Some(()),
                    Err(problem) => {
                        view.dialog.error = Some(problem);
                        None
                    }
                }
            });
            if kept.is_some() {
                // Terminals waiting at a prompt look at the vault again.
                cx.update_global(|_: &mut Secrets, _| {});
                if asked_by_terminal {
                    main.dismiss(window, cx);
                } else {
                    main.show_panel(PanelKind::Vault, None, window, cx);
                }
            }
        })
        .detach();
        self.show(Overlay::KeptPassword(dialog), window, cx);
    }

    /// Asks what to do with a password of `sudo` that no tag reaches any more,
    /// if there is one; says whether it asked.
    fn ask_lost_sudo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(account) = servers::sudo_unreachable(cx).into_iter().next() else {
            return false;
        };
        let language = cx.global::<Preferences>().language;
        let can_delete = cx.global::<Secrets>().state() == VaultState::Open;
        let dialog = Dialog::sudo_lost_targets(language, &account, can_delete);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, _, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            match role {
                Role::Accept => {
                    // A refusal is already said by the list of servers.
                    let _ = servers::offer_sudo(
                        language,
                        &account,
                        sgkterm_core::inventory::SudoScope::Off,
                        cx,
                    );
                }
                Role::Remove => {
                    secrets::activity(cx);
                    let vault = cx.global::<Secrets>().vault.clone();
                    let id = SecretId::Sudo(account.clone());
                    // Forgetting it first: the scope goes with the password.
                    if vault.with(|vault| vault.forget(&id)).is_ok() {
                        servers::forget_sudo_scope(&account, cx);
                        cx.update_global(|_: &mut Secrets, _| {});
                    }
                }
                _ => {
                    main.back_home(window, cx);
                    return;
                }
            }
            if !main.ask_lost_sudo(window, cx) {
                main.back_home(window, cx);
            }
        })
        .detach();
        self.show(Overlay::KeptPassword(dialog), window, cx);
        true
    }

    fn describe_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::new_key(language), cx));
        cx.subscribe_in(&dialog, window, Self::key_described)
            .detach();
        self.show(Overlay::NewKey(dialog), window, cx);
    }

    fn key_described(
        &mut self,
        dialog: &Entity<DialogView>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DialogEvent::Chosen(role) = event;
        if *role != Role::Accept {
            self.show_panel(PanelKind::Keys, None, window, cx);
            return;
        }
        let language = cx.global::<Preferences>().language;
        let created = dialog.update(cx, |view, cx| {
            cx.notify();
            let passphrase = view.dialog.key_passphrase(language)?;
            let typed = |rank: usize| view.dialog.fields.get(rank).map_or("", |f| f.input.text());
            let result = key_files::generate(
                &panel_view::key_folder(),
                typed(0),
                typed(1),
                passphrase.as_ref(),
            );
            match result {
                Ok(key) => Some(key.file),
                Err(error) => {
                    view.dialog.error = Some(language.key_error(&error));
                    None
                }
            }
        });
        if let Some(file) = created {
            self.show_panel(PanelKind::Keys, Some(&file), window, cx);
        }
    }

    /// Asks for the master password, without which the key of the vault cannot
    /// be changed.
    fn ask_to_remove_touch_id(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gate = cx.new(|cx| VaultGate::distrust(window, cx));
        cx.subscribe_in(&gate, window, |main, _, _, window, cx| {
            // Done or given up, the user goes back to the vault.
            main.show_panel(PanelKind::Vault, None, window, cx);
        })
        .detach();
        self.show(Overlay::TouchIdRemoval(gate), window, cx);
    }

    /// Asks for the current master password and the new one, from the list of
    /// the vault or from elsewhere.
    fn change_master_password(
        &mut self,
        from_list: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.previewing(cx) {
            return;
        }
        let secrets = cx.global::<Secrets>();
        if secrets.state() == VaultState::Absent {
            self.show_vault(window, cx);
            return;
        }
        let trusted = secrets.vault.with(|vault| vault.trusts_device());
        let gate = cx.new(|cx| VaultGate::change(window, cx));
        cx.subscribe_in(&gate, window, move |main, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            if *done {
                main.say_password_changed(trusted, from_list, window, cx);
            } else {
                main.back_from_password(from_list, window, cx);
            }
        })
        .detach();
        self.show(Overlay::Gate(gate), window, cx);
    }

    fn say_password_changed(
        &mut self,
        trusted: bool,
        from_list: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::password_changed(language, trusted);
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |main, _, _, window, cx| {
            main.back_from_password(from_list, window, cx);
        })
        .detach();
        self.show(Overlay::PasswordChanged(dialog), window, cx);
    }

    /// Back to the list of the vault the user came from, if it is still open.
    fn back_from_password(&mut self, from_list: bool, window: &mut Window, cx: &mut Context<Self>) {
        if from_list && cx.global::<Secrets>().state() == VaultState::Open {
            self.show_panel(PanelKind::Vault, None, window, cx);
        } else {
            self.dismiss(window, cx);
        }
    }

    /// Warns, then puts an empty vault in the place of this one.
    fn replace_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        if cx.global::<Secrets>().state() == VaultState::Absent {
            self.show_vault(window, cx);
            return;
        }
        let gate = cx.new(|cx| VaultGate::replace(window, cx));
        cx.subscribe_in(&gate, window, |main, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            if *done {
                tickets::look(cx).detach();
                main.show_panel(PanelKind::Vault, None, window, cx);
            } else {
                main.dismiss(window, cx);
            }
        })
        .detach();
        self.show(Overlay::Gate(gate), window, cx);
    }

    /// Says what to watch for before letting Touch ID open the vault.
    fn ask_about_touch_id(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog = cx.new(|cx| DialogView::new(Dialog::trust_touch_id(language), cx));
        cx.subscribe_in(&dialog, window, Self::touch_id_chosen)
            .detach();
        self.show(Overlay::TouchId(dialog), window, cx);
    }

    fn touch_id_chosen(
        &mut self,
        dialog: &Entity<DialogView>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DialogEvent::Chosen(role) = event;
        if *role != Role::Accept {
            self.show_panel(PanelKind::Vault, None, window, cx);
            return;
        }
        let vault = cx.global::<Secrets>().vault.clone();
        // Sealing asks for no finger.
        let trusted = vault.with(|vault| {
            vault.trust_device(|key| sgkterm_macos::seal(key).map_err(|e| e.to_string()))
        });
        match trusted {
            Ok(()) => self.show_panel(PanelKind::Vault, None, window, cx),
            Err(error) => {
                let message = cx.global::<Preferences>().language.vault_error(&error);
                dialog.update(cx, |dialog, cx| {
                    dialog.dialog.error = Some(message);
                    cx.notify();
                });
            }
        }
    }

    /// Shows the home page anew, on the folder it showed.
    fn show_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        let mut browser = servers::browser(cx);
        // Coming back, the folder that was shown is shown still.
        let before = &self.home.read(cx).browser;
        browser.restore_scope(before.scope());
        // And what was searched, which tabs do not take away.
        browser.restore_search(&before.search);
        self.home.update(cx, |view, cx| {
            view.show(browser);
            cx.notify();
        });
        self.back_home(window, cx);
    }

    /// Comes back to the home page as it was left.
    fn back_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        self.side = None;
        self.bar.menu = None;
        self.at_home = true;
        self.focus_active(window, cx);
    }

    /// Goes from the home page back to the tab shown before, when there is one.
    fn leave_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.at_home = false;
            self.focus_active(window, cx);
        }
    }

    /// The home page follows the changes of the inventory.
    fn servers_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.home.update(cx, |view, cx| {
            servers::redraw(&mut view.browser, cx);
            cx.notify();
        });
        self.look_for_sensitive(cx);
        cx.notify();
    }

    /// Opens servers, each in a tab of its own, with an identity; empty for the
    /// settings as they are.
    fn open_with_identity(
        &mut self,
        inventory: &Entity<InventoryView>,
        servers: Vec<String>,
        identity: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // As for any group, too many at once are refused.
        if group_opening(servers.len()) == GroupOpening::TooMany {
            let language = cx.global::<Preferences>().language;
            inventory.update(cx, |view, cx| {
                view.browser.error = Some(language.too_many_to_open(servers.len(), MOST_AT_ONCE));
                cx.notify();
            });
            return;
        }
        for server in servers {
            let typed = Destination::new(&server, "", "").with_identity(identity);
            if let Err(problem) = self.open_destination(typed, Place::NewTab, window, cx) {
                inventory.update(cx, |view, cx| {
                    view.browser.error = Some(problem);
                    cx.notify();
                });
                self.back_home(window, cx);
                return;
            }
        }
    }

    fn inventory_chosen(
        &mut self,
        view: &Entity<InventoryView>,
        event: &InventoryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = match event {
            InventoryEvent::Chosen(action) => action,
            // Chosen from the menu of *Connect with…*.
            InventoryEvent::OpenAs { servers, identity } => {
                self.open_with_identity(view, servers.clone(), identity, window, cx);
                return;
            }
        };
        match action {
            BrowserAction::Connect | BrowserAction::Beside => {
                let chosen = view.read(cx).browser.destinations();
                // Beside nothing is a tab of its own.
                let place = if *action == BrowserAction::Beside && !self.tabs.is_empty() {
                    Place::Beside
                } else {
                    Place::NewTab
                };
                // Several for tabs of their own: in panes or not is asked.
                if place == Place::NewTab && chosen.len() > 1 {
                    self.open_several(None, chosen, window, cx);
                } else if let Err(problem) = self.open_servers(chosen, place, window, cx) {
                    view.update(cx, |view, cx| {
                        view.browser.error = Some(problem);
                        cx.notify();
                    });
                }
            }
            BrowserAction::Diagnose => {
                let chosen = view.read(cx).browser.destinations().into_iter().next();
                let Some(server) = chosen else { return };
                let typed = Destination::new(&server, "", "");
                if let Err(problem) = self.diagnose(&typed, window, cx) {
                    view.update(cx, |view, cx| {
                        view.browser.error = Some(problem);
                        cx.notify();
                    });
                }
            }
            BrowserAction::Refresh => self.refresh_servers(window, cx),
            BrowserAction::Remove => servers::confirm_removals(cx),
            BrowserAction::Keep => servers::keep_removals(cx),
            BrowserAction::Directory => self.choose_directory(window, cx),
            BrowserAction::Close => self.leave_home(window, cx),
            BrowserAction::OpenAll => {
                let group = view.update(cx, |view, _| {
                    let group = view.browser.group();
                    view.browser.close_menu();
                    group
                });
                if let Some(group) = group {
                    self.open_group(group, window, cx);
                }
            }
            BrowserAction::RunAll => {
                let group = view.update(cx, |view, _| {
                    let group = view.browser.group();
                    view.browser.close_menu();
                    group
                });
                if let Some(group) = group {
                    self.ask_group_command(group, window, cx);
                }
            }
            BrowserAction::LocalTerminal => self.open_local_or_fill(window, cx),
            BrowserAction::QuickConnect => self.ask_destination(window, cx),
            BrowserAction::OpenTile => {
                let kind = view
                    .read(cx)
                    .browser
                    .chosen_tile()
                    .map(|tile| tile.kind.clone());
                match kind {
                    Some(TileKind::Recent(typed)) => {
                        if let Err(problem) =
                            self.open_destination(typed, Place::NewTab, window, cx)
                        {
                            view.update(cx, |view, cx| {
                                view.browser.error = Some(problem);
                                cx.notify();
                            });
                        }
                    }
                    Some(TileKind::Workspace(name)) => self.open_workspace(&name, window, cx),
                    // A folder is shown by the page itself.
                    Some(TileKind::Folder(_)) | None => {}
                }
            }
            BrowserAction::Import => {
                let language = cx.global::<Preferences>().language;
                self.present(view, Dialog::exchange(language), None, window, cx);
            }
            BrowserAction::SelectAll => view.update(cx, |view, cx| {
                view.browser.select_all();
                cx.notify();
            }),
            action => self.show_form(view, *action, None, window, cx),
        }
    }

    /// Shows the form of a button of the inventory, what follows it, then the
    /// inventory again.
    fn show_form(
        &mut self,
        inventory: &Entity<InventoryView>,
        action: BrowserAction,
        said: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let defaults = match servers::defaults(cx) {
            Ok(defaults) => defaults,
            Err(error) => {
                inventory.update(cx, |view, cx| {
                    view.browser.error = Some(language.route_error(&error));
                    cx.notify();
                });
                self.back_home(window, cx);
                return;
            }
        };
        inventory.update(cx, |view, cx| {
            servers::redraw(&mut view.browser, cx);
            cx.notify();
        });
        let form = inventory.read(cx).browser.form(action, language, &defaults);
        // What a right click was on has served.
        inventory.update(cx, |view, _| view.browser.close_menu());
        let Some(mut form) = form else {
            self.back_home(window, cx);
            return;
        };
        form.body.extend(said);
        self.present(inventory, form, None, window, cx);
    }

    /// Shows a dialog over the inventory; once done with it, comes back to the
    /// list `over` it was opened from, when there is one.
    fn present(
        &mut self,
        inventory: &Entity<InventoryView>,
        form: Dialog,
        over: Option<Entity<DialogView>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut form = form;
        let secrets = cx.global::<Secrets>();
        if form.keeps_passwords() {
            tell_kept(&mut form, &secrets.vault.clone(), secrets.state());
        }
        let dialog = cx.new(|cx| DialogView::new(form, cx));
        let inventory = inventory.clone();
        cx.subscribe_in(&dialog, window, move |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            let role = *role;
            if let Some(opened) = servers::opens(&dialog.read(cx).dialog, role, cx) {
                let over = Some(dialog.clone());
                main.present(&inventory, opened, over, window, cx);
                return;
            }
            // Opened to see what it keeps, the vault leads back to the form.
            if role == Role::OpenVault {
                let gate = cx.new(|cx| VaultGate::new(window, cx));
                let waiting = dialog.clone();
                cx.subscribe_in(&gate, window, move |main, _, _, window, cx| {
                    let secrets = cx.global::<Secrets>();
                    let (vault, state) = (secrets.vault.clone(), secrets.state());
                    waiting.update(cx, |view, cx| {
                        tell_kept(&mut view.dialog, &vault, state);
                        cx.notify();
                    });
                    main.show(Overlay::Form(waiting.clone()), window, cx);
                })
                .detach();
                main.show(Overlay::Gate(gate), window, cx);
                return;
            }
            // A password to keep or erase waits for the vault, and nothing is
            // written until it is open.
            // Identities taken away leave nothing in a vault that exists: it is
            // asked to open first. One never made holds nothing to erase.
            let state = cx.global::<Secrets>().state();
            let form = &dialog.read(cx).dialog;
            let waits = (form.writes_vault() && state != VaultState::Open)
                || (form.may_erase_identities() && state == VaultState::Locked);
            if role == Role::Accept && waits {
                let gate = cx.new(|cx| VaultGate::new(window, cx));
                let waiting = dialog.clone();
                cx.subscribe_in(&gate, window, move |main, _, event, window, cx| {
                    let GateEvent::Closed { done } = event;
                    main.show(Overlay::Form(waiting.clone()), window, cx);
                    if *done {
                        waiting.update(cx, |_, cx| cx.emit(DialogEvent::Chosen(Role::Accept)));
                    }
                })
                .detach();
                main.show(Overlay::Gate(gate), window, cx);
                return;
            }
            if let Some(step) = dialog.read(cx).dialog.exchange_step(role) {
                main.exchange(step, &inventory, dialog, window, cx);
                return;
            }
            let mut said = None;
            match role {
                Role::Cancel => {}
                // The list closes, and the form underneath takes the identity.
                Role::UseAsDefault => dialog.update(cx, |view, _| view.dialog.choose_default()),
                // A form that cannot be applied stays, and says why.
                Role::Accept => {
                    let done = dialog.update(cx, |view, cx| {
                        cx.notify();
                        servers::submit(&mut view.dialog, cx)
                    });
                    if !done {
                        return;
                    }
                    // Choosing an identity to open a server with changes nothing
                    // of the inventory: the server opens.
                    let opening_as = dialog.read(cx).dialog.opening_as();
                    if let Some((servers, identity)) = opening_as {
                        main.open_with_identity(&inventory, servers, &identity, window, cx);
                        return;
                    }
                    let (erased, kept, identities_kept) = dialog.update(cx, |view, _| {
                        let erased = view.dialog.passwords_to_erase();
                        (
                            erased,
                            view.dialog.password_to_keep(),
                            view.dialog.identity_passwords_to_keep(),
                        )
                    });
                    let vault = cx.global::<Secrets>().vault.clone();
                    // Erased first: what was typed anew for the same stays.
                    let unsaved = vault.with(|vault| {
                        let mut failed = None;
                        for id in &erased {
                            // Nothing is kept where there is no vault.
                            if state == VaultState::Open {
                                failed = failed.or(vault.forget(id).err());
                            }
                        }
                        // Every one is tried; the first failure is told.
                        for (id, secret) in kept.into_iter().chain(identities_kept) {
                            failed = failed.or(vault.remember(id, &secret).err());
                        }
                        failed
                    });
                    inventory.update(cx, |view, cx| {
                        view.browser.applied(&dialog.read(cx).dialog);
                        if let Some(error) = unsaved {
                            let language = cx.global::<Preferences>().language;
                            view.browser.error = Some(language.vault_error(&error));
                        }
                    });
                    // What it leaves to ask is asked over the same list.
                    if let Some(asked) = servers::follow_up(&dialog.read(cx).dialog, cx) {
                        main.present(&inventory, asked, over.clone(), window, cx);
                        return;
                    }
                }
                role => {
                    said = dialog.update(cx, |view, cx| {
                        cx.notify();
                        servers::act(&mut view.dialog, role, cx)
                    });
                    // A list acted on stays, as it now is.
                    if dialog.read(cx).dialog.followed_by(role).is_none() {
                        dialog.update(cx, |view, _| {
                            view.dialog.error = said;
                        });
                        return;
                    }
                }
            }
            if let Some(over) = &over {
                over.update(cx, |view, cx| {
                    servers::resume(&mut view.dialog, &dialog.read(cx).dialog, cx);
                    cx.notify();
                });
                main.show(Overlay::Form(over.clone()), window, cx);
                return;
            }
            match dialog.read(cx).dialog.followed_by(role) {
                Some(next) => main.show_form(&inventory, next, said, window, cx),
                None => {
                    inventory.update(cx, |view, cx| {
                        servers::redraw(&mut view.browser, cx);
                        cx.notify();
                    });
                    if std::mem::take(&mut main.back_to_vault) {
                        main.show_panel(PanelKind::Vault, None, window, cx);
                    } else {
                        main.back_home(window, cx);
                    }
                    // A tag that went may leave a password of `sudo` unoffered.
                    main.ask_lost_sudo(window, cx);
                }
            }
        })
        .detach();
        self.show(Overlay::Form(dialog), window, cx);
    }

    /// Does what a button of the import and export dialogs asks.
    fn exchange(
        &mut self,
        step: ExchangeStep,
        inventory: &Entity<InventoryView>,
        dialog: &Entity<DialogView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            ExchangeStep::ChooseFile => {
                self.back_home(window, cx);
                self.choose_import(inventory, window, cx);
            }
            ExchangeStep::AskExport => match servers::ask_export(cx) {
                Ok(asked) => self.present(inventory, asked, None, window, cx),
                Err(problem) => dialog.update(cx, |view, cx| {
                    view.dialog.error = Some(problem);
                    cx.notify();
                }),
            },
            ExchangeStep::Write => {
                let home = preferences::plain_defaults(&cx.global::<Preferences>().settings).home;
                let chosen = cx.prompt_for_new_path(&home, Some("inventario.sgkterm"));
                let dialog = dialog.clone();
                cx.spawn_in(window, async move |main, cx| {
                    let Ok(Ok(Some(file))) = chosen.await else {
                        return;
                    };
                    let _ = main.update_in(cx, |main, window, cx| {
                        match servers::export(&dialog.read(cx).dialog, &file, cx) {
                            Ok(()) => main.back_home(window, cx),
                            Err(problem) => dialog.update(cx, |view, cx| {
                                view.dialog.error = Some(problem);
                                cx.notify();
                            }),
                        }
                    });
                })
                .detach();
            }
            ExchangeStep::Take => {
                let done = dialog.update(cx, |view, cx| {
                    cx.notify();
                    servers::take(&mut view.dialog, cx)
                });
                if done {
                    inventory.update(cx, |view, cx| {
                        servers::redraw(&mut view.browser, cx);
                        cx.notify();
                    });
                    self.back_home(window, cx);
                }
            }
        }
    }

    /// Asks for a file, then shows what importing it would do.
    fn choose_import(
        &mut self,
        inventory: &Entity<InventoryView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let inventory = inventory.clone();
        cx.spawn_in(window, async move |main, cx| {
            let Some(files) = file_window::chosen(chosen, cx).await else {
                return;
            };
            let Some(file) = files.into_iter().next() else {
                return;
            };
            let _ = main.update_in(cx, |main, window, cx| {
                // The page may have been left meanwhile.
                if !main.at_home || main.overlay.is_some() {
                    return;
                }
                let into = inventory.read(cx).browser.destination();
                let offered = servers::offer(&file, cx).and_then(|offer| match offer {
                    Some(offer) => Ok(offer),
                    None => servers::preview(&file, into, cx),
                });
                match offered {
                    Ok(preview) => main.present(&inventory, preview, None, window, cx),
                    Err(problem) => inventory.update(cx, |view, cx| {
                        view.browser.error = Some(problem);
                        cx.notify();
                    }),
                }
            });
        })
        .detach();
    }

    /// Reads the directory anew, or asks for the ticket that takes.
    fn refresh_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The ticket may have come or gone since it was last looked at.
        let looked = tickets::look(cx);
        cx.spawn_in(window, async move |main, cx| {
            looked.await;
            let _ = main.update_in(cx, |main, window, cx| {
                if !main.at_home || main.overlay.is_some() {
                    return;
                }
                if matches!(cx.global::<Tickets>().status, TicketStatus::Valid(_)) {
                    servers::read(cx);
                    return;
                }
                main.show_ticket(window, cx);
                let language = cx.global::<Preferences>().language;
                if let Some(Overlay::Ticket(dialog)) = &main.overlay {
                    dialog.update(cx, |view, cx| {
                        view.dialog.needed_for_directory(language);
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }

    /// Asks for the realm and directory, then goes back to the list.
    fn choose_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let servers = cx.global::<Servers>();
        let settings = servers.settings.clone();
        let dialog = Dialog::directory_settings(language, &settings, servers.inventory.realm());
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, |main, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role == Role::Accept {
                let settings = dialog.read(cx).dialog.directory_form();
                servers::choose(settings, cx);
            }
            main.show_servers(window, cx);
        })
        .detach();
        self.show(Overlay::DirectorySettings(dialog), window, cx);
    }

    /// Shows the ticket, to obtain or renew it.
    fn show_ticket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            return;
        }
        let language = cx.global::<Preferences>().language;
        let tickets = cx.global::<Tickets>();
        let mut dialog = Dialog::ticket(
            language,
            &tickets.status,
            &tickets.preferences,
            SystemTime::now(),
        );
        if kerberos_setup::waits() {
            dialog
                .body
                .push(language.text(Text::KerberosWaiting).to_owned());
        } else if !kerberos::names_a_realm() {
            dialog.suggest_kerberos(language);
        }
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        Self::note_kept_password(&dialog, cx);
        cx.subscribe_in(&dialog, window, Self::ticket_chosen)
            .detach();
        self.show(Overlay::Ticket(dialog), window, cx);
        // The dialog was drawn from what was last seen.
        tickets::look(cx).detach();
    }

    /// A ticket that came by itself lets go of what waited for it.
    fn ticket_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_empty() || !cx.global::<Tickets>().status.holds(SystemTime::now()) {
            return;
        }
        let asking = matches!((&self.overlay, &self.held_dialog),
            (Some(Overlay::Ticket(shown)), Some(held)) if shown == held);
        self.release_held(window, cx);
        if asking {
            self.dismiss(window, cx);
        }
    }

    /// Says under the password whether the vault holds it.
    fn note_kept_password(dialog: &Entity<DialogView>, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let secrets = cx.global::<Secrets>();
        let (vault, state) = (secrets.vault.clone(), secrets.state());
        let account = dialog
            .read(cx)
            .dialog
            .fields
            .first()
            .map(|field| field.input.text().to_owned())
            .filter(|text| !text.is_empty());
        // Open, the vault knows; closed, only what was noted of it.
        let kept = account.and_then(|principal| {
            vault.with(|vault| match state {
                VaultState::Open => Some(vault.secret(&SecretId::Kerberos(principal)).is_some()),
                VaultState::Absent => Some(false),
                VaultState::Locked => vault
                    .noted_kerberos()
                    .map(|accounts| accounts.contains(&principal)),
            })
        });
        dialog.update(cx, |view, cx| {
            view.dialog.note_kept_password(language, state, kept);
            cx.notify();
        });
    }

    fn ticket_chosen(
        &mut self,
        dialog: &Entity<DialogView>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DialogEvent::Chosen(role) = event;
        match role {
            Role::Accept | Role::Renew | Role::SaveTicketChoices
                if dialog.read(cx).dialog.is_waiting() => {}
            Role::Accept => self.sign_in(dialog, window, cx),
            Role::SaveTicketChoices => self.save_ticket_choices(dialog, window, cx),
            Role::Renew => {
                let TicketStatus::Valid(held) = &cx.global::<Tickets>().status else {
                    return;
                };
                let cache = held.cache.clone();
                let act = move || kerberos::renew(&cache);
                self.await_ticket(dialog, act, None, window, cx);
            }
            Role::Stop => {
                let mut preferences = cx.global::<Tickets>().preferences.clone();
                preferences.managed = false;
                tickets::choose(preferences, cx);
                self.dismiss(window, cx);
            }
            Role::KerberosSetup => self.ask_kerberos(window, cx),
            Role::Skip => {
                self.release_held(window, cx);
                self.dismiss(window, cx);
            }
            _ => self.dismiss(window, cx),
        }
    }

    /// Keeps what the dialog chose for the ticket, and obtains nothing.
    fn save_ticket_choices(
        &mut self,
        dialog: &Entity<DialogView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        let secrets = cx.global::<Secrets>();
        if dialog.read(cx).dialog.ticket_forgets() && secrets.state() == VaultState::Locked {
            let gate = cx.new(|cx| VaultGate::new(window, cx));
            let waiting = dialog.clone();
            cx.subscribe_in(&gate, window, move |main, _, event, window, cx| {
                let GateEvent::Closed { done } = event;
                Self::note_kept_password(&waiting, cx);
                main.show(Overlay::Ticket(waiting.clone()), window, cx);
                // The vault open, what was asked goes on by itself.
                if *done {
                    waiting.update(cx, |_, cx| {
                        cx.emit(DialogEvent::Chosen(Role::SaveTicketChoices))
                    });
                }
            })
            .detach();
            self.show(Overlay::Gate(gate), window, cx);
            return;
        }
        let form = dialog.update(cx, |view, _| view.dialog.ticket_form());
        let (preferences, forget) = (form.preferences, form.forget);
        let Some(principal) = preferences.principal.clone() else {
            dialog.update(cx, |view, _| {
                view.dialog
                    .refused(language.text(Text::AccountNeeded).to_owned());
                view.dialog.focus(Target::Field(0));
            });
            return;
        };
        if !preferences.remember || forget {
            // A password no longer to be kept leaves the open vault.
            let id = SecretId::Kerberos(principal);
            let vault = cx.global::<Secrets>().vault.clone();
            let _ = vault.with(|vault| match vault.secret(&id) {
                Some(_) => vault.forget(&id),
                None => Ok(()),
            });
        }
        tickets::choose(preferences, cx);
        self.dismiss(window, cx);
    }

    /// Obtains a ticket with what the dialog holds.
    fn sign_in(
        &mut self,
        dialog: &Entity<DialogView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let secrets = cx.global::<Secrets>();
        let (vault, state) = (secrets.vault.clone(), secrets.state());
        let remember = dialog.read(cx).dialog.toggles.get(1).is_some_and(|t| t.on);
        // The vault comes first when the password is to be kept in it: the
        // dialog waits meanwhile, with what was typed.
        let typed = dialog
            .read(cx)
            .dialog
            .fields
            .get(1)
            .is_some_and(|f| !f.input.text().is_empty());
        // Left empty with the vault locked: the password kept is behind it.
        let kept_behind = remember && !typed && state == VaultState::Locked;
        let forgetting = dialog.read(cx).dialog.ticket_forgets();
        let erase_behind = forgetting && state == VaultState::Locked;
        if (remember && (typed && state != VaultState::Open || kept_behind)) || erase_behind {
            let gate = cx.new(|cx| VaultGate::new(window, cx));
            let waiting = dialog.clone();
            cx.subscribe_in(&gate, window, move |main, _, event, window, cx| {
                let GateEvent::Closed { done } = event;
                Self::note_kept_password(&waiting, cx);
                main.show(Overlay::Ticket(waiting.clone()), window, cx);
                // The vault open, what was asked goes on by itself.
                if *done {
                    waiting.update(cx, |_, cx| cx.emit(DialogEvent::Chosen(Role::Accept)));
                }
            })
            .detach();
            self.show(Overlay::Gate(gate), window, cx);
            return;
        }
        let language = cx.global::<Preferences>().language;
        let form = dialog.update(cx, |view, cx| {
            cx.notify();
            view.dialog.ticket_form()
        });
        let preferences = form.preferences;
        let Some(principal) = preferences.principal.clone() else {
            dialog.update(cx, |view, _| {
                view.dialog
                    .refused(language.text(Text::AccountNeeded).to_owned());
                view.dialog.focus(Target::Field(0));
            });
            return;
        };
        if form.forget {
            let id = SecretId::Kerberos(principal.clone());
            let _ = vault.with(|vault| match vault.secret(&id) {
                Some(_) => vault.forget(&id),
                None => Ok(()),
            });
        }
        let kept = vault.with(|vault| vault.secret(&SecretId::Kerberos(principal.clone())));
        let typed = form.password.is_some();
        let Some(password) = form.password.or(kept.filter(|_| preferences.remember)) else {
            // A ticket is what was asked for: without a password, say so.
            tickets::choose(preferences, cx);
            dialog.update(cx, |view, _| {
                view.dialog
                    .refused(language.text(Text::PasswordNeeded).to_owned());
            });
            return;
        };
        // Nothing is chosen before the realm answered: the watch would otherwise
        // try on its own meanwhile, and a second wrong password could lock the
        // account.
        let cache = preferences.cache.clone();
        let request = tickets::request(principal, password.clone(), form.code, cache, cx);
        let signed_in = SignedIn {
            preferences,
            typed: typed.then_some(password),
        };
        let act = move || kerberos::obtain(&request);
        self.await_ticket(dialog, act, Some(signed_in), window, cx);
    }

    /// Asks the realm while the dialog waits. A sign-in brings what to keep once
    /// the password proved right; a renewal brings nothing.
    fn await_ticket(
        &mut self,
        dialog: &Entity<DialogView>,
        act: impl FnOnce() -> Result<TicketCache, LoginError> + Send + 'static,
        signed_in: Option<SignedIn>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = cx.global::<Preferences>().language;
        dialog.update(cx, |view, cx| {
            view.dialog.waiting(language);
            cx.notify();
        });
        tickets::asked(None, cx);
        let dialog = dialog.clone();
        cx.spawn_in(window, async move |main, cx| {
            let result = cx.background_executor().spawn(async move { act() }).await;
            let _ = main.update_in(cx, |main, window, cx| {
                let shown = matches!(&main.overlay,
                    Some(Overlay::Ticket(view)) if *view == dialog);
                tickets::asked(Some(result.is_ok()), cx);
                match result {
                    Ok(cache) => {
                        let (mut preferences, typed) = match signed_in {
                            Some(signed_in) => (signed_in.preferences, signed_in.typed),
                            None => (cx.global::<Tickets>().preferences.clone(), None),
                        };
                        // The full name, with its realm.
                        preferences.principal = Some(cache.principal.clone());
                        if let Some(password) = typed {
                            let id = SecretId::Kerberos(cache.principal.clone());
                            let vault = cx.global::<Secrets>().vault.clone();
                            let written = vault.with(|vault| {
                                if preferences.remember {
                                    vault.remember(id, &password)
                                } else if vault.secret(&id).is_some() {
                                    vault.forget(&id)
                                } else {
                                    Ok(())
                                }
                            });
                            if let (Err(error), Some(view)) = (written, main.active_view()) {
                                let message = language.vault_error(&error);
                                view.update(cx, |view, cx| view.note(&message, cx));
                            }
                        }
                        tickets::choose(preferences, cx);
                        tickets::obtained(&cache, cx);
                        main.release_held(window, cx);
                        if shown {
                            main.dismiss(window, cx);
                        }
                    }
                    Err(error) => dialog.update(cx, |view, cx| {
                        view.dialog.refused(language.login_error(&error));
                        // No server answered, or the realm is unknown here.
                        if matches!(error, LoginError::NoKdc) {
                            view.dialog.suggest_kerberos(language);
                        }
                        cx.notify();
                    }),
                }
            });
        })
        .detach();
    }

    /// What there is to say about the ticket, until dismissed.
    fn notice(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let waits = cx
            .try_global::<Updates>()
            .and_then(|updates| updates.notice.clone());
        let about_update = waits.is_some();
        let of_ticket = cx.global::<Tickets>().notice.clone();
        let about_ticket = !about_update && of_ticket.is_some();
        let other = waits
            .or(of_ticket)
            .or_else(|| cx.global::<Servers>().notice.clone());
        // Said when nothing else is, and dismissed like the rest.
        let about_refusal = other.is_none() && self.notifications_refused;
        let message = other.or_else(|| {
            let language = cx.global::<Preferences>().language;
            about_refusal.then(|| language.text(Text::NotificationsRefused).to_owned())
        })?;
        let theme = appearance::interface(window.appearance(), cx);
        let hover = appearance::colour(theme.selection);
        Some(
            div()
                .id("notice")
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(appearance::colour(theme.chrome))
                .text_color(appearance::colour(theme.foreground))
                .text_size(px(13.0))
                .on_any_mouse_down(|_, window, _| window.prevent_default())
                .child(
                    div()
                        .id("notice-message")
                        .flex_1()
                        .child(SharedString::from(message))
                        .on_click(cx.listener(move |main, _, window, cx| {
                            if about_ticket {
                                main.show_ticket(window, cx);
                            } else if !about_update && !about_refusal {
                                main.show_servers(window, cx);
                            }
                        })),
                )
                .child(
                    div()
                        .id("dismiss-notice")
                        .px_1()
                        .rounded_sm()
                        .hover(|style| style.bg(hover))
                        .child("×")
                        .on_click(cx.listener(move |main, _, _, cx| {
                            if about_refusal {
                                main.notifications_refused = false;
                            } else if about_update {
                                cx.global_mut::<Updates>().notice = None;
                            } else if about_ticket {
                                cx.global_mut::<Tickets>().notice = None;
                            } else {
                                cx.global_mut::<Servers>().notice = None;
                            }
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// A vault that locks takes its content off the screen.
    fn vault_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing = match &self.overlay {
            Some(Overlay::Panel(panel)) => panel.read(cx).kind == PanelKind::Vault,
            Some(Overlay::TouchId(_) | Overlay::TouchIdRemoval(_) | Overlay::KeptPassword(_)) => {
                true
            }
            _ => false,
        };
        if showing && cx.global::<Secrets>().state() != VaultState::Open {
            self.dismiss(window, cx);
        }
        self.tunnels_take_vault(window, cx);
        self.refresh_sync(cx);
    }

    fn destination_chosen(
        &mut self,
        dialog: &Entity<DialogView>,
        event: &DialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DialogEvent::Chosen(role) = event;
        // Where to open it, if it is to be opened.
        let place = match role {
            Role::Accept => Some(Place::NewTab),
            Role::Beside => Some(Place::Beside),
            Role::Diagnose => None,
            _ => {
                self.dismiss(window, cx);
                return;
            }
        };
        let typed = |rank: usize| {
            let fields = &dialog.read(cx).dialog.fields;
            fields.get(rank).map_or("", |field| field.input.text())
        };
        let destination = Destination::new(typed(0), typed(1), typed(2));
        let done = match place {
            Some(place) => self.open_destination(destination, place, window, cx),
            None => self.diagnose(&destination, window, cx),
        };
        if let Err(problem) = done {
            dialog.update(cx, |dialog, cx| {
                dialog.dialog.error = Some(problem);
                cx.notify();
            });
        }
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.at_home = false;
        self.tabs.select(index);
        self.focus_active(window, cx);
    }

    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Another tab may be shown, or other panes in this one.
        self.refresh_sync(cx);
        self.offer_tabs(cx);
        self.tell_shared(cx);
        self.follow_files(cx);
        if let Some(overlay) = &self.overlay {
            window.focus(&overlay.focus_handle(cx), cx);
        } else if self.at_home {
            let focus = self.home.focus_handle(cx);
            window.focus(&focus, cx);
        } else if let Some(view) = self.active_view() {
            // The terminal, or the question its session is asking.
            let focus = view.focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Command and a digit shows the tab of that rank; 9 shows the last one.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let equivalents = cx.keyboard_mapper().get_key_equivalents();
        let rank = tabs::rank_of_key(&keystroke.key, |us| {
            equivalents.and_then(|keys| keys.get(&us).copied())
        });
        if let Some(rank) = rank
            && keystroke.modifiers.platform
        {
            let index = if rank == 9 {
                self.tabs.len().saturating_sub(1)
            } else {
                rank - 1
            };
            self.select(index, window, cx);
            cx.stop_propagation();
        }
    }

    fn tell_the_updater(&self, cx: &App) {
        let panes = self
            .tabs
            .iter()
            .flat_map(|tab| tab.views())
            .map(|view| view.read(cx).at_stake());
        let held = updates::holds_the_restart(panes, self.tunnels.active());
        sgkterm_macos::updates::hold_restart(held);
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        // A theme less than opaque makes the window see-through; the home page,
        // which is no terminal, stays opaque.
        let opacity = appearance::theme(window.appearance(), cx).opacity;
        let see_through = opacity < 100;
        if see_through != self.see_through {
            self.see_through = see_through;
            window.set_background_appearance(if see_through {
                gpui::WindowBackgroundAppearance::Transparent
            } else {
                gpui::WindowBackgroundAppearance::Opaque
            });
        }
        let behind = if self.at_home { 100 } else { opacity };
        // The window is drawn after every change: an update about to restart
        // the application knows what that would cut short.
        self.tell_the_updater(cx);
        self.turn_signs(cx);
        if window.is_window_active() {
            sgkterm_macos::notice::calm(preferences::EDITION.identifier());
        }
        // What is shown to someone looking has been seen.
        if window.is_window_active()
            && !self.at_home
            && let Some(tab) = self.tabs.active()
        {
            for view in tab.views() {
                view.update(cx, |view, _| view.unseen.seen());
            }
        }
        // The menus offer a diagnosis only where there is a server.
        let diagnosable = self.focused_server(cx).is_some();
        let on_terminal = !self.at_home && self.active_view().is_some();
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(appearance::translucent(theme.background, behind))
            .track_focus(&self.focus)
            .on_action(cx.listener(|main, _: &NewTab, window, cx| {
                main.open_local(window, cx);
            }))
            .on_action(cx.listener(|main, _: &CloseTab, window, cx| {
                // On the home page, no tab is in sight to be closed.
                if main.at_home {
                    main.close_focused_pane(window, cx);
                } else {
                    main.ask_to_close_tab(main.tabs.active_index(), window, cx);
                }
            }))
            .on_action(cx.listener(|main, _: &SaveWorkspace, window, cx| {
                if main.overlay.is_none() && !main.at_home {
                    main.name_workspace(None, window, cx);
                }
            }))
            // An open menu takes the next key only to close.
            .capture_key_down(cx.listener(|main, event: &KeyDownEvent, _, cx| {
                if main
                    .bar
                    .menu
                    .take()
                    .or_else(|| main.bar.others.take())
                    .is_some()
                {
                    cx.notify();
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                    }
                }
            }))
            .on_action(cx.listener(|main, _: &ShowTunnels, window, cx| {
                main.ask_side(Side::Tunnels, window, cx);
            }))
            // Not offered, in the menu bar either, to a tab of several panes.
            .when(on_terminal && offers_files(self.front_panes()), |root| {
                root.on_action(cx.listener(|main, _: &ShowFiles, window, cx| {
                    main.ask_side(Side::Files, window, cx);
                }))
            })
            // A snippet is typed in a terminal: none to run one on, at home.
            .when(on_terminal, |root| {
                root.on_action(cx.listener(|main, _: &ShareWithAgent, window, cx| {
                    main.toggle_share(false, window, cx);
                }))
                .on_action(cx.listener(|main, _: &ShareTabWithAgent, window, cx| {
                    main.toggle_share(true, window, cx);
                }))
                .on_action(cx.listener(|main, _: &SelectionToAgent, _, cx| {
                    main.selection_to_agent(cx);
                }))
            })
            .when(on_terminal, |root| {
                root.on_action(cx.listener(|main, _: &ShowSnippets, window, cx| {
                    main.ask_side(Side::Snippets, window, cx);
                }))
            })
            .on_action(cx.listener(|main, _: &ShowWorkspaces, window, cx| {
                main.show_workspaces(None, window, cx);
            }))
            // The commands on the panes of a terminal are offered, in the menu bar
            // too, only where one is shown: not on the home page.
            .when(on_terminal, |root| {
                root.on_action(cx.listener(|main, _: &ToggleSync, window, cx| {
                    main.toggle_sync(window, cx);
                }))
                .on_action(cx.listener(|main, _: &BalancePanes, _, cx| {
                    main.balance_panes(cx);
                }))
                .on_action(cx.listener(|main, _: &PaneToTab, window, cx| {
                    main.pane_to_tab(window, cx);
                }))
                .on_action(cx.listener(|main, _: &SplitColumns, window, cx| {
                    main.split(Axis::Columns, window, cx);
                }))
                .on_action(cx.listener(|main, _: &SplitRows, window, cx| {
                    main.split(Axis::Rows, window, cx);
                }))
                .on_action(cx.listener(|main, _: &PaneLeft, window, cx| {
                    main.walk(Direction::Left, window, cx);
                }))
                .on_action(cx.listener(|main, _: &PaneRight, window, cx| {
                    main.walk(Direction::Right, window, cx);
                }))
                .on_action(cx.listener(|main, _: &PaneUp, window, cx| {
                    main.walk(Direction::Up, window, cx);
                }))
                .on_action(cx.listener(|main, _: &PaneDown, window, cx| {
                    main.walk(Direction::Down, window, cx);
                }))
            })
            // Offered, in the menu bar too, only while there is synchronized
            // input to leave or join.
            .when(self.synchronizing(), |root| {
                root.on_action(cx.listener(|main, _: &TogglePane, window, cx| {
                    main.toggle_pane(window, cx);
                }))
            })
            .when(on_terminal, |root| {
                root.on_action(cx.listener(|main, _: &ClosePane, window, cx| {
                    main.close_focused_pane(window, cx);
                }))
            })
            .on_action(cx.listener(|main, _: &ChooseTheme, window, cx| {
                main.choose_theme(window, cx);
            }))
            .on_action(cx.listener(|main, _: &TextLarger, _, cx| main.zoom_text(Some(1), cx)))
            .on_action(cx.listener(|main, _: &TextSmaller, _, cx| main.zoom_text(Some(-1), cx)))
            .on_action(cx.listener(|main, _: &TextUsual, _, cx| main.zoom_text(None, cx)))
            .on_action(cx.listener(|main, _: &ChooseFont, window, cx| {
                main.choose_font(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowShortcuts, window, cx| {
                main.show_shortcuts(window, cx);
            }))
            .when(self.summarizable(cx), |content| {
                content.on_action(cx.listener(|main, _: &MachineSummary, _, cx| {
                    main.summarize_focused(cx);
                }))
            })
            .when(on_terminal, |root| {
                root.on_action(cx.listener(|main, _: &Reconnect, window, cx| {
                    if let Some(view) = main.active_view() {
                        main.reconnect(&view, window, cx);
                    }
                }))
            })
            .when(diagnosable, |content| {
                content.on_action(cx.listener(|main, _: &Diagnose, window, cx| {
                    main.diagnose_focused(window, cx);
                }))
            })
            .on_action(cx.listener(|main, _: &About, window, cx| {
                main.show_about(window, cx);
            }))
            .on_action(cx.listener(|main, _: &CopyData, window, cx| {
                main.offer_files(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowKerberos, window, cx| {
                main.ask_kerberos(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowSettings, window, cx| {
                main.ask_settings(window, cx);
            }))
            .on_action(cx.listener(|main, _: &Synchronise, window, cx| {
                main.ask_synchronise(window, cx);
            }))
            .on_action(cx.listener(|_, _: &Minimize, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &Zoom, window, _| window.zoom_window()))
            .on_action(cx.listener(|main, _: &CloseWindow, window, cx| {
                if main.may_close(window, cx) {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|_, _: &ToggleFullScreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|main, _: &ShowPalette, window, cx| {
                main.toggle_palette(window, cx);
            }))
            .on_action(cx.listener(|main, _: &QuickConnect, window, cx| {
                main.ask_destination(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowVault, window, cx| {
                main.show_vault(window, cx);
            }))
            // Without a handler, the menu bar of macOS greys it.
            .when(cx.global::<Secrets>().state() == VaultState::Open, |this| {
                this.on_action(cx.listener(|_, _: &LockVault, _, cx| secrets::lock(cx)))
            })
            .on_action(cx.listener(|main, _: &ChangeMasterPassword, window, cx| {
                main.change_master_password(false, window, cx);
            }))
            .on_action(cx.listener(|main, _: &ReplaceVault, window, cx| {
                main.replace_vault(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowKeys, window, cx| {
                main.show_panel(PanelKind::Keys, None, window, cx);
            }))
            // Anything done in the window keeps the vault open.
            .on_mouse_move(|_, _, cx| secrets::activity(cx))
            .on_any_mouse_down(|_, _, cx| secrets::activity(cx))
            .on_action(cx.listener(|main, _: &NextTab, window, cx| {
                main.at_home = false;
                main.tabs.next();
                main.focus_active(window, cx);
            }))
            .on_action(cx.listener(|main, _: &PreviousTab, window, cx| {
                main.at_home = false;
                main.tabs.previous();
                main.focus_active(window, cx);
            }))
            // Heard before whatever holds the keyboard: a key closes a menu,
            // and Escape does nothing else.
            .capture_key_down(cx.listener(|main, event: &KeyDownEvent, _, cx| {
                if main.close_menus(cx) && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|main, _: &ShowServers, window, cx| {
                main.show_servers(window, cx);
            }))
            .on_action(cx.listener(|main, _: &ShowTicket, window, cx| {
                main.show_ticket(window, cx);
            }))
            .child(self.tab_bar(window, cx))
            .children(self.notice(window, cx))
            .children(self.agent_trust_band(window, cx))
            .children(self.agent_banner(window, cx))
            .children(self.sync_banner(window, cx))
            .children((!self.at_home).then(|| self.band(cx)).flatten())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            // The room of the panes is known before any is
                            // drawn.
                            .child(self.measure())
                            .map(|room| {
                                if self.at_home {
                                    room.child(self.home.clone())
                                } else {
                                    room.children(self.panes(window, cx))
                                }
                            }),
                    )
                    .children(self.side_column(window, cx))
                    .children(self.overlay.as_ref().map(Overlay::element)),
            )
            .children(self.agent_card(window, cx))
            .children(self.tab_menu(window, cx))
            .children(self.others_menu(window, cx))
            .children(self.app_menu(window, cx))
            .children(text_menu::draw(window, cx));
        window_frame::around(content, window, theme)
    }
}
