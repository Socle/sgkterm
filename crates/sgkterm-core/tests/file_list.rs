// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the files of a server: where it stands, what it asks the server
//! for, and what it shows of the answers.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sgkterm_core::{
    file_list::{
        FileAction, FileList, Pane, Standing, Step, account_line, standing, terminal_button,
    },
    i18n::Language,
    sftp::{Entry, FilesError, Kind, Listing},
    terminal::{ShellAccounts, ShellFolder},
};

const NOW: u64 = 1_800_000_000;

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(NOW)
}

fn entry(name: &str, kind: Kind) -> Entry {
    Entry {
        name: name.as_bytes().to_vec(),
        kind,
        size: Some(12),
        modified: None,
        permissions: None,
    }
}

fn folder(path: &str, names: &[(&str, Kind)]) -> Listing {
    Listing {
        folder: path.into(),
        entries: names
            .iter()
            .map(|&(name, kind)| entry(name, kind))
            .collect(),
        cut: false,
        refused: 0,
    }
}

fn home() -> Listing {
    folder(
        "/home/alice",
        &[
            ("etc", Kind::Folder),
            ("link", Kind::Link),
            ("notes", Kind::File),
        ],
    )
}

/// A list showing the folder of the account.
fn at_home() -> FileList {
    let (mut list, asked) = FileList::new();
    list.told(&asked, Ok(home()));
    list
}

fn names(list: &FileList) -> Vec<String> {
    (0..list.len())
        .map(|rank| list.row(rank, Language::English, now()).unwrap().name)
        .collect()
}

fn chosen(list: &FileList) -> Option<String> {
    let rank = list.selected()?;
    list.row(rank, Language::English, now()).map(|row| row.name)
}

fn said(list: &FileList, language: Language) -> Vec<(String, bool)> {
    list.notices(language)
        .into_iter()
        .map(|notice| (notice.text, notice.problem))
        .collect()
}

#[test]
fn starts_by_asking_for_the_folder_of_the_account() {
    let (list, asked) = FileList::new();
    assert_eq!(asked, b".");
    assert!(list.awaiting());
    assert_eq!((list.len(), list.selected()), (0, None));
    assert_eq!(list.path(), None);
    assert_eq!(
        said(&list, Language::English),
        [("Reading the folder…".to_owned(), false)]
    );
}

#[test]
fn shows_what_is_told_of_the_folder_awaited_only() {
    let (mut list, asked) = FileList::new();
    list.told(b"/other", Ok(folder("/other", &[("x", Kind::File)])));
    assert!(list.awaiting());
    assert_eq!(list.len(), 0);

    list.told(&asked, Ok(home()));
    assert!(!list.awaiting());
    assert_eq!(list.path().as_deref(), Some("/home/alice"));
    assert_eq!(names(&list), ["etc", "link", "notes"]);
    assert_eq!(chosen(&list).as_deref(), Some("etc"));
    assert!(said(&list, Language::English).is_empty());

    // Told again unasked, nothing changes.
    list.told(&asked, Ok(folder("/other", &[])));
    assert_eq!(list.path().as_deref(), Some("/home/alice"));
}

#[test]
fn opens_a_folder_or_a_link_and_not_a_file() {
    let mut list = at_home();
    assert_eq!(list.go(Step::Open), Some(b"/home/alice/etc".to_vec()));
    // Asked once while it is awaited.
    assert_eq!(list.go(Step::Open), None);

    list.choose(1);
    assert_eq!(list.go(Step::Open), Some(b"/home/alice/link".to_vec()));
    list.choose(2);
    assert_eq!(list.go(Step::Open), None);
    assert!(!list.row(2, Language::English, now()).unwrap().opens);
    assert!(list.row(0, Language::English, now()).unwrap().opens);
}

#[test]
fn asks_again_for_a_name_byte_for_byte() {
    let (mut list, asked) = FileList::new();
    let mut listing = folder("/", &[]);
    listing.entries.push(Entry {
        name: b"caf\xe9\x1b".to_vec(),
        ..entry("", Kind::Folder)
    });
    list.told(&asked, Ok(listing));
    assert_eq!(names(&list), ["caf\u{fffd}"]);
    assert_eq!(list.go(Step::Open), Some(b"/caf\xe9\x1b".to_vec()));
}

