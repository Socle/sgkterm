// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Commands of the application, with their shortcuts and menus.

use std::{path::PathBuf, rc::Rc};

use gpui::{Action, App, Global, KeyBinding, Menu, MenuItem, SystemMenuType, actions};
use sgkterm_core::{
    i18n::{Language, Text},
    journal::Event,
    menu::{Command, SECTIONS, TerminalPlace, available_in_menu_bar},
    shortcuts::{Shortcuts, System},
    text_edit::clipboard_keys,
};

use crate::{Preferences, logbook, preferences, text_menu, updater};

actions!(
    sgkterm,
    [
        NewTab,
        CloseTab,
        SplitColumns,
        SplitRows,
        BalancePanes,
        PaneToTab,
        ClosePane,
        PaneLeft,
        PaneRight,
        PaneUp,
        PaneDown,
        ToggleSync,
        ShowWorkspaces,
        ShowSnippets,
        ShowTunnels,
        ShowFiles,
        ShowLogs,
        Diagnose,
        Reconnect,
        MachineSummary,
        ShowPalette,
        CheckForUpdates,
        AutomaticUpdates,
        SaveWorkspace,
        TogglePane,
        NextTab,
        PreviousTab,
        QuickConnect,
        ChooseTheme,
        ChooseFont,
        TextLarger,
        TextSmaller,
        TextUsual,
        ShowShortcuts,
        ShowVault,
        LockVault,
        ChangeMasterPassword,
        ReplaceVault,
        ShowKeys,
        ShowTicket,
        ShowServers,
        Copy,
        Cut,
        Paste,
        SelectAll,
        Find,
        FindOlder,
        FindNewer,
        About,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        ToggleFullScreen,
        CloseWindow,
        CopyData,
        Synchronise,
        ShowSettings,
        ShowKerberos,
        Quit
    ]
);

/// The action a command of the core stands for.
pub fn of(command: Command) -> Box<dyn Action> {
    match command {
        Command::NewTab => Box::new(NewTab),
        Command::QuickConnect => Box::new(QuickConnect),
        Command::CloseTab => Box::new(CloseTab),
        Command::NextTab => Box::new(NextTab),
        Command::PreviousTab => Box::new(PreviousTab),
        Command::SaveWorkspace => Box::new(SaveWorkspace),
        Command::SplitColumns => Box::new(SplitColumns),
        Command::SplitRows => Box::new(SplitRows),
        Command::BalancePanes => Box::new(BalancePanes),
        Command::PaneToTab => Box::new(PaneToTab),
        Command::ClosePane => Box::new(ClosePane),
        Command::PaneLeft => Box::new(PaneLeft),
        Command::PaneRight => Box::new(PaneRight),
        Command::PaneUp => Box::new(PaneUp),
        Command::PaneDown => Box::new(PaneDown),
        Command::ToggleSync => Box::new(ToggleSync),
        Command::TogglePane => Box::new(TogglePane),
        Command::ShowServers => Box::new(ShowServers),
        Command::ShowWorkspaces => Box::new(ShowWorkspaces),
        Command::ShowSnippets => Box::new(ShowSnippets),
        Command::ShowTunnels => Box::new(ShowTunnels),
        Command::ShowFiles => Box::new(ShowFiles),
        Command::ShowLogs => Box::new(ShowLogs),
        Command::Reconnect => Box::new(Reconnect),
        Command::Diagnose => Box::new(Diagnose),
        Command::Summary => Box::new(MachineSummary),
        Command::Palette => Box::new(ShowPalette),
        Command::CheckForUpdates => Box::new(CheckForUpdates),
        Command::AutomaticUpdates => Box::new(AutomaticUpdates),
        Command::Copy => Box::new(Copy),
        Command::Cut => Box::new(Cut),
        Command::Paste => Box::new(Paste),
        Command::Find => Box::new(Find),
        Command::FindOlder => Box::new(FindOlder),
        Command::FindNewer => Box::new(FindNewer),
        Command::ShowVault => Box::new(ShowVault),
        Command::LockVault => Box::new(LockVault),
        Command::ChangeMasterPassword => Box::new(ChangeMasterPassword),
        Command::ReplaceVault => Box::new(ReplaceVault),
        Command::ShowKeys => Box::new(ShowKeys),
        Command::ShowTicket => Box::new(ShowTicket),
        Command::Themes => Box::new(ChooseTheme),
        Command::Fonts => Box::new(ChooseFont),
        Command::TextLarger => Box::new(TextLarger),
        Command::TextSmaller => Box::new(TextSmaller),
        Command::TextUsual => Box::new(TextUsual),
        Command::Shortcuts => Box::new(ShowShortcuts),
        Command::Settings => Box::new(ShowSettings),
        Command::KerberosConfiguration => Box::new(ShowKerberos),
        Command::About => Box::new(About),
        Command::Hide => Box::new(Hide),
        Command::HideOthers => Box::new(HideOthers),
        Command::ShowAll => Box::new(ShowAll),
        Command::Minimize => Box::new(Minimize),
        Command::Zoom => Box::new(Zoom),
        Command::ToggleFullScreen => Box::new(ToggleFullScreen),
        Command::CloseWindow => Box::new(CloseWindow),
        Command::Quit => Box::new(Quit),
    }
}

/// The shortcuts in force.
pub struct Keys {
    pub shortcuts: Shortcuts,
    /// Why their file was not read. It is then never written over.
    pub problem: Option<String>,
}

impl Global for Keys {}

const FILE: &str = "shortcuts.toml";

fn file() -> Option<PathBuf> {
    Some(preferences::folder()?.join(FILE))
}

