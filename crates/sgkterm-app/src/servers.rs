// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inventory of the running application: what the user made of it, the
//! discovered servers and the reading of the directory.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui::{App, BorrowAppContext, Global};
use sgkterm_core::{
    browser::{Browser, BrowserState},
    dialog::{Dialog, Role, directory_names},
    discovery::{self, Discovery, DiscoveryRequest},
    i18n::{Language, Text},
    import,
    inventory::{
        Bundle, Catalog, DirectorySettings, FolderId, Inventory, Organisation, Schedule, SudoScope,
    },
    journal::Event,
    recent,
    ssh::{Defaults, RouteError},
    ticket::TicketStatus,
};

use crate::{Preferences, logbook, preferences, saved, tickets::Tickets};

/// The inventory and the state of the directory.
#[derive(Default)]
pub struct Servers {
    /// The discovered servers.
    pub inventory: Inventory,
    /// What the user made of the inventory.
    pub organisation: Organisation,
    /// The realm and directory the user chose.
    pub settings: DirectorySettings,
    /// Whether the directory is being read.
    pub running: bool,
    /// What is wrong with the last reading.
    pub problem: Option<String>,
    /// What the user is to be told, until they dismiss it.
    pub notice: Option<String>,
    /// The file cannot be read: it is never written over.
    damaged: bool,
    /// Why the file of the organisation is left alone.
    organisation_problem: Option<String>,
    schedule: Schedule,
}

impl Global for Servers {}

fn file(name: &str) -> Option<PathBuf> {
    Some(preferences::folder()?.join(name))
}

impl Servers {
    /// Reads the inventory kept.
    pub fn load(cx: &App) -> Self {
        let mut servers = Self {
            settings: file("directory.toml")
                .map_or_else(Default::default, |f| DirectorySettings::load(&f)),
            ..Self::default()
        };
        match file("inventory.toml").map(|file| Inventory::load(&file)) {
            Some(Ok(inventory)) => servers.inventory = inventory,
            Some(Err(_)) => {
                logbook::note(&Event::FileRefused {
                    file: "inventory.toml",
                });
                let language = cx.global::<Preferences>().language;
                servers.damaged = true;
                servers.problem = Some(language.text(Text::InventoryUnreadable).to_owned());
            }
            None => {}
        }
        match file("organisation.toml").map(|file| Organisation::load(&file)) {
            Some(Ok(organisation)) => servers.organisation = organisation,
            Some(Err(error)) => {
                logbook::note(&Event::FileRefused {
                    file: "organisation.toml",
                });
                let language = cx.global::<Preferences>().language;
                servers.organisation_problem = Some(language.organisation_unreadable(&error));
            }
            None => {}
        }
        servers
    }
}

/// What a typed destination leaves unsaid, with what the inventory knows.
pub fn defaults(cx: &App) -> Result<Defaults, RouteError> {
    let defaults = preferences::ssh_defaults(&cx.global::<Preferences>().settings)?;
    Ok(completed(defaults, cx))
}

fn completed(mut defaults: Defaults, cx: &App) -> Defaults {
    let servers = cx.global::<Servers>();
    defaults.directory = servers.inventory.keys();
    defaults.catalog = Catalog::new(&servers.inventory, &servers.organisation);
    let tickets = cx.global::<Tickets>();
    let principal = match &tickets.status {
        TicketStatus::Valid(held) | TicketStatus::Expired(held) => Some(&held.principal),
        TicketStatus::Absent => tickets.preferences.principal.as_ref(),
    };
    let inventory = &cx.global::<Servers>().inventory;
    defaults.directory_user = inventory.account_for(principal.map(String::as_str));
    defaults
}

/// Hands over what the screen of the inventory is drawn from. A configuration
/// that cannot be read is said, and the screen shown without it.
fn with_state<R>(cx: &App, act: impl FnOnce(&BrowserState) -> R) -> R {
    let (defaults, unreadable) = match defaults(cx) {
        Ok(defaults) => (defaults, None),
        Err(error) => {
            let preferences = cx.global::<Preferences>();
            let plain = preferences::plain_defaults(&preferences.settings);
            let problem = preferences.language.route_error(&error);
            (completed(plain, cx), Some(problem))
        }
    };
    let servers = cx.global::<Servers>();
    let status = &cx.global::<Tickets>().status;
    act(&BrowserState {
        inventory: &servers.inventory,
        organisation: &servers.organisation,
        defaults: &defaults,
        running: servers.running,
        error: servers
            .organisation_problem
            .clone()
            .or_else(|| servers.problem.clone())
            .or(unreadable),
        ticket: matches!(status, TicketStatus::Valid(_)),
    })
}