#[test]
fn goes_up_and_puts_the_choice_on_the_folder_left() {
    let mut list = at_home();
    assert_eq!(list.go(Step::Up), Some(b"/home".to_vec()));
    list.told(
        b"/home",
        Ok(folder(
            "/home",
            &[("aaron", Kind::Folder), ("alice", Kind::Folder)],
        )),
    );
    assert_eq!(chosen(&list).as_deref(), Some("alice"));

    assert_eq!(list.go(Step::Up), Some(b"/".to_vec()));
    list.told(b"/", Ok(folder("/", &[("home", Kind::Folder)])));
    // Nothing is above the root.
    assert_eq!(list.go(Step::Up), None);
    assert!(!list.has_above());
}

#[test]
fn goes_home_and_reads_anew() {
    let (mut list, asked) = FileList::new();
    // Nothing shown yet: reading anew asks for the folder of the account.
    assert_eq!(list.go(Step::Up), None);
    list.told(&asked, Err(FilesError::Lost));
    assert_eq!(list.go(Step::Refresh), Some(b".".to_vec()));
    list.told(b".", Ok(home()));

    list.choose(2);
    assert_eq!(list.go(Step::Refresh), Some(b"/home/alice".to_vec()));
    let mut more = home();
    more.entries.insert(0, entry("bin", Kind::Folder));
    list.told(b"/home/alice", Ok(more));
    // The choice stays on the same file.
    assert_eq!(chosen(&list).as_deref(), Some("notes"));

    assert_eq!(list.go(Step::Home), Some(b".".to_vec()));
}

#[test]
fn the_last_folder_asked_is_the_one_shown() {
    let mut list = at_home();
    assert_eq!(list.go(Step::Open), Some(b"/home/alice/etc".to_vec()));
    assert_eq!(list.go(Step::Up), Some(b"/home".to_vec()));
    list.told(b"/home/alice/etc", Ok(folder("/home/alice/etc", &[])));
    assert_eq!(list.path().as_deref(), Some("/home/alice"));
    assert!(list.awaiting());
    list.told(b"/home", Ok(folder("/home", &[])));
    assert_eq!(list.path().as_deref(), Some("/home"));
}

#[test]
fn keeps_what_is_shown_when_a_folder_cannot_be_read() {
    let mut list = at_home();
    let asked = list.go(Step::Open).unwrap();
    list.told(&asked, Err(FilesError::Denied));
    assert_eq!(list.path().as_deref(), Some("/home/alice"));
    assert_eq!(list.len(), 3);
    for (language, words) in [
        (Language::English, "/home/alice/etc: access denied."),
        (Language::French, "/home/alice/etc : accès refusé."),
        (Language::Spanish, "/home/alice/etc: acceso denegado."),
    ] {
        assert_eq!(said(&list, language), [(words.to_owned(), true)]);
    }
    // It may be asked again, and a success says no more about it.
    assert_eq!(list.go(Step::Open), Some(asked.clone()));
    list.told(&asked, Ok(folder("/home/alice/etc", &[("a", Kind::File)])));
    assert!(said(&list, Language::English).is_empty());
}

#[test]
fn says_why_no_folder_can_be_read() {
    for (error, words) in [
        (
            FilesError::Unavailable,
            "This server gives no access to its files.",
        ),
        (FilesError::Missing, "Folder of the account: not found."),
        (FilesError::Denied, "Folder of the account: access denied."),
        (
            FilesError::Refused("quota\u{1b}[31m".to_owned()),
            "Folder of the account: refused by the server (quota[31m).",
        ),
        (
            FilesError::Lost,
            "Folder of the account: the server stopped answering.",
        ),
        (
            FilesError::Unreadable("bad".to_owned()),
            "Folder of the account: the answer of the server cannot be read.",
        ),
    ] {
        let (mut list, asked) = FileList::new();
        list.told(&asked, Err(error));
        assert_eq!(said(&list, Language::English), [(words.to_owned(), true)]);
        for language in Language::ALL {
            assert!(!said(&list, language)[0].0.is_empty());
        }
    }
}

