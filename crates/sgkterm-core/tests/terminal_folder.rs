// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the shell of a server says it is, from what it writes to the terminal:
//! the title of its window, or the sequence made for that.

use sgkterm_core::{
    terminal::{ShellAccounts, ShellFolder, Terminal, TerminalSize},
    theme::Theme,
};

fn terminal() -> Terminal {
    Terminal::new(TerminalSize::new(40, 5), 100, Theme::dark())
}

/// Where a shell is after writing each of `written`.
fn after(written: &[&[u8]]) -> ShellFolder {
    let mut terminal = terminal();
    for bytes in written {
        terminal.advance(bytes);
    }
    terminal.folder()
}

fn title(said: &str) -> Vec<u8> {
    format!("\x1b]0;{said}\x07").into_bytes()
}

fn announce(url: &str) -> Vec<u8> {
    format!("\x1b]7;{url}\x1b\\").into_bytes()
}

fn at(path: &str) -> ShellFolder {
    ShellFolder::At(path.into())
}

#[test]
fn says_nothing_until_the_shell_does() {
    assert_eq!(after(&[]), ShellFolder::Unsaid);
    assert_eq!(after(&[b"$ cd /etc\r\n"]), ShellFolder::Unsaid);
}

#[test]
fn reads_the_title_a_shell_gives_its_window() {
    // As Debian writes it, then as Fedora does.
    assert_eq!(after(&[&title("alice@web: /etc/ssh")]), at("/etc/ssh"));
    assert_eq!(after(&[&title("alice@web:/var/log")]), at("/var/log"));
    assert_eq!(after(&[&title("alice@web: /")]), at("/"));
}

#[test]
fn the_folder_of_the_account_is_asked_for_as_such() {
    assert_eq!(after(&[&title("alice@web: ~")]), at("."));
    assert_eq!(after(&[&title("alice@web:~/My files")]), at("./My files"));
}

#[test]
fn follows_the_shell_from_folder_to_folder() {
    let written = [title("alice@web: ~"), title("alice@web: /srv")];
    assert_eq!(after(&[&written[0], &written[1]]), at("/srv"));
}

#[test]
fn keeps_the_folder_when_a_program_names_the_window() {
    for other in [
        "vim",
        "notes (~/doc) - VIM",
        "alice@web: make",
        "make: /srv",
        "@web: /tmp",
        "alice@: /tmp",
        "al ice@web: /tmp",
        "alice@we b: /tmp",
        "alice@web ~",
    ] {
        let written = [title("alice@web: /srv"), title(other)];
        assert_eq!(after(&[&written[0], &written[1]]), at("/srv"), "{other}");
    }
    // Nor when the name is given up.
    let written = [title("alice@web: /srv"), b"\x1b]0;\x07\x1bc".to_vec()];
    assert_eq!(after(&[&written[0], &written[1]]), at("/srv"));
}

#[test]
fn reads_the_sequence_made_to_say_the_folder() {
    assert_eq!(after(&[&announce("file://web/etc")]), at("/etc"));
    assert_eq!(after(&[b"\x1b]7;file:///etc\x07"]), at("/etc"));
    assert_eq!(after(&[&announce("file://localhost/etc")]), at("/etc"));
    // What a name may not hold in an address is written in hexadecimal.
    assert_eq!(
        after(&[&announce("file://web/srv/%C3%A9t%C3%A9%20%231")]),
        at("/srv/été #1")
    );
    // A name is not always text; a sign standing alone stays.
    assert_eq!(
        after(&[&announce("file://web/a%FF/100%/%zz")]),
        ShellFolder::At(b"/a\xff/100%/%zz".to_vec())
    );
    assert_eq!(after(&[&announce("file://web/a;b")]), at("/a;b"));
}

#[test]
fn takes_what_comes_in_pieces() {
    for written in [
        announce("file://web/etc"),
        b"ls\r\n\x1b[1m\x1b]7;file://web/etc\x07$ ".to_vec(),
    ] {
        for cut in 0..written.len() {
            let (start, end) = written.split_at(cut);
            assert_eq!(after(&[start, end]), at("/etc"), "cut at {cut}");
        }
        let bytes: Vec<&[u8]> = written.chunks(1).collect();
        assert_eq!(after(&bytes), at("/etc"));
    }
}

#[test]
fn a_sequence_ends_where_another_begins() {
    assert_eq!(after(&[b"\x1b\x1b]7;file://web/etc\x07"]), at("/etc"));
    assert_eq!(
        after(&[b"\x1b]7;file://web/a\x1b]7;file://web/b\x07"]),
        at("/b")
    );
}