/// Reads the shortcuts, binds them to the keyboard in use and fills the menu
/// bar, then does so again whenever the keyboard changes.
pub fn install(cx: &mut App) {
    let system = System::here();
    let language = cx.global::<Preferences>().language;
    let loaded = file().map(|file| Shortcuts::load(&file, system));
    let keys = match loaded {
        Some(Ok(shortcuts)) => Keys {
            shortcuts,
            problem: None,
        },
        other => Keys {
            shortcuts: Shortcuts::new(system),
            problem: other.and_then(Result::err).map(|error| {
                logbook::note(&Event::FileRefused { file: FILE });
                language.file_left_alone(FILE, &error)
            }),
        },
    };
    cx.set_global(keys);
    follow_keyboard(cx);
    cx.on_keyboard_layout_change(follow_keyboard).detach();
}

/// Moves the defaults to where the keyboard types them, and binds them anew.
fn follow_keyboard(cx: &mut App) {
    let layout = cx
        .keyboard_mapper()
        .get_key_equivalents()
        .map(|keys| keys.iter().map(|(&us, &typed)| (us, typed)).collect())
        .unwrap_or_default();
    cx.global_mut::<Keys>().shortcuts.follow_layout(layout);
    apply(cx);
}

/// The keys of the clipboard in the views that hold a text field, where the
/// system binds them apart from those of the terminal.
fn clipboard_bindings(cx: &App) -> Vec<KeyBinding> {
    const FIELDS: &str = "Dialog || Find || Palette || Snippets";
    let fields = gpui::KeyBindingContextPredicate::parse(FIELDS)
        .ok()
        .map(Rc::from);
    clipboard_keys(System::here())
        .iter()
        .filter_map(|&(chord, asked)| {
            let action = text_menu::action(asked);
            KeyBinding::load(chord, action, fields.clone(), false, None, cx).ok()
        })
        .collect()
}

/// Binds the shortcuts and shows them in the menus.
fn apply(cx: &mut App) {
    let shortcuts = cx.global::<Keys>().shortcuts.clone();
    let bindings: Vec<KeyBinding> = Command::ALL
        .into_iter()
        .flat_map(|command| {
            shortcuts
                .of(command)
                .into_iter()
                .map(move |chord| (command, chord.to_string()))
        })
        // The chords of the core are all read; one that was not would only be
        // left unbound.
        .filter_map(|(command, chord)| {
            KeyBinding::load(&chord, of(command), None, false, None, cx).ok()
        })
        .collect();
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    cx.bind_keys(clipboard_bindings(cx));
    refill_menus(cx);
}

/// What the terminal in front holds, which decides the lines of the menu bar
/// that wait for one.
#[derive(Default)]
pub struct MenuPlace(pub TerminalPlace);

impl Global for MenuPlace {}

/// Tells the menu bar what the window holds now, and fills it anew if that is
/// not what it was filled for.
pub fn follow_place(place: TerminalPlace, cx: &mut App) {
    if cx
        .try_global::<MenuPlace>()
        .is_none_or(|held| held.0 != place)
    {
        cx.set_global(MenuPlace(place));
        refill_menus(cx);
    }
}

/// Fills the menu bar anew, with what is now ticked.
pub fn refill_menus(cx: &mut App) {
    set_menus(cx.global::<Preferences>().language, cx);
}

/// Keeps changed shortcuts and puts them in force, or says why they are not.
pub fn change(shortcuts: Shortcuts, cx: &mut App) -> Result<(), String> {
    if let Some(problem) = &cx.global::<Keys>().problem {
        return Err(problem.clone());
    }
    let language = cx.global::<Preferences>().language;
    let file = file().ok_or_else(|| language.text(Text::NoHomeFolder).to_owned())?;
    shortcuts.save(&file).map_err(|error| error.to_string())?;
    cx.global_mut::<Keys>().shortcuts = shortcuts;
    apply(cx);
    Ok(())
}

/// Fills the menu bar.
fn set_menus(language: Language, cx: &mut App) {
    let updates = updater::state(cx);
    let place = cx
        .try_global::<MenuPlace>()
        .map_or_else(TerminalPlace::default, |held| held.0);
    let item = |command: Command| MenuItem::Action {
        name: language.text(command.label()).into(),
        action: of(command),
        os_action: None,
        checked: command == Command::AutomaticUpdates && updates == Some(true),
        disabled: !available_in_menu_bar(command, place),
    };
    use Command as C;
    // The menu of the application, as macOS lays it out.
    let mut application = vec![item(C::About)];
    // Only a build that carries an update engine has what to say about it.
    if updates.is_some() {
        application.push(item(C::CheckForUpdates));
        application.push(item(C::AutomaticUpdates));
    }
    application.extend([
        MenuItem::separator(),
        item(C::Settings),
        item(C::Shortcuts),
        MenuItem::separator(),
        MenuItem::os_submenu(language.text(Text::ServicesMenu), SystemMenuType::Services),
        MenuItem::separator(),
        item(C::Hide),
        item(C::HideOthers),
        item(C::ShowAll),
        MenuItem::separator(),
    ]);
    application.push(MenuItem::action(
        language.text(Text::SynchroniseMenu),
        Synchronise,
    ));
    if preferences::files_source().is_some() {
        application.push(MenuItem::action(
            language.text(Text::CopyDataMenu),
            CopyData,
        ));
        application.push(MenuItem::separator());
    }
    application.push(item(C::Quit));
    let sections = SECTIONS.into_iter().map(|(title, groups)| {
        let mut items = Vec::new();
        for group in groups {
            if !items.is_empty() {
                items.push(MenuItem::separator());
            }
            items.extend(group.iter().copied().map(item));
        }
        Menu::new(language.text(title)).items(items)
    });
    let own = Menu::new(language.text(Text::ApplicationMenu)).items(application);
    cx.set_menus(std::iter::once(own).chain(sections));
}