#[test]
fn moves_the_choice_within_the_list() {
    let mut list = at_home();
    list.previous();
    assert_eq!(list.selected(), Some(0));
    for _ in 0..5 {
        list.next();
    }
    assert_eq!(list.selected(), Some(2));
    list.choose(9);
    assert_eq!(list.selected(), Some(2));
    assert!(list.row(2, Language::English, now()).unwrap().chosen);
    assert_eq!(list.row(3, Language::English, now()), None);

    let (mut empty, _) = FileList::new();
    empty.next();
    empty.choose(0);
    assert_eq!(empty.selected(), None);
}

#[test]
fn says_what_is_empty_cut_or_set_aside() {
    let (mut list, asked) = FileList::new();
    list.told(&asked, Ok(folder("/srv", &[])));
    assert_eq!(
        said(&list, Language::French),
        [("Ce dossier est vide.".to_owned(), false)]
    );

    let asked = list.go(Step::Refresh).unwrap();
    let mut listing = folder("/srv", &[("a", Kind::File)]);
    listing.cut = true;
    listing.refused = 2;
    list.told(&asked, Ok(listing));
    assert_eq!(
        said(&list, Language::English),
        [
            ("Only part of this folder is listed.".to_owned(), true),
            ("2 names no file may bear were left out.".to_owned(), true),
        ]
    );
    for language in Language::ALL {
        assert_eq!(said(&list, language).len(), 2);
    }
}

#[test]
fn tells_the_size_of_files_in_each_language() {
    let (mut list, asked) = FileList::new();
    let sizes: [(u64, &str, &str); 7] = [
        (0, "0 B", "0 o"),
        (1023, "1023 B", "1023 o"),
        (1024, "1.0 KB", "1,0 Ko"),
        (1536, "1.5 KB", "1,5 Ko"),
        (10 * 1024 * 1024, "10 MB", "10 Mo"),
        (3 << 30, "3.0 GB", "3,0 Go"),
        (u64::MAX, "16777216 TB", "16777216 To"),
    ];
    let mut listing = folder("/srv", &[]);
    for (size, ..) in sizes {
        listing.entries.push(Entry {
            size: Some(size),
            ..entry("f", Kind::File)
        });
    }
    list.told(&asked, Ok(listing));
    for (rank, (_, english, french)) in sizes.into_iter().enumerate() {
        let size = |language| list.row(rank, language, now()).unwrap().size;
        assert_eq!(size(Language::English), english);
        assert_eq!(size(Language::French), french);
    }
}

#[test]
fn tells_what_else_the_server_knows_when_pointed_at() {
    let (mut list, asked) = FileList::new();
    let mut listing = folder("/srv", &[("etc", Kind::Folder)]);
    listing.entries[0].permissions = Some(0o1750);
    listing.entries[0].modified = Some(u32::try_from(NOW - 3 * 86_400 - 5).unwrap());
    listing.entries.push(Entry {
        permissions: Some(0o6640),
        modified: Some(u32::try_from(NOW + 60).unwrap()),
        ..entry("run", Kind::File)
    });
    listing.entries.push(Entry {
        size: None,
        ..entry("dev", Kind::Other)
    });
    list.told(&asked, Ok(listing));
    let row = |rank, language| list.row(rank, language, now()).unwrap();

    // A folder has no size worth telling.
    assert_eq!(row(0, Language::English).size, "");
    assert_eq!(
        row(0, Language::English).detail,
        "Folder · rwxr-x--T · changed 3 d ago"
    );
    assert_eq!(
        row(0, Language::French).detail,
        "Dossier · rwxr-x--T · modifié il y a 3 j"
    );
    // A date ahead of this computer is no age.
    assert_eq!(
        row(1, Language::English).detail,
        "File · rwSr-S--- · changed just now"
    );
    assert_eq!(row(2, Language::English).detail, "Other");
    assert_eq!(row(2, Language::English).size, "");
    for language in Language::ALL {
        for rank in 0..3 {
            assert!(!row(rank, language).detail.is_empty());
        }
    }
}

