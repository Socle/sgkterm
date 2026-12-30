// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing the settings file.

use std::fs;

use sgkterm_core::{
    i18n::Language,
    patterns::{Colour, Pattern},
    settings::{
        LARGEST_FONT_SIZE, SMALLEST_FONT_SIZE, Settings, TicketDelegation, USUAL_FONT_SIZE, zoomed,
    },
};

fn pattern(text: &str, colour: Colour) -> Pattern {
    Pattern {
        text: text.to_owned(),
        colour,
    }
}

#[test]
fn what_was_chosen_is_read_back() {
    let settings = Settings {
        history_lines: 500,
        language: Some(Language::French),
        option_as_meta: true,
        ticket_delegation: TicketDelegation::TrustedServers,
        kerberos_ca_file: Some("/etc/test/ca.pem".into()),
        notify_after: Some(10),
        notify_after_ssh: Some(20),
        follow_server_commands: Some(false),
        shell_marks: false,
        lock_after: Some(30),
        highlight: vec![pattern("error", Colour::Red), pattern("ok", Colour::Green)],
        ssh_agent: Some("/run/agent.sock".into()),
        font: Some("Fira Code".into()),
        font_size: Some(17),
    };
    let text = settings.rewritten("").unwrap();
    assert_eq!(Settings::parse(&text).unwrap(), settings);
}

#[test]
fn nothing_changed_leaves_the_file_as_it_was() {
    let text =
        "# mine\nhistory_lines = 200000 # a lot\n\n[[highlight]]\ntext = 'x'\ncolour = \"red\"\n";
    let settings = Settings::parse(text).unwrap();
    assert_eq!(settings.rewritten(text).unwrap(), text);
}

#[test]
fn a_change_keeps_the_comments() {
    let text = "# my settings\nhistory_lines = 100 # short\n# told after\nnotify_after = 10\noption_as_meta = false\n\n# words\n[[highlight]]\n# the bad one\ntext = \"error\"\ncolour = \"red\"\n";
    let mut settings = Settings::parse(text).unwrap();
    settings.history_lines = 900;
    settings.notify_after = None;
    settings.highlight.push(pattern("warn", Colour::Yellow));
    let new = settings.rewritten(text).unwrap();
    for kept in [
        "# my settings",
        "history_lines = 900 # short",
        "# told after",
        "# words",
        "# the bad one",
    ] {
        assert!(new.contains(kept), "{kept} lost in:\n{new}");
    }
    assert!(new.contains("notify_after = 0"), "{new}");
    assert_eq!(Settings::parse(&new).unwrap(), settings);
}

#[test]
fn removed_words_and_the_system_language_leave_the_file() {
    let text = "language = \"fr\"\nhighlight = [{ text = \"a\", colour = \"blue\" }]\n";
    let new = Settings::default().rewritten(text).unwrap();
    assert!(
        !new.contains("language") && !new.contains("highlight"),
        "{new}"
    );
    assert_eq!(Settings::parse(&new).unwrap(), Settings::default());
}

#[test]
fn a_file_that_cannot_be_applied_is_not_written_over() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.toml");
    fs::write(&file, "unknown = 1\n").unwrap();
    assert!(Settings::default().save(&file).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "unknown = 1\n");
}

#[test]
fn an_agent_that_is_not_a_socket_is_refused_and_not_written() {
    for bad in ["relative.sock", "~other/x", "/run/a\nb"] {
        let text = format!("ssh_agent = {bad:?}\n");
        assert!(Settings::parse(&text).is_err(), "{bad:?} was read");
        let settings = Settings {
            ssh_agent: Some(bad.to_owned()),
            ..Settings::default()
        };
        assert!(settings.rewritten("").is_err(), "{bad:?} was written");
    }
    for good in ["/run/agent.sock", "~/agent.sock", "none"] {
        let settings = Settings::parse(&format!("ssh_agent = {good:?}\n")).unwrap();
        assert_eq!(settings.ssh_agent.as_deref(), Some(good));
    }
    // Empty takes the setting out of the file.
    let settings = Settings::default();
    let text = settings
        .rewritten("ssh_agent = \"/run/agent.sock\"\n")
        .unwrap();
    assert!(!text.contains("ssh_agent"), "{text}");
}

