// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which connections wait for a Kerberos ticket, what is asked for them, and
//! why the commands of a terminal cannot be gone through. Every name is
//! invented.

use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Language,
    inventory::{Catalog, Inventory, Organisation},
    shell_marks::{Followed, Unfollowed, unfollowed},
    ssh::{Defaults, Delegation, SshConfig, destination, needs_ticket},
    terminal::{Terminal, TerminalSize},
    theme::Theme,
    ticket::{Held, TicketPreferences, TicketStatus},
};

fn defaults(config: &str) -> Defaults {
    let folder = tempfile::tempdir().expect("a folder");
    let home = folder.path().to_path_buf();
    let file = home.join("config");
    std::fs::write(&file, config).expect("written");
    let directory = BTreeMap::from([("web1.sgkterm.test".to_owned(), Vec::new())]);
    Defaults {
        user: "alice".to_owned(),
        config: SshConfig::load(&file, &home).expect("read"),
        home,
        agent: None,
        delegation: Delegation::Never,
        directory,
        directory_user: None,
        catalog: Catalog::new(&Inventory::default(), &Organisation::default()),
    }
}

fn needs(server: &str, jumps: &str, config: &str) -> bool {
    let defaults = defaults(config);
    let opening = destination(server, jumps, "", &defaults).expect("a route");
    needs_ticket(&opening.route, &defaults.directory)
}

#[test]
fn a_server_of_the_directory_opened_with_kerberos_needs_a_ticket() {
    assert!(needs("web1.sgkterm.test", "", ""));
    // However its name is typed.
    assert!(needs("Web1.SGKterm.Test.", "", ""));
    // As a jump host too.
    assert!(needs("other.example", "web1.sgkterm.test", ""));
}

#[test]
fn other_servers_and_other_methods_need_none() {
    assert!(!needs("other.example", "", ""));
    let keys = "Host *\n  PreferredAuthentications publickey\n";
    assert!(!needs("web1.sgkterm.test", "", keys));
}

fn held(ends: SystemTime) -> Held {
    Held {
        cache: "FILE:/tmp/cc".to_owned(),
        principal: "alice@EXAMPLE.TEST".to_owned(),
        starts: SystemTime::UNIX_EPOCH,
        ends,
        renewable_until: None,
    }
}

#[test]
fn a_ticket_holds_until_it_ends() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
    let later = now + Duration::from_secs(1);
    assert!(TicketStatus::Valid(held(later)).holds(now));
    // Seen as valid, and ended since.
    assert!(!TicketStatus::Valid(held(now)).holds(now));
    assert!(!TicketStatus::Expired(held(later)).holds(now));
    assert!(!TicketStatus::Absent.holds(now));
}

#[test]
fn the_ticket_asked_for_waiting_servers_can_be_done_without() {
    for language in Language::ALL {
        let mut dialog = Dialog::ticket(
            language,
            &TicketStatus::Absent,
            &TicketPreferences::default(),
            SystemTime::UNIX_EPOCH,
        );
        dialog.holding(language, 3);
        assert!(
            dialog
                .error
                .as_deref()
                .is_some_and(|said| said.contains('3'))
        );
        let roles: Vec<Role> = dialog.buttons.iter().map(|button| button.role).collect();
        assert_eq!(
            roles,
            [Role::Accept, Role::Skip, Role::KerberosSetup, Role::Cancel]
        );
    }
}

#[test]
fn why_commands_cannot_be_gone_through_is_told_apart() {
    let server = Followed {
        remote: true,
        allowed: true,
        ..Followed::default()
    };
    let why = |followed| unfollowed(&followed);
    let local = Followed {
        allowed: true,
        ..Followed::default()
    };
    assert_eq!(why(local), Some(Unfollowed::Shell));
    // Heard from the shell: there is nothing to say.
    assert_eq!(
        why(Followed {
            heard: true,
            ..server
        }),
        None
    );
    // The box unchecked, whatever the terminal.
    let off = Some(Unfollowed::Off);
    assert_eq!(why(Followed::default()), off);
    assert_eq!(
        why(Followed {
            allowed: false,
            ..server
        }),
        off
    );
    // A server: never asked, asked since it was opened, and tmux.
    assert_eq!(why(server), Some(Unfollowed::NotAsked));
    let wanted = Followed {
        wanted: true,
        ..server
    };
    assert_eq!(why(wanted), Some(Unfollowed::NextConnection));
    let sent = Followed {
        sent: true,
        ..wanted
    };
    assert_eq!(why(sent), Some(Unfollowed::Shell));
    assert_eq!(
        why(Followed {
            tmux: true,
            ..server
        }),
        Some(Unfollowed::Tmux)
    );
}

#[test]
fn a_shell_is_heard_from_its_first_prompt() {
    let mut terminal = Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark());
    terminal.advance(b"$ ");
    assert!(!terminal.hears_the_shell());
    // At the top of the screen, before any command.
    let mut terminal = Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark());
    terminal.advance(b"\x1b]133;D;0\x07$ \x1b]133;B\x07");
    assert!(terminal.hears_the_shell());
}