#[test]
fn tells_ages_in_the_unit_that_fits() {
    let (mut list, asked) = FileList::new();
    let ages = [
        (30, "changed just now"),
        (5 * 60, "changed 5 min ago"),
        (2 * 3600, "changed 2 h ago"),
        (40 * 86_400, "changed 40 d ago"),
    ];
    let mut listing = folder("/srv", &[]);
    for (age, _) in ages {
        listing.entries.push(Entry {
            modified: Some(u32::try_from(NOW - age).unwrap()),
            ..entry("f", Kind::Link)
        });
    }
    list.told(&asked, Ok(listing));
    for (rank, (_, words)) in ages.into_iter().enumerate() {
        let detail = list.row(rank, Language::English, now()).unwrap().detail;
        assert_eq!(detail, format!("Link · {words}"));
    }
}

#[test]
fn a_pane_says_whether_its_files_can_be_browsed() {
    let pane = |remote, connected, over| {
        Some(Pane {
            remote,
            connected,
            over,
        })
    };
    assert_eq!(standing(None, false), Standing::NoServer);
    // A terminal of this computer.
    assert_eq!(
        standing(pane(false, true, false), false),
        Standing::NoServer
    );
    assert_eq!(standing(pane(true, false, false), false), Standing::Waiting);
    // Nothing is asked of a server before the user does.
    assert_eq!(standing(pane(true, true, false), false), Standing::Offered);
    assert_eq!(standing(pane(true, true, false), true), Standing::Browsing);
    assert_eq!(standing(pane(true, true, true), true), Standing::Over);
    assert_eq!(standing(pane(true, false, true), false), Standing::Over);
}

#[test]
fn goes_to_the_folder_given() {
    let mut list = at_home();
    assert_eq!(list.visit(b"/etc".to_vec()), Some(b"/etc".to_vec()));
    assert!(list.awaiting());
    // Not asked for twice.
    assert_eq!(list.visit(b"/etc".to_vec()), None);
    list.told(b"/etc", Ok(folder("/etc", &[("hosts", Kind::File)])));
    assert_eq!(list.path().as_deref(), Some("/etc"));
    assert_eq!(chosen(&list).as_deref(), Some("hosts"));
}

#[test]
fn going_to_the_folder_shown_reads_it_anew_and_keeps_the_choice() {
    let mut list = at_home();
    list.choose(2);
    let asked = list.visit(b"/home/alice".to_vec()).unwrap();
    list.told(&asked, Ok(home()));
    assert_eq!(chosen(&list).as_deref(), Some("notes"));
}

#[test]
fn a_folder_of_the_account_refused_is_named_from_it() {
    let mut list = at_home();
    let asked = list.visit(b"./gone".to_vec()).unwrap();
    list.told(&asked, Err(FilesError::Missing));
    let (text, problem) = said(&list, Language::English).remove(0);
    assert!(problem);
    assert!(text.contains("~/gone"), "{text}");
}

#[test]
fn the_button_to_the_folder_of_the_terminal_says_where_it_goes() {
    let button = |shell: ShellFolder| terminal_button(&shell, Language::English);
    let there = button(ShellFolder::At(b"/etc".to_vec()));
    assert_eq!(there.folder, Some(b"/etc".to_vec()));
    assert_eq!(there.tip, "Folder of the terminal: /etc");
    // The folder of the account is written as the shell writes it.
    let own = button(ShellFolder::At(b".".to_vec()));
    assert_eq!(own.tip, "Folder of the terminal: ~");
    let under = button(ShellFolder::At(b"./a\x1bb".to_vec()));
    assert_eq!(under.tip, "Folder of the terminal: ~/ab");
    assert_eq!(under.folder, Some(b"./a\x1bb".to_vec()));
}

#[test]
fn the_button_to_the_folder_of_the_terminal_says_why_it_goes_nowhere() {
    for language in [Language::English, Language::French, Language::Spanish] {
        let unsaid = terminal_button(&ShellFolder::Unsaid, language);
        assert_eq!(unsaid.folder, None);
        assert!(!unsaid.tip.is_empty());
        let elsewhere = terminal_button(&ShellFolder::Elsewhere("db".to_owned()), language);
        assert_eq!(elsewhere.folder, None);
        assert!(elsewhere.tip.contains("db"), "{}", elsewhere.tip);
        assert_ne!(unsaid.tip, elsewhere.tip);
    }
}

