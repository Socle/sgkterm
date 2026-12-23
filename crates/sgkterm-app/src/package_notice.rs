// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! On Linux, the package manager updates the application, which only says that a
//! newer version is served: it asks the repository, and what the package manager
//! already knows. It fetches no package.

use gpui::App;

/// Starts looking for a newer version, where the application comes from a
/// package. Does nothing elsewhere.
pub fn start(cx: &mut App) {
    #[cfg(target_os = "linux")]
    linux::start(cx);
    #[cfg(not(target_os = "linux"))]
    let _ = cx;
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{fs, path::PathBuf, process::Stdio, thread, time::Duration};

    use gpui::{App, UpdateGlobal as _};
    use sgkterm_core::{
        edition::Edition,
        i18n::{Language, Text},
        package_update::{self, Found},
    };

    use crate::{Preferences, actions, preferences, updater::Updates};

    /// What the notification stands for; no pane has that number.
    const TAG: u64 = u64::MAX - 1;
    /// Left alone after the start, so that nothing slows it.
    const FIRST: Duration = Duration::from_secs(90);
    /// Between two looks: twice a day.
    const EVERY: Duration = Duration::from_secs(12 * 60 * 60);

    /// What a look brought back, and whether the user asked for it.
    struct Look {
        found: Found,
        command: &'static str,
        asked: bool,
    }

    /// The file whose presence stops the looks no one asked for.
    fn off() -> Option<PathBuf> {
        preferences::folder().map(|folder| folder.join("update-check-off"))
    }

    fn automatic() -> bool {
        !off().is_some_and(|file| file.exists())
    }

    pub(super) fn start(cx: &mut App) {
        // A build made to be tried does not come from the packages.
        if preferences::EDITION != Edition::Published {
            return;
        }
        cx.set_global(Updates::looking(automatic()));
        let (looked, looks) = async_channel::unbounded::<Look>();
        let again = looked.clone();
        cx.on_action(move |_: &actions::CheckForUpdates, _| {
            let looked = again.clone();
            thread::spawn(move || looked.send_blocking(look(true)));
        });
        cx.on_action(|_: &actions::AutomaticUpdates, cx| toggle(cx));
        thread::spawn(move || {
            thread::sleep(FIRST);
            loop {
                // Read each time: the setting may have changed.
                if automatic() && looked.send_blocking(look(false)).is_err() {
                    return;
                }
                thread::sleep(EVERY);
            }
        });
        cx.spawn(async move |cx| {
            while let Ok(look) = looks.recv().await {
                cx.update(|cx| say(look, cx));
            }
        })
        .detach();
    }

    fn toggle(cx: &mut App) {
        let automatic = !cx.global::<Updates>().automatic;
        if let Some(file) = off() {
            // A setting that cannot be kept holds until the application is quit.
            let _ = if automatic {
                fs::remove_file(file)
            } else {
                fs::write(file, "")
            };
        }
        Updates::update_global(cx, |updates, _| updates.automatic = automatic);
        actions::refill_menus(cx);
    }

    /// Says what was found: in the windows, and, for a version not told of yet,
    /// by a notification of the desktop.
    fn say(look: Look, cx: &mut App) {
        let language = cx.global::<Preferences>().language;
        let notice = match &look.found {
            Found::Newer(version) => {
                tell_the_desktop(version, look.command, language);
                Some(format!(
                    "{}. {}",
                    language.update_available(version),
                    language.update_with(look.command)
                ))
            }
            // Said only to who asked.
            Found::UpToDate => look.asked.then(|| language.text(Text::UpToDate).to_owned()),
            Found::Unknown => look
                .asked
                .then(|| language.text(Text::UpdateUnchecked).to_owned()),
        };
        if let Some(notice) = notice {
            cx.global_mut::<Updates>().notice = Some(notice);
            cx.refresh_windows();
        }
    }

    /// Once per version.
    fn tell_the_desktop(version: &str, command: &str, language: Language) {
        let told = preferences::folder().map(|folder| folder.join("update-told"));
        let before = told
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok())
            .map(|text| text.trim().to_owned());
        if !package_update::should_tell(version, env!("CARGO_PKG_VERSION"), before.as_deref()) {
            return;
        }
        sgkterm_macos::notice::show_about(
            TAG,
            &language.update_available(version),
            &language.update_with(command),
        );
        if let Some(file) = told {
            let _ = fs::write(file, format!("{version}\n"));
        }
    }

    /// Asks the repository, and what the package manager already knows.
    fn look(asked: bool) -> Look {
        let published = ask(package_update::published_query())
            .and_then(|answer| package_update::published_version(&answer));
        let (cached, command) = cached();
        Look {
            found: package_update::found(
                env!("CARGO_PKG_VERSION"),
                published.as_deref(),
                cached.as_deref(),
            ),
            command,
            asked,
        }
    }

    /// The version the package manager offers, if it knows one, and the command
    /// that installs a newer one.
    fn cached() -> (Option<String>, &'static str) {
        const APT: &str = "sudo apt update && sudo apt upgrade sgkterm";
        const DNF: &str = "sudo dnf upgrade --refresh sgkterm";
        let apt = package_update::query("apt-cache", &["policy", "sgkterm"]);
        if let Some(output) = ask(apt) {
            return (package_update::candidate_from_apt(&output), APT);
        }
        // A user has no cache of their own to read: the one `dnf` keeps for the
        // system, which its timer refreshes, is read instead.
        let Some(cache) = ["/var/cache/libdnf5", "/var/cache/dnf"]
            .into_iter()
            .find(|folder| std::path::Path::new(folder).is_dir())
        else {
            return (None, DNF);
        };
        let cachedir = format!("--setopt=cachedir={cache}");
        let dnf = package_update::query(
            "dnf",
            &[
                "--cacheonly",
                "--quiet",
                &cachedir,
                "repoquery",
                "--upgrades",
                "--queryformat",
                "%{version}\\n",
                "sgkterm",
            ],
        );
        (
            ask(dnf).and_then(|output| package_update::candidate_from_dnf(&output)),
            DNF,
        )
    }

    /// What a program writes, when it exists and succeeds.
    fn ask(mut program: std::process::Command) -> Option<String> {
        let answer = program
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        answer
            .status
            .success()
            .then(|| String::from_utf8_lossy(&answer.stdout).into_owned())
    }
}
