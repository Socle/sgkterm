// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Telling the user something while the application is behind other windows: a
//! system notification, asked of the tool the system has for it. Nothing is
//! linked: where the tool is missing nothing is shown.

use std::{
    ffi::OsString,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use crate::system;

/// The icon and the desktop file the Linux packages install: the first gives
/// the logo, the second lets the desktop file the notification under SGKterm.
const ICON: &str = "--icon=com.sgkterm.desktop";
const DESKTOP: &str = "--hint=string:desktop-entry:com.sgkterm.desktop";

/// Whether the system shows notifications under the name of the application.
static OWN: AtomicBool = AtomicBool::new(false);
/// Whether it would not show one, and the user was not told yet.
static REFUSED: AtomicBool = AtomicBool::new(false);
static CHOSEN: OnceLock<Box<dyn Fn(u64) + Send + Sync>> = OnceLock::new();

extern "C" fn told(tag: u64, what: i32) {
    if what == 0 {
        if let Some(chosen) = CHOSEN.get() {
            chosen(tag);
        }
        return;
    }
    // The tool of the system would show it under another name and logo, and a
    // click would open another program: the user is told instead.
    REFUSED.store(true, Ordering::SeqCst);
}

/// Prepares notifications under the name of the application, where the system
/// has them: `chosen` is called with the tag of the one clicked, from any thread.
pub fn start(chosen: impl Fn(u64) + Send + Sync + 'static) {
    if CHOSEN.set(Box::new(chosen)).is_ok() {
        OWN.store(system::notices_start(told), Ordering::SeqCst);
    }
}

/// Asks the right to notify ahead of the first notification, while the user is
/// looking: unseen, the question of the system goes away unanswered.
pub fn ask_permission() {
    if OWN.load(Ordering::SeqCst) {
        system::notices_ask();
    }
}

/// Whether the system refused a notification since this was last asked.
pub fn take_refused() -> bool {
    REFUSED.swap(false, Ordering::SeqCst)
}

/// Shows a notification about what `tag` designates, whose click is told to
/// the one given to [`start`]. A macOS program outside a bundle has no name to
/// show it under: the tool of the system does, and a click leads nowhere; so
/// does a Linux tool too old to hear of clicks.
pub fn show_about(tag: u64, title: &str, body: &str) {
    if cfg!(target_os = "linux") {
        show_and_wait(tag, title, body);
        return;
    }
    if !OWN.load(Ordering::SeqCst) {
        show(title, body);
        return;
    }
    system::notice(title, body, tag);
}

/// The arguments asking `notify-send` to stay until the notification is closed,
/// and to write the name of what was chosen.
pub fn waiting_command(title: &str, body: &str) -> Vec<OsString> {
    [
        "--app-name=SGKterm",
        ICON,
        DESKTOP,
        "--wait",
        "--action=default=SGKterm",
        "--",
        title,
        body,
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Shows a notification and, aside, hears whether it is clicked.
fn show_and_wait(tag: u64, title: &str, body: &str) {
    let arguments = waiting_command(title, body);
    let (title, body) = (title.to_owned(), body.to_owned());
    thread::spawn(move || {
        let answer = Command::new("notify-send")
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        match answer {
            Ok(answer) if answer.status.success() => {
                if answer.stdout.trim_ascii() == b"default"
                    && let Some(chosen) = CHOSEN.get()
                {
                    chosen(tag);
                }
            }
            // A tool that knows neither option shows it the plain way.
            Ok(_) => show(&title, &body),
            Err(_) => {}
        }
    });
}

/// Draws the eye to the application, `application` being the name of its desktop
/// file, until [`calm`]: macOS makes its icon bounce; the docks of Linux that
/// understand it, Ubuntu's and KDE's, mark it urgent.
pub fn attention(application: &str) {
    system::attention(application, true);
}

/// The application is looked at again.
pub fn calm(application: &str) {
    system::attention(application, false);
}

/// The program and arguments that show a notification. The texts are given as
/// arguments, never written into a script, whatever they hold.
pub fn command(title: &str, body: &str) -> (&'static str, Vec<OsString>) {
    if cfg!(target_os = "macos") {
        let args = [
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            "--",
            title,
            body,
        ];
        ("osascript", args.into_iter().map(OsString::from).collect())
    } else {
        let args = ["--app-name=SGKterm", ICON, DESKTOP, "--", title, body];
        (
            "notify-send",
            args.into_iter().map(OsString::from).collect(),
        )
    }
}

/// Shows a notification, without waiting for it. What fails is not told: a
/// system without the tool simply shows nothing.
pub fn show(title: &str, body: &str) {
    let (program, args) = command(title, body);
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    // Reaped aside, so that nothing waits and nothing is left defunct.
    thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(test)]
mod tests {
    use super::{command, waiting_command};

    #[test]
    fn a_linux_notification_bears_the_icon_and_the_name_of_the_application() {
        let args = waiting_command("web", "Finished");
        assert!(args.contains(&"--icon=com.sgkterm.desktop".into()));
        assert!(args.contains(&"--hint=string:desktop-entry:com.sgkterm.desktop".into()));
    }

    #[test]
    fn waiting_for_a_click_keeps_the_texts_apart_too() {
        let args = waiting_command("--help", "x");
        assert_eq!(args[args.len() - 3..], ["--", "--help", "x"]);
        assert!(args.contains(&"--wait".into()));
    }

    #[test]
    fn the_texts_are_arguments_whatever_they_hold() {
        let (_, args) = command("web \"1\" -e 'x'", "done\" & do shell script \"id");
        let args: Vec<String> = args
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.ends_with(&[
            "--".to_owned(),
            "web \"1\" -e 'x'".to_owned(),
            "done\" & do shell script \"id".to_owned()
        ]));
        // The script itself never holds them.
        assert!(
            args.iter()
                .filter(|arg| arg.contains("argv") || arg.contains("end run"))
                .all(|arg| !arg.contains("do shell script"))
        );
    }
}