#[test]
fn a_file_a_link_or_a_folder_may_be_fetched() {
    let (mut list, asked) = FileList::new();
    assert_eq!((list.folder(), list.fetchable()), (None, None));
    list.told(&asked, Ok(home()));
    assert_eq!(list.folder(), Some(&b"/home/alice"[..]));
    // etc, link, notes.
    assert_eq!(list.fetchable(), Some(b"/home/alice/etc".to_vec()));
    assert!(list.fetches_a_folder());
    list.choose(1);
    assert_eq!(list.fetchable(), Some(b"/home/alice/link".to_vec()));
    assert!(!list.fetches_a_folder());
    list.choose(2);
    assert_eq!(list.fetchable(), Some(b"/home/alice/notes".to_vec()));
    assert!(!list.fetches_a_folder());
}

#[test]
fn the_menu_of_a_file_offers_what_may_be_done_with_it() {
    use FileAction::{Copy, Edit, Fetch, NewFolder, Open, Refresh, Remove, Rename, Send};
    let mut list = at_home();
    let mut menu = |rank: Option<usize>| -> Vec<FileAction> {
        if let Some(rank) = rank {
            list.choose(rank);
        }
        list.menu(rank.is_some(), false, Language::English)
            .into_iter()
            .map(|entry| {
                assert!(!entry.label.is_empty());
                entry.action
            })
            .collect()
    };
    assert_eq!(
        menu(Some(0)),
        [Open, Fetch, Send, NewFolder, Copy, Rename, Remove, Refresh]
    );
    assert_eq!(
        menu(Some(1)),
        [Open, Fetch, Send, NewFolder, Copy, Rename, Remove, Refresh]
    );
    assert_eq!(
        menu(Some(2)),
        [Edit, Fetch, Send, NewFolder, Copy, Rename, Remove, Refresh]
    );
    // Away from the files, nothing is said of the chosen one.
    assert_eq!(menu(None), [Send, NewFolder, Refresh]);
    // Nothing is shown yet: nothing can be done.
    let (list, _) = FileList::new();
    assert!(list.menu(false, true, Language::French).is_empty());
}

#[test]
fn a_folder_that_changed_is_read_anew_only_while_shown() {
    let mut list = at_home();
    list.choose(2);
    assert_eq!(list.changed(b"/srv"), None);
    let asked = list.changed(b"/home/alice").unwrap();
    list.told(&asked, Ok(home()));
    assert_eq!(chosen(&list).as_deref(), Some("notes"));
    // The user going elsewhere is not called back.
    assert!(list.visit(b"/etc".to_vec()).is_some());
    assert_eq!(list.changed(b"/home/alice"), None);
}

#[test]
fn says_which_account_the_shell_has_and_which_the_files_have() {
    let said = |login: Option<&str>, shell: Option<&str>, language| {
        let accounts = ShellAccounts {
            login: login.map(str::to_owned),
            shell: shell.map(str::to_owned),
        };
        account_line(&accounts, language)
    };
    // Nothing is said of what is unknown.
    assert_eq!(said(None, None, Language::English), None);
    let same = said(Some("alice"), Some("alice"), Language::English).unwrap();
    assert_eq!(same.text, "Account: alice");
    assert!(!same.differs);
    // The files keep the account of the connection.
    let other = said(Some("alice"), Some("root"), Language::English).unwrap();
    assert!(other.differs);
    assert!(other.text.contains("root") && other.text.contains("alice"));
    assert!(other.tip.contains("alice"), "{}", other.tip);
    // The names are shown safely.
    let hostile = said(Some("al\u{1b}ice"), Some("al\u{1b}ice"), Language::English).unwrap();
    assert!(!hostile.text.contains('\u{1b}'));
    for language in [Language::French, Language::Spanish] {
        let line = said(Some("alice"), Some("root"), language).unwrap();
        assert_ne!(line.text, other.text);
        assert_ne!(line.tip, other.tip);
    }
}

#[test]
fn what_is_chosen_may_be_removed_whatever_it_is() {
    let (mut list, asked) = FileList::new();
    assert_eq!(list.removable(), None);
    list.told(&asked, Ok(home()));
    // etc, link, notes: a folder, a link and a file.
    assert_eq!(list.removable(), Some((b"/home/alice/etc".to_vec(), true)));
    list.choose(1);
    assert_eq!(
        list.removable(),
        Some((b"/home/alice/link".to_vec(), false))
    );
    list.choose(2);
    assert_eq!(
        list.removable(),
        Some((b"/home/alice/notes".to_vec(), false))
    );
}