/// The screen of the inventory.
pub fn browser(cx: &App) -> Browser {
    let language = cx.global::<Preferences>().language;
    let mut browser = with_state(cx, |state| Browser::new(language, state, SystemTime::now()));
    offer_shortcuts(&mut browser, cx);
    browser
}

/// Offers cards for the destinations connected to lately and the workspaces.
fn offer_shortcuts(browser: &mut Browser, cx: &App) {
    let language = cx.global::<Preferences>().language;
    let recent = preferences::recent_file()
        .map(|file| recent::load(&file))
        .unwrap_or_default();
    // A file that cannot be read is said where the workspaces are listed.
    let workspaces = saved::workspaces(language).unwrap_or_default();
    browser.set_shortcuts(&recent, &workspaces);
}

/// Draws a screen of the inventory anew.
pub fn redraw(browser: &mut Browser, cx: &App) {
    let language = cx.global::<Preferences>().language;
    with_state(cx, |state| {
        browser.show(language, state, SystemTime::now());
    });
    offer_shortcuts(browser, cx);
}

/// What there is to ask of a file of SGKterm, or `None` when `chosen` is not
/// one.
pub fn offer(chosen: &Path, cx: &App) -> Result<Option<Dialog>, String> {
    let language = cx.global::<Preferences>().language;
    let name = chosen
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(bundle) =
        Bundle::load(chosen).map_err(|error| language.file_left_alone(&name, &error))?
    else {
        return Ok(None);
    };
    let servers = cx.global::<Servers>();
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    Ok(Some(Dialog::import_choice(
        language,
        &name,
        bundle,
        // Its paths are whole ones: the folder shown is not where they go
        // unless chosen.
        FolderId::ROOT,
        directory_names(catalog.entries().iter().map(|entry| &entry.id)),
        &servers.organisation,
        &saved::snippets(language)?,
    )))
}

/// What there is to ask before writing a file.
pub fn ask_export(cx: &App) -> Result<Dialog, String> {
    let language = cx.global::<Preferences>().language;
    let organisation = &cx.global::<Servers>().organisation;
    Ok(Dialog::export(
        language,
        organisation,
        &saved::snippets(language)?,
    ))
}

/// Writes what is ticked.
pub fn export(form: &Dialog, file: &Path, cx: &App) -> Result<(), String> {
    let language = cx.global::<Preferences>().language;
    let organisation = &cx.global::<Servers>().organisation;
    Bundle::of(organisation, &saved::snippets(language)?, &form.selection())
        .save(file)
        .map_err(|error| error.to_string())
}

/// Takes what is ticked of a file. When it cannot, the form says why and
/// `false` is given.
pub fn take(form: &mut Dialog, cx: &mut App) -> bool {
    let language = cx.global::<Preferences>().language;
    let Some((bundle, asked, known)) = form.import_asked() else {
        return false;
    };
    write(form, cx, |form, _, organisation| {
        let taken = saved::snippets(language).and_then(|mut snippets| {
            let before = snippets.clone();
            bundle
                .merge(&asked, &known, organisation, &mut snippets)
                .map_err(|error| language.organisation_error(&error))?;
            if snippets != before {
                saved::keep_snippets(language)?;
                saved::write_snippets(&snippets, language)?;
            }
            Ok(())
        });
        taken.map_err(|error| form.error = Some(error)).is_ok()
    })
}

/// What importing a file into a folder would show, or why nothing can be.
pub fn preview(chosen: &Path, into: FolderId, cx: &App) -> Result<Dialog, String> {
    let preferences = cx.global::<Preferences>();
    let home = preferences::plain_defaults(&preferences.settings).home;
    let servers = cx.global::<Servers>();
    let plan = import::plan(chosen, into, &servers.organisation, &home)
        .map_err(|error| preferences.language.import_error(&error))?;
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    Ok(Dialog::import_preview(
        preferences.language,
        &plan,
        &catalog,
    ))
}

/// The dialog a button of a dialog opens over it.
pub fn opens(form: &Dialog, role: Role, cx: &App) -> Option<Dialog> {
    let language = cx.global::<Preferences>().language;
    let servers = cx.global::<Servers>();
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    form.opens(role, language, &catalog)
}