#[test]
fn what_would_be_refused_at_reading_is_not_written() {
    let settings = Settings {
        highlight: vec![pattern("", Colour::Red)],
        ..Settings::default()
    };
    assert!(settings.rewritten("").is_err());
}

#[test]
fn saving_makes_the_folder_and_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("new/settings.toml");
    let settings = Settings {
        notify_after: Some(30),
        ..Settings::default()
    };
    settings.save(&file).unwrap();
    assert_eq!(Settings::load(&file).unwrap(), settings);
}

#[test]
fn local_shells_signal_their_commands_unless_told_not_to() {
    let usual = Settings::default();
    assert!(usual.signals_local_commands());
    assert_eq!(usual.notify_after(false), Some(30));
    // Signals also serve to go through the history: no notice is needed.
    let quiet = Settings::parse("notify_after = 0").unwrap();
    assert_eq!(quiet.notify_after(false), None);
    assert!(quiet.signals_local_commands());
    let own = Settings::parse("shell_marks = false").unwrap();
    assert!(!own.signals_local_commands());
}

#[test]
fn servers_are_typed_into_only_when_asked_to() {
    assert!(!Settings::default().signals_server_commands());
    // The wait of local terminals says nothing of servers.
    let local = Settings::parse("notify_after = 10").unwrap();
    assert_eq!(local.notify_after(true), None);
    assert!(!local.signals_server_commands());
    let told = Settings::parse("notify_after_ssh = 10").unwrap();
    assert_eq!(told.notify_after(true), Some(10));
    assert!(told.signals_server_commands());
    let own = Settings::parse("notify_after_ssh = 10\nshell_marks = false").unwrap();
    assert!(!own.signals_server_commands());
}

#[test]
fn a_local_wait_taken_away_is_written_as_never() {
    let settings = Settings {
        notify_after: None,
        ..Settings::default()
    };
    let written = settings.rewritten("").unwrap();
    assert!(written.contains("notify_after = 0"), "{written}");
    assert_eq!(Settings::parse(&written).unwrap(), settings);
}

/// A writing cut short must not leave half a file: the new one takes the place
/// of the old at once. What the user made of the file stays: a link to a file
/// kept elsewhere, and who may read it.
#[cfg(unix)]
#[test]
fn saving_replaces_the_file_at_once_and_keeps_its_link_and_mode() {
    use std::{fs, os::unix::fs::PermissionsExt};

    use sgkterm_core::settings::Settings;

    let folder = tempfile::tempdir().unwrap();
    let kept = folder.path().join("dotfiles.toml");
    let link = folder.path().join("settings.toml");
    let before = folder.path().join("before.toml");
    fs::write(&kept, "# mine\nhistory_lines = 100\n").unwrap();
    fs::set_permissions(&kept, fs::Permissions::from_mode(0o640)).unwrap();
    std::os::unix::fs::symlink(&kept, &link).unwrap();
    // A second name of the old file, which a writing in place would change too.
    fs::hard_link(&kept, &before).unwrap();

    let mut settings = Settings::load(&link).unwrap();
    settings.history_lines = 200;
    settings.save(&link).unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    let written = fs::read_to_string(&kept).unwrap();
    assert_eq!(written, "# mine\nhistory_lines = 200\n");
    let mode = fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    let old = fs::read_to_string(&before).unwrap();
    assert_eq!(old, "# mine\nhistory_lines = 100\n");
}

#[test]
fn alt_is_meta_wherever_no_option_key_types_characters() {
    let mut settings = Settings::default();
    assert_eq!(settings.alt_is_meta(), !cfg!(target_os = "macos"));
    settings.option_as_meta = true;
    assert!(settings.alt_is_meta());
}

#[test]
fn the_vault_locks_after_a_quarter_of_an_hour_unless_told_otherwise() {
    assert_eq!(Settings::default().lock_after, Some(15));
    assert_eq!(Settings::parse("").unwrap().lock_after, Some(15));
    assert_eq!(
        Settings::parse("lock_after = 5").unwrap().lock_after,
        Some(5)
    );
    // Zero is never, and a day is the longest.
    assert_eq!(Settings::parse("lock_after = 0").unwrap().lock_after, None);
    assert_eq!(
        Settings::parse("lock_after = 100000").unwrap().lock_after,
        Some(1440)
    );
}