#[test]
fn nothing_is_removable_in_a_folder_that_holds_nothing() {
    let (mut list, asked) = FileList::new();
    list.told(&asked, Ok(folder("/empty", &[])));
    assert_eq!(list.removable(), None);
    assert!(
        list.menu(true, false, Language::English)
            .iter()
            .all(|entry| entry.action != FileAction::Remove)
    );
}

#[test]
fn pasting_is_offered_only_when_something_was_copied() {
    let list = at_home();
    let actions = |on_file: bool, can_paste: bool| -> Vec<FileAction> {
        list.menu(on_file, can_paste, Language::English)
            .into_iter()
            .map(|entry| entry.action)
            .collect()
    };
    assert!(!actions(true, false).contains(&FileAction::Paste));
    assert!(!actions(false, false).contains(&FileAction::Paste));
    // On a file and away from the files alike.
    assert!(actions(true, true).contains(&FileAction::Paste));
    assert_eq!(
        actions(false, true),
        [
            FileAction::Send,
            FileAction::NewFolder,
            FileAction::Paste,
            FileAction::Refresh
        ]
    );
    // Nothing to paste into when no folder is shown.
    let (empty, _) = FileList::new();
    assert!(empty.menu(false, true, Language::English).is_empty());
}

#[test]
fn what_is_chosen_may_be_copied_as_it_is_named() {
    let (mut list, asked) = FileList::new();
    assert_eq!(list.copyable(), None);
    list.told(&asked, Ok(home()));
    assert_eq!(list.copyable(), Some((b"/home/alice/etc".to_vec(), true)));
    list.choose(2);
    assert_eq!(
        list.copyable(),
        Some((b"/home/alice/notes".to_vec(), false))
    );
    // A link is copied as the file it leads to, which the server says.
    list.choose(1);
    assert_eq!(list.copyable(), Some((b"/home/alice/link".to_vec(), false)));
}

// Choosing several.

fn marked(list: &FileList) -> Vec<String> {
    (0..list.len())
        .filter(|&rank| list.row(rank, Language::English, now()).unwrap().chosen)
        .map(|rank| list.row(rank, Language::English, now()).unwrap().name)
        .collect()
}

fn five() -> FileList {
    let (mut list, asked) = FileList::new();
    let names = [
        ("a", Kind::Folder),
        ("b", Kind::File),
        ("c", Kind::File),
        ("d", Kind::Link),
        ("e", Kind::File),
    ];
    list.told(&asked, Ok(folder("/srv", &names)));
    list
}

#[test]
fn choosing_one_chooses_that_one_alone() {
    let mut list = five();
    list.choose(2);
    assert_eq!(marked(&list), ["c"]);
    assert_eq!(list.selection().len(), 1);
    list.toggle(4);
    list.choose(1);
    assert_eq!(marked(&list), ["b"]);
}

#[test]
fn toggling_adds_to_what_is_chosen_and_takes_off_again() {
    let mut list = five();
    list.choose(1);
    list.toggle(3);
    assert_eq!(marked(&list), ["b", "d"]);
    list.toggle(4);
    assert_eq!(marked(&list), ["b", "d", "e"]);
    list.toggle(3);
    assert_eq!(marked(&list), ["b", "e"]);
    // The last one taken off leaves the one the cursor is on.
    list.toggle(4);
    list.toggle(1);
    assert_eq!(marked(&list).len(), 1);
}

#[test]
fn extending_chooses_a_run_from_where_the_choice_began() {
    let mut list = five();
    list.choose(1);
    list.extend_to(3);
    assert_eq!(marked(&list), ["b", "c", "d"]);
    list.extend_to(0);
    assert_eq!(marked(&list), ["a", "b"]);
    list.extend_to(1);
    assert_eq!(marked(&list), ["b"]);
}