/// What is left to ask once a form was applied, if anything.
pub fn follow_up(form: &Dialog, cx: &App) -> Option<Dialog> {
    let language = cx.global::<Preferences>().language;
    let servers = cx.global::<Servers>();
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    form.follow_up(language, &catalog)
}

/// Draws the list of rules anew once a dialog opened over it is closed.
pub fn resume(list: &mut Dialog, closed: &Dialog, cx: &App) {
    let language = cx.global::<Preferences>().language;
    let servers = cx.global::<Servers>();
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    list.resume(closed, language, &catalog);
}

/// Applies a form to the organisation and writes it. When it cannot, the form
/// says why and `false` is given.
pub fn submit(form: &mut Dialog, cx: &mut App) -> bool {
    let language = cx.global::<Preferences>().language;
    write(form, cx, |form, servers, organisation| {
        let catalog = Catalog::new(&servers.inventory, &servers.organisation);
        form.apply(language, &catalog, organisation)
    })
}

/// Does what another button of a form asks, and gives what there is to say.
pub fn act(form: &mut Dialog, role: Role, cx: &mut App) -> Option<String> {
    let language = cx.global::<Preferences>().language;
    let mut said = None;
    write(form, cx, |form, servers, organisation| {
        said = form.act(role, language, &servers.inventory, organisation);
        true
    });
    said.or_else(|| form.error.clone())
}

/// Changes the organisation as a form asks, and writes it.
fn write(
    form: &mut Dialog,
    cx: &mut App,
    change: impl FnOnce(&mut Dialog, &Servers, &mut Organisation) -> bool,
) -> bool {
    let servers = cx.global::<Servers>();
    if let Some(problem) = &servers.organisation_problem {
        form.error = Some(problem.clone());
        return false;
    }
    let mut organisation = servers.organisation.clone();
    if !change(form, servers, &mut organisation) {
        return false;
    }
    let written = file("organisation.toml").map(|file| {
        // An import changes much at once: what was there is kept beside.
        if form.is_import() {
            import::keep_copy(&file)?;
        }
        organisation.save(&file)
    });
    if let Some(Err(error)) = written {
        form.error = Some(error.to_string());
        return false;
    }
    cx.update_global(|servers: &mut Servers, _| servers.organisation = organisation);
    cx.refresh_windows();
    true
}

/// Reads the directory if the ticket just seen calls for it.
pub fn look(cx: &mut App) {
    let status = cx.global::<Tickets>().status.clone();
    let servers = cx.global_mut::<Servers>();
    if !servers.damaged && servers.schedule.due(&status, SystemTime::now()) {
        read(cx);
    }
}

/// What the directory is asked with, while a valid ticket is held.
pub fn request(cx: &App) -> Option<DiscoveryRequest> {
    let tickets = cx.global::<Tickets>();
    let TicketStatus::Valid(held) = &tickets.status else {
        return None;
    };
    let servers = cx.global::<Servers>();
    Some(DiscoveryRequest {
        principal: held.principal.clone(),
        realm: servers.settings.realm.clone(),
        directory: servers.settings.server.clone(),
        cache: tickets.preferences.cache.clone(),
        kind: servers.settings.kind,
        windows: servers.settings.windows,
    })
}

