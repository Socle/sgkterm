// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! On Linux, the package manager updates the application: it is told, once per
//! version, that one is waiting. Nothing is fetched by the application itself:
//! the package manager is asked what it already knows.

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
    use std::{
        fs,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    use gpui::App;
    use sgkterm_core::{edition::Edition, package_update};

    use crate::{Preferences, preferences};

    /// What the notification stands for; no pane has that number.
    const TAG: u64 = u64::MAX - 1;
    /// Left alone after the start, so that nothing slows it.
    const FIRST: Duration = Duration::from_secs(90);
    /// Between two looks: twice a day.
    const EVERY: Duration = Duration::from_secs(12 * 60 * 60);

    pub(super) fn start(cx: &mut App) {
        // A build made to be tried does not come from the packages.
        if preferences::EDITION != Edition::Published {
            return;
        }
        let language = cx.global::<Preferences>().language;
        thread::spawn(move || {
            thread::sleep(FIRST);
            loop {
                look(language);
                thread::sleep(EVERY);
            }
        });
    }

    fn look(language: sgkterm_core::i18n::Language) {
        let current = env!("CARGO_PKG_VERSION");
        let Some((candidate, command)) = candidate() else {
            return;
        };
        let told = preferences::folder().map(|folder| folder.join("update-told"));
        let before = told
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok())
            .map(|text| text.trim().to_owned());
        if !package_update::should_tell(&candidate, current, before.as_deref()) {
            return;
        }
        sgkterm_macos::notice::show_about(
            TAG,
            &language.update_available(&candidate),
            &language.update_with(command),
        );
        if let Some(file) = told {
            let _ = fs::write(file, format!("{candidate}\n"));
        }
    }

    /// The version the package manager offers, and the command that installs it.
    fn candidate() -> Option<(String, &'static str)> {
        if let Some(output) = ask("apt-cache", &["policy", "sgkterm"]) {
            return package_update::candidate_from_apt(&output)
                .map(|version| (version, "sudo apt update && sudo apt upgrade sgkterm"));
        }
        // A user has no cache of their own to read: the one `dnf` keeps for the
        // system, which its timer refreshes, is read instead.
        let cache = ["/var/cache/libdnf5", "/var/cache/dnf"]
            .into_iter()
            .find(|folder| std::path::Path::new(folder).is_dir())?;
        let output = ask(
            "dnf",
            &[
                "--cacheonly",
                "--quiet",
                &format!("--setopt=cachedir={cache}"),
                "repoquery",
                "--upgrades",
                "--queryformat",
                "%{version}\\n",
                "sgkterm",
            ],
        )?;
        package_update::candidate_from_dnf(&output)
            .map(|version| (version, "sudo dnf upgrade sgkterm"))
    }

    /// What a program writes, when it exists and succeeds.
    fn ask(program: &str, arguments: &[&str]) -> Option<String> {
        let answer = Command::new(program)
            .args(arguments)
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