#[test]
fn leaves_a_sequence_abandoned_or_without_end() {
    let before = announce("file://web/srv");
    for abandoned in [
        b"\x1b]7;file://web/etc\x18\x07".to_vec(),
        b"\x1b]7;file://web/etc\x1a\x07".to_vec(),
        format!("\x1b]7;file://web/{}\x07", "a".repeat(100_000)).into_bytes(),
        b"\x1b]70;file://web/etc\x07".to_vec(),
        b"]7;file://web/etc\x07".to_vec(),
    ] {
        assert_eq!(after(&[&before, &abandoned]), at("/srv"));
        // The following one is heard.
        let next = announce("file://web/var");
        assert_eq!(after(&[&before, &abandoned, &next]), at("/var"));
    }
}

#[test]
fn leaves_aside_what_is_no_folder() {
    let long = format!("file://web/{}", "a".repeat(5000));
    for url in [
        "http://web/etc",
        "file://web",
        "etc",
        "file://web/a%00b",
        "file://web/a%0Ab",
        long.as_str(),
    ] {
        let written = [announce("file://web/srv"), announce(url)];
        assert_eq!(after(&[&written[0], &written[1]]), at("/srv"), "{url}");
    }
}

#[test]
fn another_machine_is_not_the_server() {
    let there = title("alice@db: /var/lib");
    let written = [title("alice@web: ~"), there.clone()];
    assert_eq!(
        after(&[&written[0], &written[1]]),
        ShellFolder::Elsewhere("db".to_owned())
    );
    // Back from there.
    let back = title("alice@web: /srv");
    assert_eq!(after(&[&written[0], &there, &back]), at("/srv"));
    // The sequence says it as well as the title does.
    let written = [announce("file://web/srv"), announce("file://db/srv")];
    assert_eq!(
        after(&[&written[0], &written[1]]),
        ShellFolder::Elsewhere("db".to_owned())
    );
}

#[test]
fn a_machine_is_known_by_the_start_of_its_name() {
    let written = [
        announce("file://Web.example.org/srv"),
        title("alice@web: /etc"),
    ];
    assert_eq!(after(&[&written[0], &written[1]]), at("/etc"));
    // An address is its own whole.
    let written = [title("alice@192.0.2.1: /"), title("alice@192.0.2.7: /")];
    assert_eq!(
        after(&[&written[0], &written[1]]),
        ShellFolder::Elsewhere("192.0.2.7".to_owned())
    );
}

#[test]
fn the_folder_of_another_account_is_unknown() {
    let own = title("alice@web: /srv");
    // After becoming another, its folder is not that of the account.
    assert_eq!(after(&[&own, &title("root@web: ~")]), ShellFolder::Unsaid);
    assert_eq!(
        after(&[&own, &title("root@web: ~/bin")]),
        ShellFolder::Unsaid
    );
    // A whole path says where it is whoever speaks.
    assert_eq!(after(&[&own, &title("root@web: /root")]), at("/root"));
    // The account, written with its domain or not.
    let written = [title("alice@web: /"), title("Alice@example.org@web: ~")];
    assert_eq!(after(&[&written[0], &written[1]]), at("."));
    // A name given to another by `~` stays unknown.
    assert_eq!(after(&[&own, &title("alice@web: ~bob")]), at("/srv"));
}

/// Who the shell says it is after each of `written`.
fn who(written: &[&[u8]]) -> ShellAccounts {
    let mut terminal = terminal();
    for bytes in written {
        terminal.advance(bytes);
    }
    terminal.accounts()
}

fn accounts(login: Option<&str>, shell: Option<&str>) -> ShellAccounts {
    ShellAccounts {
        login: login.map(str::to_owned),
        shell: shell.map(str::to_owned),
    }
}

#[test]
fn knows_no_account_until_the_shell_names_one() {
    assert_eq!(who(&[]), accounts(None, None));
    // The sequence saying the folder names none.
    assert_eq!(who(&[&announce("file://web/etc")]), accounts(None, None));
    assert_eq!(who(&[&title("vim")]), accounts(None, None));
}

#[test]
fn the_first_account_named_is_that_of_the_connection() {
    let alice = title("alice@web: ~");
    assert_eq!(who(&[&alice]), accounts(Some("alice"), Some("alice")));
    let root = title("root@web: /root");
    assert_eq!(who(&[&alice, &root]), accounts(Some("alice"), Some("root")));
    // Back from it.
    assert_eq!(
        who(&[&alice, &root, &title("alice@web: /srv")]),
        accounts(Some("alice"), Some("alice"))
    );
}

#[test]
fn another_machine_does_not_change_the_account() {
    let written = [title("alice@web: ~"), title("bob@db: /var")];
    assert_eq!(
        who(&[&written[0], &written[1]]),
        accounts(Some("alice"), Some("alice"))
    );
}
