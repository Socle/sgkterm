// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SGKterm desktop application.

mod actions;
mod agents;
mod agents_view;
mod appearance;
mod chooser_view;
mod diagnosis_view;
mod dialog_view;
mod editing;
mod field_line;
mod file_window;
mod files_view;
mod find_view;
mod font_view;
mod group_run_view;
mod icons;
mod inventory_view;
mod keys;
mod logbook;
mod main_window;
mod package_notice;
mod palette_view;
mod panel_view;
mod placement;
mod preferences;
mod saved;
mod secrets;
mod servers;
mod settings_view;
mod shortcuts_view;
mod side_view;
mod snippets_view;
mod terminal_element;
mod terminal_view;
mod text_input;
mod text_menu;
mod theme_view;
mod tickets;
mod tunnels_view;
mod ui;
mod updater;
mod vault_view;

use std::{env, fs, os::unix::process::CommandExt, process::Command};

use dialog_view::{DialogEvent, DialogView};
use gpui::{
    App, Bounds, Focusable, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, point,
    prelude::*, px, size,
};
use main_window::MainWindow;
pub use preferences::Preferences;
use sgkterm_core::{
    bundle::{self, Bundle},
    dialog::Dialog,
    instance::{self, Claim, ClaimError},
    journal::Event,
    kerberos_config::Store,
};

/// Starts the program anew with the environment Kerberos is to read before
/// anything else runs: that of its bundle, and what SGKterm holds of the
/// configuration, listed even while there is nothing in it.
fn enter_environment() {
    let current = |name: &str| env::var(name).ok();
    let Some((executable, folder)) = env::current_exe().ok().zip(preferences::folder()) else {
        return;
    };
    let application = Store::new(&folder).produced();
    let environment = if let Some(bundle) = Bundle::of(&executable) {
        let plugins = folder.join("bundle.krb5.conf");
        let written =
            fs::create_dir_all(&folder).and_then(|()| fs::write(&plugins, bundle.configuration()));
        written
            .ok()
            .and_then(|()| bundle.environment(&plugins, &application, current))
    } else if cfg!(target_os = "linux") {
        bundle::system_environment(&application, current)
    } else {
        None
    };
    if let Some(environment) = environment.filter(|set| !bundle::is_set(set, current)) {
        // Only returns on failure: the application then starts as it is.
        let _ = Command::new(executable)
            .args(env::args_os().skip(1))
            .envs(environment)
            .exec();
    }
}

/// Says that SGKterm is already open with the same files, and leaves.
fn already_open() {
    gpui_platform::application().run(|cx: &mut App| {
        appearance::load_fonts(cx);
        let preferences = Preferences::load();
        let language = preferences.language;
        cx.set_global(preferences);
        cx.set_global(appearance::Themes::load());
        let fonts = appearance::Fonts::load(cx);
        cx.set_global(fonts);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(520.0), px(240.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(preferences::EDITION.name().into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        cx.open_window(options, move |window, cx| {
            let dialog = Dialog::already_open(language, preferences::EDITION);
            let view = cx.new(|cx| DialogView::new(dialog, cx));
            cx.subscribe(&view, |_, _: &DialogEvent, cx| cx.quit())
                .detach();
            window.focus(&view.read(cx).focus_handle(cx), cx);
            view
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// Ends the application, after asking when that would cut a transfer short.
fn quit(cx: &mut App) {
    let asked = cx.windows().into_iter().any(|window| {
        window
            .downcast::<main_window::MainWindow>()
            .and_then(|main| {
                main.update(cx, |main, window, cx| main.ask_to_leave(true, window, cx))
                    .ok()
            })
            .unwrap_or(false)
    });
    if !asked {
        cx.quit();
    }
}

fn main() {
    if env::args().nth(1).as_deref() == Some("--version") {
        println!("sgkterm {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Lets a packaging step refuse a build made to be tried.
    if env::args().nth(1).as_deref() == Some("--edition") {
        println!("{}", preferences::EDITION.name());
        return;
    }
    // Before the interface exists: a key held down repeats the letter.
    sgkterm_macos::repeat_held_keys();
    enter_environment();
    let folder = preferences::folder();
    // Asked before anything is written there.
    let first = folder.as_deref().is_some_and(instance::is_first_start);
    // Held until the application ends. A folder that cannot be claimed for
    // another reason is used all the same, and says its problems as it can.
    let _claim = match folder.as_deref().map(Claim::of) {
        Some(Err(ClaimError::AlreadyOpen)) => return already_open(),
        claim => claim,
    };
    // Before anything is marked or read there. What fails leaves the former
    // files where they are.
    if let (Some(former), Some(folder)) = (preferences::former_folder(), &folder) {
        let _ = instance::take_over(&former, folder);
    }
    if let Some(folder) = &folder {
        // Only decides whether files are offered again.
        let _ = instance::mark_started(folder);
    }
    // What an earlier run left to edit was written back or kept apart.
    editing::sweep();
    logbook::watch_faults();
    logbook::note(&Event::Started {
        version: env!("CARGO_PKG_VERSION"),
        edition: preferences::EDITION,
    });
    // A new folder may start from the files of another version.
    let offer = first && preferences::files_source().is_some();
    // Before the files are read: what another computer changed takes their
    // place. What fails or needs a choice is said once the window is there.
    if let Some(own) = preferences::folder() {
        let _ = sgkterm_core::file_sync::pass_over(&own, sgkterm_core::file_sync::Moment::Starting);
    }
    gpui_platform::application().run(move |cx: &mut App| {
        appearance::load_fonts(cx);
        let preferences = Preferences::load();
        cx.set_global(preferences);
        updater::start(cx);
        package_notice::start(cx);
        actions::install(cx);
        cx.set_global(appearance::Themes::load());
        let fonts = appearance::Fonts::load(cx);
        cx.set_global(fonts);
        cx.set_global(secrets::Secrets::load());
        secrets::watch(cx);
        cx.set_global(tickets::Tickets::load());
        cx.set_global(servers::Servers::load(cx));
        agents::start(cx);
        tickets::watch(cx);
        cx.observe_keystrokes(|_, _, cx| secrets::activity(cx))
            .detach();
        cx.on_action(|_: &actions::Quit, cx| quit(cx));
        cx.on_action(|_: &actions::Hide, cx| cx.hide());
        cx.on_action(|_: &actions::HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &actions::ShowAll, cx| cx.unhide_other_apps());
        cx.on_action(|_: &actions::ShowLogs, cx| logbook::show(cx));
        cx.on_app_quit(|_| {
            logbook::note(&Event::Stopped);
            async {}
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let smallest = size(px(480.0), px(320.0));
        let (bounds, display) = placement::opening(size(px(1000.0), px(640.0)), smallest, cx);
        // On macOS the bar of the application takes the place of the title bar,
        // and moves the window itself.
        let own_bar = cfg!(target_os = "macos");
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id: display,
            window_min_size: Some(smallest),
            titlebar: Some(TitlebarOptions {
                title: Some("SGKterm".into()),
                appears_transparent: own_bar,
                traffic_light_position: own_bar.then(|| {
                    point(
                        px(main_window::TRAFFIC_LIGHTS),
                        px(main_window::TRAFFIC_LIGHTS),
                    )
                }),
            }),
            app_owns_titlebar_drag: own_bar,
            // What ties the window of a Linux desktop to its name and icon.
            app_id: Some(preferences::EDITION.identifier().into()),
            ..WindowOptions::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                placement::remember(window, cx);
                let mut main = MainWindow::new(window, cx);
                if offer {
                    main.offer_files(window, cx);
                }
                main
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