/// Reads the directory now, with the ticket held.
pub fn read(cx: &mut App) {
    let Some(request) = request(cx) else {
        return;
    };
    let servers = cx.global::<Servers>();
    if servers.running || servers.damaged {
        return;
    }
    cx.update_global(|servers: &mut Servers, _| servers.running = true);
    let reader = request.principal.clone();
    cx.spawn(async move |cx| {
        let found = cx
            .background_executor()
            .spawn(async move { discovery::discover(&request) })
            .await;
        cx.update(|cx| {
            let language = cx.global::<Preferences>().language;
            match found {
                Ok((realm, discovery)) => apply(&reader, &realm, &discovery, cx),
                Err(error) => {
                    logbook::note(&Event::directory_failed(&error));
                    let problem = language.directory_error(&error);
                    cx.update_global(|servers: &mut Servers, _| {
                        servers.running = false;
                        servers.problem = Some(problem);
                    });
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn apply(reader: &str, realm: &str, found: &Discovery, cx: &mut App) {
    let language = cx.global::<Preferences>().language;
    change(cx, |servers| {
        servers.running = false;
        // Said so that nobody wonders why a server stays.
        // Rules that were never read are said apart.
        servers.problem = ((found.rules_read || !found.kind.has_rules()) && !found.is_complete())
            .then(|| language.text(Text::PartialReading).to_owned());
        let changes = servers.inventory.apply(realm, found, SystemTime::now());
        servers.inventory.read_by(reader);
        let inventory = servers.inventory.clone();
        organise(servers, |organisation| {
            organisation.forget(&changes.forgotten);
            organisation.file_arrivals(&inventory, &changes.added);
        });
        if let Some(said) = language.inventory_changes(&changes) {
            servers.notice = Some(said);
        }
    });
}

/// Changes the inventory and writes it.
fn change(cx: &mut App, act: impl FnOnce(&mut Servers)) {
    cx.update_global(|servers: &mut Servers, _| {
        act(servers);
        let written = file("inventory.toml")
            .filter(|_| !servers.damaged)
            .map(|file| servers.inventory.save(&file));
        if let Some(Err(error)) = written {
            servers.problem = Some(error.to_string());
        }
    });
    cx.refresh_windows();
}

/// Changes the organisation and writes it, unless its file could not be read.
fn organise(servers: &mut Servers, act: impl FnOnce(&mut Organisation)) {
    if servers.organisation_problem.is_some() {
        return;
    }
    let before = servers.organisation.clone();
    act(&mut servers.organisation);
    if servers.organisation == before {
        return;
    }
    if let Some(Err(error)) = file("organisation.toml").map(|file| servers.organisation.save(&file))
    {
        servers.problem = Some(error.to_string());
    }
}

/// The catalog as it stands, for a form that offers what exists.
pub fn catalog(cx: &App) -> Catalog {
    let servers = cx.global::<Servers>();
    Catalog::new(&servers.inventory, &servers.organisation)
}

/// Where the password of `sudo` kept for `account` is offered, if it was said.
pub fn sudo_scope(account: &str, cx: &App) -> Option<SudoScope> {
    cx.global::<Servers>()
        .organisation
        .sudo_scope(account)
        .cloned()
}

/// The passwords of `sudo` that no tag reaches any more, with the tags that
/// were to offer them.
pub fn sudo_without_tags(cx: &App) -> Vec<(String, Vec<String>)> {
    let servers = cx.global::<Servers>();
    let catalog = Catalog::new(&servers.inventory, &servers.organisation);
    catalog
        .sudo_without_tags()
        .into_iter()
        .filter_map(|account| match servers.organisation.sudo_scope(&account) {
            Some(SudoScope::Tags(tags)) => Some((account, tags.clone())),
            _ => None,
        })
        .collect()
}

/// Forgets where the password of `sudo` kept for `account` was offered.
pub fn forget_sudo_scope(account: &str, cx: &mut App) {
    cx.update_global(|servers: &mut Servers, _| {
        organise(servers, |organisation| {
            organisation.remove_sudo_scope(account);
        });
    });
}

/// Says where the password of `sudo` kept for `account` is offered, and
/// writes it. Says what prevented it.
pub fn offer_sudo(
    language: Language,
    account: &str,
    scope: SudoScope,
    cx: &mut App,
) -> Option<String> {
    cx.update_global(|servers: &mut Servers, _| {
        if let Some(problem) = &servers.organisation_problem {
            return Some(problem.to_string());
        }
        let mut refused = None;
        organise(servers, |organisation| {
            refused = organisation
                .set_sudo_scope(account, scope)
                .err()
                .map(|error| language.organisation_error(&error));
        });
        refused.or(servers.problem.clone())
    })
}

/// Removes the servers that waited for it.
pub fn confirm_removals(cx: &mut App) {
    change(cx, |servers| {
        servers.inventory.confirm_removals(SystemTime::now());
        servers.notice = None;
    });
}

/// Keeps the servers that would have been removed.
pub fn keep_removals(cx: &mut App) {
    change(cx, |servers| {
        servers.inventory.keep_awaiting();
        servers.notice = None;
    });
}

/// Keeps the realm and directory chosen, and reads them.
pub fn choose(settings: DirectorySettings, cx: &mut App) {
    if let Some(file) = file("directory.toml") {
        // They hold for this run even when they cannot be written.
        let _ = settings.save(&file);
    }
    cx.update_global(|servers: &mut Servers, _| {
        servers.settings = settings;
        if !servers.damaged {
            servers.problem = None;
        }
    });
    read(cx);
}