#[test]
fn never_locking_is_written_as_zero_and_read_back() {
    let mut settings = Settings {
        lock_after: None,
        ..Settings::default()
    };
    let new = settings.rewritten("").unwrap();
    assert!(new.contains("lock_after = 0"), "{new}");
    assert_eq!(Settings::parse(&new).unwrap(), settings);
    // Back to the usual time, it is written, not left to a missing key.
    settings.lock_after = Some(15);
    let back = settings.rewritten(&new).unwrap();
    assert_eq!(Settings::parse(&back).unwrap().lock_after, Some(15));
    // Left alone, a file is not touched.
    assert_eq!(Settings::default().rewritten("").unwrap(), "");
}

#[test]
fn the_font_of_the_terminals_is_a_name_read_and_written_with_care() {
    assert_eq!(Settings::default().font, None);
    let settings = Settings::parse("font = \"Fira Code\"\n").unwrap();
    assert_eq!(settings.font.as_deref(), Some("Fira Code"));
    // A name that is none is refused, in the file and on its way to it.
    for bad in ["", "   ", "a\nb", &"x".repeat(101)] {
        let text = format!("font = {bad:?}\n");
        assert!(Settings::parse(&text).is_err(), "{bad:?} was read");
        let settings = Settings {
            font: Some(bad.to_owned()),
            ..Settings::default()
        };
        assert!(settings.rewritten("").is_err(), "{bad:?} was written");
    }
    // Written beside what the user wrote, and taken out when none is chosen.
    let settings = Settings {
        font: Some("Menlo".to_owned()),
        ..Settings::default()
    };
    let text = settings.rewritten("# mine\nhistory_lines = 10\n").unwrap();
    assert!(
        text.contains("# mine") && text.contains("font = \"Menlo\""),
        "{text}"
    );
    let back = Settings::default().rewritten(&text).unwrap();
    assert!(!back.contains("font"), "{back}");
}

#[test]
fn the_size_of_the_font_is_read_kept_within_limits_and_written_with_care() {
    assert_eq!(Settings::default().font_size, None);
    assert_eq!(Settings::default().text_size(), USUAL_FONT_SIZE);
    let read = |text: &str| Settings::parse(text).unwrap().font_size;
    assert_eq!(read("font_size = 18\n"), Some(18));
    // Too small or too large is brought within what can be read.
    assert_eq!(read("font_size = 2\n"), Some(SMALLEST_FONT_SIZE));
    assert_eq!(read("font_size = 400\n"), Some(LARGEST_FONT_SIZE));
    assert!(Settings::parse("font_size = \"big\"\n").is_err());
    // Written beside what the user wrote, and taken out when none is chosen.
    let settings = Settings {
        font_size: Some(20),
        ..Settings::default()
    };
    assert_eq!(settings.text_size(), 20);
    let text = settings.rewritten("# mine\nhistory_lines = 10\n").unwrap();
    assert!(
        text.contains("# mine") && text.contains("font_size = 20"),
        "{text}"
    );
    let back = Settings::default().rewritten(&text).unwrap();
    assert!(!back.contains("font_size"), "{back}");
}

#[test]
fn zooming_steps_the_size_within_limits_and_zero_returns_to_the_usual() {
    assert_eq!(zoomed(USUAL_FONT_SIZE, 1), USUAL_FONT_SIZE + 1);
    assert_eq!(zoomed(USUAL_FONT_SIZE, -1), USUAL_FONT_SIZE - 1);
    assert_eq!(zoomed(LARGEST_FONT_SIZE, 1), LARGEST_FONT_SIZE);
    assert_eq!(zoomed(SMALLEST_FONT_SIZE, -1), SMALLEST_FONT_SIZE);
}

#[test]
fn servers_are_followed_as_asked_whatever_the_notices() {
    let followed = Settings::parse("follow_server_commands = true").unwrap();
    assert!(followed.signals_server_commands());
    assert_eq!(followed.notify_after(true), None);
    let refused = Settings::parse("notify_after_ssh = 10\nfollow_server_commands = false").unwrap();
    assert!(!refused.signals_server_commands());
    let written = refused.rewritten("").unwrap();
    assert!(
        written.contains("follow_server_commands = false"),
        "{written}"
    );
}