#[test]
fn the_arrows_extend_when_asked() {
    let mut list = five();
    list.choose(1);
    list.extend_by(1);
    list.extend_by(1);
    assert_eq!(marked(&list), ["b", "c", "d"]);
    list.extend_by(-1);
    assert_eq!(marked(&list), ["b", "c"]);
    // Past the ends, nothing breaks.
    list.extend_by(-10);
    assert_eq!(marked(&list), ["a", "b"]);
    list.extend_by(10);
    assert_eq!(marked(&list), ["b", "c", "d", "e"]);
    // Without shift, the arrows move one choice.
    list.next();
    assert_eq!(marked(&list).len(), 1);
}

#[test]
fn everything_may_be_chosen_at_once() {
    let mut list = five();
    list.select_all();
    assert_eq!(marked(&list), ["a", "b", "c", "d", "e"]);
    assert_eq!(list.selection().len(), 5);
    let (empty, _) = FileList::new();
    assert!(empty.selection().is_empty());
}

#[test]
fn the_selection_says_what_each_is_in_the_order_of_the_list() {
    let mut list = five();
    list.choose(3);
    list.toggle(0);
    list.toggle(4);
    let chosen: Vec<_> = list
        .selection()
        .into_iter()
        .map(|one| (one.path, one.kind))
        .collect();
    assert_eq!(
        chosen,
        [
            (b"/srv/a".to_vec(), Kind::Folder),
            (b"/srv/d".to_vec(), Kind::Link),
            (b"/srv/e".to_vec(), Kind::File)
        ]
    );
}

#[test]
fn going_to_another_folder_forgets_what_was_chosen() {
    let mut list = five();
    list.select_all();
    let asked = list.visit(b"/other".to_vec()).unwrap();
    list.told(
        &asked,
        Ok(folder("/other", &[("x", Kind::File), ("y", Kind::File)])),
    );
    assert_eq!(marked(&list), ["x"]);
}

#[test]
fn reading_the_folder_anew_keeps_the_names_still_there() {
    let mut list = five();
    list.choose(1);
    list.toggle(2);
    list.toggle(4);
    let asked = list.go(Step::Refresh).unwrap();
    // c went meanwhile.
    list.told(
        &asked,
        Ok(folder(
            "/srv",
            &[("a", Kind::Folder), ("b", Kind::File), ("e", Kind::File)],
        )),
    );
    assert_eq!(marked(&list), ["b", "e"]);
}

#[test]
fn what_the_menu_offers_follows_how_many_are_chosen() {
    use FileAction::{Copy, Edit, Fetch, NewFolder, Open, Refresh, Remove, Rename, Send};
    let mut list = five();
    let actions = |list: &FileList| -> Vec<FileAction> {
        list.menu(true, false, Language::English)
            .into_iter()
            .map(|entry| entry.action)
            .collect()
    };
    list.choose(1);
    assert_eq!(
        actions(&list),
        [Edit, Fetch, Send, NewFolder, Copy, Rename, Remove, Refresh]
    );
    list.toggle(0);
    // A folder and a file: nothing is opened, nothing renamed.
    assert_eq!(
        actions(&list),
        [Fetch, Send, NewFolder, Copy, Remove, Refresh]
    );
    list.choose(0);
    assert_eq!(
        actions(&list),
        [Open, Fetch, Send, NewFolder, Copy, Rename, Remove, Refresh]
    );
}

#[test]
fn what_the_selection_may_do_is_asked_of_it() {
    let mut list = five();
    list.choose(1);
    assert_eq!(list.rename_target(), Some(b"b".to_vec()));
    list.toggle(2);
    assert_eq!(list.rename_target(), None);
    assert_eq!(list.selection_count(), 2);
}

#[test]
fn where_the_window_of_the_system_takes_files_or_folders_each_is_sent_apart() {
    use sgkterm_core::file_list::folders_apart;

    let list = at_home();
    let menu = folders_apart(
        list.menu(false, false, Language::English),
        Language::English,
    );
    let actions: Vec<_> = menu.iter().map(|entry| entry.action).collect();
    assert_eq!(
        actions,
        [
            FileAction::Send,
            FileAction::SendFolder,
            FileAction::NewFolder,
            FileAction::Refresh
        ]
    );
    assert_eq!(menu[1].label, "Send a folder…");
    assert!(folders_apart(Vec::new(), Language::English).is_empty());
}
