// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The transfers of a session: what waits, what is asked of the server, what is
//! asked of the user, and what is told of each.

use std::{ffi::OsString, path::PathBuf};

use sgkterm_core::{
    i18n::Language,
    sftp::{
        Expect, FetchError, FilesError, FolderError, Kind, Present, RemoveError, Tree, TreeFile,
        UploadError, Way,
    },
    transfers::{Arrived, Choice, Job, News, Order, TransferError, TransferRow, Transfers},
};

const LANGUAGES: [Language; 3] = [Language::English, Language::French, Language::Spanish];

fn fetched(transfers: &mut Transfers, paths: &[&str]) {
    let files: Vec<_> = paths.iter().map(|path| path.as_bytes().to_vec()).collect();
    transfers.fetch(&files, PathBuf::from("/Users/me/Downloads"));
}

fn sent(transfers: &mut Transfers, files: &[&str]) {
    let files: Vec<_> = files.iter().map(PathBuf::from).collect();
    transfers.send(&files, b"/srv/drop");
}

fn rows(transfers: &Transfers) -> Vec<TransferRow> {
    (0..transfers.len())
        .map(|rank| transfers.row(rank, Language::English).unwrap())
        .collect()
}

fn row(transfers: &Transfers, rank: usize) -> TransferRow {
    transfers.row(rank, Language::English).unwrap()
}

fn choices(transfers: &Transfers, rank: usize) -> Vec<Choice> {
    row(transfers, rank)
        .choices
        .iter()
        .map(|choice| choice.choice)
        .collect()
}

fn present(by_rename: bool, in_place: bool) -> Present {
    Present {
        kind: Kind::File,
        size: Some(3),
        modified: None,
        by_rename,
        in_place,
    }
}

fn arrived() -> News {
    News::Ended(Ok(Arrived {
        changed: false,
        modified: None,
    }))
}

fn refused(error: FetchError) -> News {
    News::Ended(Err(TransferError::Fetch(error)))
}

fn unsent(error: UploadError) -> News {
    News::Ended(Err(TransferError::Send(error)))
}

fn taken_there(by_rename: bool, in_place: bool) -> News {
    unsent(UploadError::Taken(present(by_rename, in_place)))
}

fn fetch_name(order: &Order) -> (String, bool, bool) {
    let Job::Fetch {
        name,
        replace,
        restart,
        ..
    } = &order.job
    else {
        panic!("not a fetching: {order:?}");
    };
    (name.to_string_lossy().into_owned(), *replace, *restart)
}

fn send_name(order: &Order) -> (String, Way, bool) {
    let Job::Send {
        name, way, restart, ..
    } = &order.job
    else {
        panic!("not a sending: {order:?}");
    };
    (String::from_utf8_lossy(name).into_owned(), *way, *restart)
}

#[test]
fn nothing_waits_at_first() {
    let mut transfers = Transfers::default();
    assert_eq!(transfers.len(), 0);
    assert!(transfers.start().is_none());
    assert!(!transfers.busy());
}

#[test]
fn asks_for_one_transfer_at_a_time_in_their_order() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/etc/hosts", "/var/log/boot"]);
    let first = transfers.start().unwrap();
    assert_eq!(
        first.job,
        Job::Fetch {
            from: b"/etc/hosts".to_vec(),
            folder: "/Users/me/Downloads".into(),
            name: OsString::from("hosts"),
            replace: false,
            restart: false,
            resume: false,
        }
    );
    assert!(transfers.start().is_none(), "one at a time");
    assert!(transfers.busy());

    transfers.told(first.id, arrived());
    let second = transfers.start().unwrap();
    assert_eq!(fetch_name(&second).0, "boot");
    transfers.told(second.id, arrived());
    assert!(transfers.start().is_none());
    assert!(!transfers.busy());
}

#[test]
fn sends_each_file_under_its_name_into_the_folder_shown() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/Users/me/notes.txt"]);
    let order = transfers.start().unwrap();
    assert_eq!(
        order.job,
        Job::Send {
            from: "/Users/me/notes.txt".into(),
            folder: b"/srv/drop".to_vec(),
            name: b"notes.txt".to_vec(),
            way: Way::New,
            restart: false,
            resume: false,
            expect: None,
        }
    );
}

#[test]
fn tells_how_far_a_transfer_is() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/big", "/srv/other"]);
    let order = transfers.start().unwrap();
    transfers.told(
        order.id,
        News::Advanced {
            done: 512 * 1024,
            total: 2 * 1024 * 1024,
        },
    );
    let first = row(&transfers, 0);
    assert_eq!(first.name, "big");
    assert_eq!(first.fraction, Some(0.25));
    assert_eq!(first.said, "512 KB of 2.0 MB");
    assert!(first.can_stop && !first.can_retry && !first.problem);
    let second = row(&transfers, 1);
    assert_eq!((second.said.as_str(), second.fraction), ("Waiting", None));
    assert!(second.can_stop);

    transfers.told(order.id, arrived());
    let first = row(&transfers, 0);
    assert_eq!((first.said.as_str(), first.fraction), ("Done", None));
    assert!(!first.can_stop && !first.can_retry && !first.problem);
}

#[test]
fn an_empty_file_is_not_divided_by_its_size() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/empty"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, News::Advanced { done: 0, total: 0 });
    assert_eq!(row(&transfers, 0).fraction, Some(1.0));
}

#[test]
fn says_that_a_file_may_not_be_its_source() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/log"]);
    let order = transfers.start().unwrap();
    transfers.told(
        order.id,
        News::Ended(Ok(Arrived {
            changed: true,
            modified: None,
        })),
    );
    let row = row(&transfers, 0);
    assert!(row.problem);
    assert!(row.said.contains("changed"), "{}", row.said);
}

#[test]
fn news_of_another_transfer_changes_nothing() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    let order = transfers.start().unwrap();
    let before = rows(&transfers);
    assert_eq!(transfers.told(order.id + 7, arrived()), None);
    // Nor of one that waits.
    assert_eq!(transfers.told(order.id + 1, arrived()), None);
    assert_eq!(rows(&transfers), before);
}

#[test]
fn says_which_folder_of_the_server_changed() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    sent(&mut transfers, &["/tmp/b", "/tmp/c", "/tmp/d"]);
    let order = transfers.start().unwrap();
    assert_eq!(transfers.told(order.id, arrived()), None);

    let order = transfers.start().unwrap();
    assert_eq!(
        transfers.told(order.id, arrived()),
        Some(b"/srv/drop".to_vec())
    );
    // Written over and not whole, the folder changed too.
    let order = transfers.start().unwrap();
    let half = UploadError::Incomplete(Box::new(UploadError::Stopped));
    assert_eq!(
        transfers.told(order.id, unsent(half)),
        Some(b"/srv/drop".to_vec())
    );
    let order = transfers.start().unwrap();
    assert_eq!(transfers.told(order.id, unsent(UploadError::Stopped)), None);
}

#[test]
fn a_name_borne_here_is_asked_about() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/report.pdf", "/srv/next"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Taken));

    let asked = row(&transfers, 0);
    assert!(asked.said.contains("already"), "{}", asked.said);
    assert_eq!(
        choices(&transfers, 0),
        [Choice::Replace, Choice::KeepBoth, Choice::Skip]
    );
    assert!(transfers.asking());
    // The others go on meanwhile.
    assert_eq!(fetch_name(&transfers.start().unwrap()).0, "next");
}

#[test]
fn replaces_only_once_chosen() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/report.pdf"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Taken));
    assert!(transfers.start().is_none());

    transfers.answer(order.id, Choice::Replace, false);
    let again = transfers.start().unwrap();
    assert_eq!(again.id, order.id);
    assert_eq!(fetch_name(&again), ("report.pdf".to_owned(), true, false));
    // What could not be replaced, a folder, is not offered again.
    transfers.told(again.id, refused(FetchError::Taken));
    assert_eq!(choices(&transfers, 0), [Choice::KeepBoth, Choice::Skip]);
}

#[test]
fn keeps_both_under_a_numbered_name() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/report.tar.gz"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Taken));
    transfers.answer(order.id, Choice::KeepBoth, false);
    let again = transfers.start().unwrap();
    assert_eq!(fetch_name(&again).0, "report.tar (2).gz");
    // Taken as well: the following number, without asking.
    transfers.told(again.id, refused(FetchError::Taken));
    let third = transfers.start().unwrap();
    assert_eq!(fetch_name(&third).0, "report.tar (3).gz");
    assert_eq!(row(&transfers, 0).name, "report.tar (3).gz");
}

#[test]
fn numbers_a_name_without_ending_or_made_of_one() {
    for (name, numbered) in [("notes", "notes (2)"), (".bashrc", ".bashrc (2)")] {
        let mut transfers = Transfers::default();
        sent(&mut transfers, &[&format!("/tmp/{name}")]);
        let order = transfers.start().unwrap();
        transfers.told(order.id, taken_there(true, true));
        transfers.answer(order.id, Choice::KeepBoth, false);
        assert_eq!(send_name(&transfers.start().unwrap()).0, numbered);
    }
}

#[test]
fn a_numbered_name_stays_one_the_disks_take() {
    let long = format!("{}.txt", "é".repeat(125));
    let mut transfers = Transfers::default();
    sent(&mut transfers, &[&format!("/tmp/{long}")]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, taken_there(true, true));
    transfers.answer(order.id, Choice::KeepBoth, false);
    let (name, ..) = send_name(&transfers.start().unwrap());
    assert!(name.len() <= 255, "{}", name.len());
    assert!(name.ends_with("é (2).txt"), "{name}");
}

#[test]
fn gives_up_numbering_after_many_names() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, taken_there(true, true));
    transfers.answer(order.id, Choice::KeepBoth, false);
    let mut tried = 0;
    while let Some(order) = transfers.start() {
        tried += 1;
        assert!(tried < 2000, "never stops");
        transfers.told(order.id, taken_there(true, true));
    }
    assert!(row(&transfers, 0).problem);
    assert!(!transfers.asking());
}

#[test]
fn offers_the_ways_of_replacing_that_can_work_and_says_what_they_cost() {
    for (by_rename, in_place, offered) in [
        (
            true,
            true,
            vec![
                Choice::Replace,
                Choice::ReplaceInPlace,
                Choice::KeepBoth,
                Choice::Skip,
            ],
        ),
        (
            false,
            true,
            vec![Choice::ReplaceInPlace, Choice::KeepBoth, Choice::Skip],
        ),
        (
            true,
            false,
            vec![Choice::Replace, Choice::KeepBoth, Choice::Skip],
        ),
        (false, false, vec![Choice::KeepBoth, Choice::Skip]),
    ] {
        let mut transfers = Transfers::default();
        sent(&mut transfers, &["/tmp/a"]);
        let order = transfers.start().unwrap();
        transfers.told(order.id, taken_there(by_rename, in_place));
        assert_eq!(choices(&transfers, 0), offered);
        // Each way says what it costs; one that cannot work is said so.
        let asked = row(&transfers, 0);
        assert_eq!(asked.explained.len(), 2, "{:?}", asked.explained);
        for choice in asked.choices {
            assert!(!choice.label.is_empty());
        }
    }
}

#[test]
fn sends_the_way_chosen() {
    for (choice, way) in [
        (Choice::Replace, Way::Rename),
        (Choice::ReplaceInPlace, Way::InPlace),
    ] {
        let mut transfers = Transfers::default();
        sent(&mut transfers, &["/tmp/a"]);
        let order = transfers.start().unwrap();
        transfers.told(order.id, taken_there(true, true));
        transfers.answer(order.id, choice, false);
        assert_eq!(send_name(&transfers.start().unwrap()).1, way);
    }
}

#[test]
fn a_choice_not_offered_is_not_taken() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, taken_there(false, true));
    for choice in [Choice::Replace, Choice::Restart, Choice::Rename] {
        transfers.answer(order.id, choice, true);
        assert!(transfers.start().is_none());
        assert!(transfers.asking());
    }
}

#[test]
fn a_skipped_file_is_left() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Taken));
    transfers.answer(order.id, Choice::Skip, false);
    assert!(transfers.start().is_none());
    assert!(!transfers.asking());
    assert_eq!(row(&transfers, 0).said, "Skipped");
    assert!(row(&transfers, 0).can_retry);
}

#[test]
fn what_an_earlier_transfer_left_is_dropped_only_once_chosen() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    sent(&mut transfers, &["/tmp/b"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Partial));
    assert_eq!(
        choices(&transfers, 0),
        [Choice::Resume, Choice::Restart, Choice::Skip]
    );
    transfers.answer(order.id, Choice::Restart, false);
    let again = transfers.start().unwrap();
    assert_eq!(fetch_name(&again), ("a".to_owned(), false, true));
    transfers.told(again.id, arrived());

    let order = transfers.start().unwrap();
    transfers.told(order.id, unsent(UploadError::Partial));
    transfers.answer(order.id, Choice::Restart, false);
    assert_eq!(
        send_name(&transfers.start().unwrap()),
        ("b".to_owned(), Way::New, true)
    );
}

#[test]
fn a_name_the_disk_refuses_is_asked_about_with_another_proposed() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a\u{202e}b", "/srv/ok"]);
    // The server is not asked for it before the user chose.
    assert_eq!(fetch_name(&transfers.start().unwrap()).0, "ok");
    let asked = row(&transfers, 0);
    assert_eq!(choices(&transfers, 0), [Choice::Rename, Choice::Skip]);
    assert!(asked.choices[0].label.contains("a_b"), "{asked:?}");
    assert!(!asked.name.contains('\u{202e}'));

    let id = asked.id;
    transfers.answer(id, Choice::Rename, false);
    transfers.told(id + 1, arrived());
    let order = transfers.start().unwrap();
    assert_eq!(fetch_name(&order).0, "a_b");
}

#[test]
fn a_choice_for_all_holds_for_the_files_chosen_together() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a", "/tmp/b", "/tmp/c", "/tmp/d"]);
    sent(&mut transfers, &["/tmp/later"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, taken_there(true, true));
    let b = transfers.start().unwrap();
    transfers.told(b.id, taken_there(true, true));
    let c = transfers.start().unwrap();

    transfers.answer(a.id, Choice::Replace, true);
    // The one asking already takes it too.
    assert!(!transfers.asking());
    // So does one that finds its name borne later.
    transfers.told(c.id, taken_there(true, true));
    assert!(!transfers.asking());
    let mut replaced = Vec::new();
    for _ in 0..3 {
        let order = transfers.start().unwrap();
        let (name, way, _) = send_name(&order);
        assert_eq!(way, Way::Rename, "{name}");
        replaced.push(name);
        transfers.told(order.id, arrived());
    }
    assert_eq!(replaced, ["a", "b", "c"]);

    // Where the way cannot work, it is asked again.
    let d = transfers.start().unwrap();
    transfers.told(d.id, taken_there(false, true));
    assert!(transfers.asking());
    // Files chosen at another time are asked about.
    let later = transfers.start().unwrap();
    transfers.told(later.id, taken_there(true, true));
    assert_eq!(choices(&transfers, 4).len(), 4);
}

#[test]
fn a_choice_for_all_holds_for_its_question_alone() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, refused(FetchError::Taken));
    transfers.answer(a.id, Choice::Skip, true);
    let b = transfers.start().unwrap();
    // Leaving the files already there does not leave what was begun.
    transfers.told(b.id, refused(FetchError::Partial));
    assert!(transfers.asking());
}

#[test]
fn says_why_a_transfer_failed_in_each_language() {
    let server = FilesError::Denied;
    let fetch = [
        FetchError::Server(server.clone()),
        FetchError::Server(FilesError::Refused("quota".to_owned())),
        FetchError::NotAFile,
        FetchError::Name,
        FetchError::Shorter,
        FetchError::Disk("No space left".to_owned()),
    ]
    .map(refused);
    let send = [
        UploadError::Server(server),
        UploadError::Server(FilesError::Unavailable),
        UploadError::Local("Permission denied".to_owned()),
        UploadError::NotAFile,
        UploadError::Name,
        UploadError::Shorter,
        UploadError::Changed,
        UploadError::Incomplete(Box::new(UploadError::Server(FilesError::Lost))),
    ]
    .map(unsent);
    for (sends, news) in [(false, &fetch[..]), (true, &send[..])] {
        let mut said = Vec::new();
        for news in news {
            let mut transfers = Transfers::default();
            if sends {
                sent(&mut transfers, &["/tmp/a"]);
            } else {
                fetched(&mut transfers, &["/srv/a"]);
            }
            let order = transfers.start().unwrap();
            transfers.told(order.id, news.clone());
            for language in LANGUAGES {
                let row = transfers.row(0, language).unwrap();
                assert!(row.problem && row.can_retry, "{row:?}");
                assert!(row.choices.is_empty());
                said.push(row.said);
            }
        }
        let count = said.len();
        said.sort();
        said.dedup();
        assert_eq!(said.len(), count, "{said:?}");
    }
}

#[test]
fn what_the_disk_or_the_server_says_is_shown_safely() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    let order = transfers.start().unwrap();
    let reason = "full\u{1b}[31m disk".to_owned();
    transfers.told(order.id, refused(FetchError::Disk(reason)));
    let said = row(&transfers, 0).said;
    assert!(said.contains("full") && !said.contains('\u{1b}'), "{said}");
}

#[test]
fn stops_a_transfer_waiting_at_once_and_one_running_once_told() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    let order = transfers.start().unwrap();
    // The one waiting: nothing to tell the session.
    assert!(!transfers.stop(order.id + 1));
    assert_eq!(row(&transfers, 1).said, "Stopped");
    // The one running: the session is told, and says when it stopped.
    assert!(transfers.stop(order.id));
    let first = row(&transfers, 0);
    assert!(!first.can_stop, "asked already");
    transfers.told(order.id, News::Advanced { done: 1, total: 2 });
    assert_eq!(row(&transfers, 0).said, "Stopping…");
    transfers.told(order.id, refused(FetchError::Stopped));
    let first = row(&transfers, 0);
    assert_eq!(first.said, "Stopped");
    assert!(first.can_retry && !first.problem);
    assert!(transfers.start().is_none());
}

#[test]
fn a_file_written_over_and_stopped_is_said_not_whole() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a"]);
    let order = transfers.start().unwrap();
    transfers.stop(order.id);
    let half = UploadError::Incomplete(Box::new(UploadError::Stopped));
    transfers.told(order.id, unsent(half));
    let row = row(&transfers, 0);
    assert!(row.problem);
    assert!(row.said.contains("not whole"), "{}", row.said);
}

#[test]
fn a_transfer_tried_again_starts_as_first_asked() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, taken_there(true, true));
    transfers.answer(order.id, Choice::ReplaceInPlace, false);
    let order = transfers.start().unwrap();
    transfers.told(order.id, unsent(UploadError::Stopped));
    transfers.retry(order.id);
    // What was chosen is asked again.
    assert_eq!(
        send_name(&transfers.start().unwrap()),
        ("a".to_owned(), Way::New, false)
    );
}

#[test]
fn only_what_ended_without_arriving_is_tried_again() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    let order = transfers.start().unwrap();
    transfers.retry(order.id);
    transfers.told(order.id, arrived());
    transfers.retry(order.id);
    assert!(transfers.start().is_none());
}

#[test]
fn clears_what_ended() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b", "/srv/c", "/srv/d"]);
    let a = transfers.start().unwrap();
    assert!(!transfers.has_ended());
    transfers.told(a.id, arrived());
    let b = transfers.start().unwrap();
    transfers.told(b.id, refused(FetchError::Taken));
    transfers.start().unwrap();
    assert!(transfers.has_ended());
    transfers.clear();
    let names: Vec<_> = rows(&transfers).into_iter().map(|row| row.name).collect();
    assert_eq!(names, ["b", "c", "d"]);
    assert!(!transfers.has_ended());
}

#[test]
fn the_end_of_the_session_ends_what_was_not_over() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b", "/srv/c"]);
    sent(&mut transfers, &["/tmp/d"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, arrived());
    let b = transfers.start().unwrap();
    transfers.told(b.id, refused(FetchError::Taken));
    transfers.start().unwrap();
    transfers.session_ended();
    assert!(transfers.start().is_none());
    assert!(!transfers.busy() && !transfers.asking());
    assert_eq!(row(&transfers, 0).said, "Done");
    for rank in 1..4 {
        let row = row(&transfers, rank);
        assert!(row.problem, "{row:?}");
        assert!(row.choices.is_empty() && !row.can_stop && !row.can_retry);
    }
}

#[test]
fn is_busy_while_something_runs_or_waits() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    assert!(transfers.busy());
    let order = transfers.start().unwrap();
    assert!(transfers.busy());
    transfers.told(order.id, refused(FetchError::Taken));
    // A question waits for the user: it would be lost with the session.
    assert!(transfers.busy());
}

#[test]
fn says_where_each_transfer_goes() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    sent(&mut transfers, &["/tmp/b"]);
    let rows = rows(&transfers);
    assert!(!rows[0].sends && rows[1].sends);
    assert_eq!(rows[0].route, "/srv/a → /Users/me/Downloads");
    assert_eq!(rows[1].route, "/tmp/b → /srv/drop");
}

#[test]
fn says_which_questions_may_be_answered_for_several_files() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    fetched(&mut transfers, &["/srv/alone"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, refused(FetchError::Taken));
    assert!(row(&transfers, 0).grouped);
    assert!(!row(&transfers, 2).grouped);
    // Once the others are over, there is nobody left to answer for.
    let b = transfers.start().unwrap();
    transfers.told(b.id, arrived());
    assert!(!row(&transfers, 0).grouped);
}

#[test]
fn a_transfer_asked_to_stop_asks_nothing_more() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    let order = transfers.start().unwrap();
    transfers.stop(order.id);
    // The answer was on its way already.
    transfers.told(order.id, refused(FetchError::Taken));
    assert_eq!(row(&transfers, 0).said, "Stopped");
    assert!(!transfers.asking());
}

// Folders.

fn tree(folders: &[&str], files: &[(&str, u64)], left_out: usize) -> Tree {
    Tree {
        folders: folders
            .iter()
            .map(|path| path.as_bytes().to_vec())
            .collect(),
        files: files
            .iter()
            .map(|&(path, size)| TreeFile {
                path: path.as_bytes().to_vec(),
                size,
            })
            .collect(),
        bytes: files.iter().map(|&(_, size)| size).sum(),
        left_out,
        cut: false,
    }
}

fn counted(tree: Tree) -> News {
    News::Counted(tree)
}

/// A folder of the server asked for, counted, and started.
fn fetching_a_folder(transfers: &mut Transfers, found: Tree) -> u64 {
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(found));
    transfers.answer(order.id, Choice::Start, false);
    order.id
}

/// A folder of this disk sent into `/srv/drop`, counted, and started.
fn sending_a_folder(transfers: &mut Transfers, found: Tree) -> u64 {
    transfers.send_folder(PathBuf::from("/Users/me/photos"), b"/srv/drop");
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(found));
    transfers.answer(order.id, Choice::Start, false);
    order.id
}

fn small() -> Tree {
    tree(
        &["a", "a/b"],
        &[("top.txt", 100), ("a/mid.txt", 10), ("a/b/deep.txt", 5)],
        0,
    )
}

fn jobs(transfers: &mut Transfers, id: u64, answers: usize) -> Vec<Job> {
    let mut jobs = Vec::new();
    for _ in 0..answers {
        let order = transfers.start().unwrap();
        assert_eq!(order.id, id);
        jobs.push(order.job);
        transfers.told(id, arrived());
    }
    jobs
}

#[test]
fn counts_a_folder_before_copying_any_of_it() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    assert_eq!(
        order.job,
        Job::CountRemote {
            from: b"/srv/docs".to_vec()
        }
    );
    assert_eq!(row(&transfers, 0).name, "docs");
    assert!(row(&transfers, 0).can_stop);
    transfers.told(order.id, News::Advanced { done: 3, total: 0 });
    assert!(
        row(&transfers, 0).said.contains('3'),
        "{:?}",
        row(&transfers, 0)
    );
    // Nothing runs while it is counted, nor once it is, until the user says.
    assert!(transfers.start().is_none());
    transfers.told(order.id, counted(small()));
    let asked = row(&transfers, 0);
    assert!(asked.said.contains('3'), "{}", asked.said);
    assert!(asked.said.contains("115 B"), "{}", asked.said);
    assert_eq!(choices(&transfers, 0), [Choice::Start, Choice::Skip]);
    assert!(transfers.asking() && transfers.start().is_none());
    // Copying or not is asked once: it holds for no other file.
    assert!(!asked.grouped);
}

#[test]
fn says_what_a_count_left_out() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(tree(&[], &[("x", 1)], 4)));
    let asked = row(&transfers, 0);
    assert!(asked.said.contains('4'), "{}", asked.said);
    // A tree with no file is said so.
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(tree(&[], &[], 0)));
    assert!(row(&transfers, 0).said.contains('0'));
}

#[test]
fn a_tree_too_large_is_not_copied_at_all() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    let mut cut = small();
    cut.cut = true;
    transfers.told(order.id, counted(cut));
    let row = row(&transfers, 0);
    assert!(
        row.problem && row.can_retry && row.choices.is_empty(),
        "{row:?}"
    );
    assert!(!transfers.asking() && transfers.start().is_none());
}

#[test]
fn a_tree_not_wanted_is_left() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(small()));
    transfers.answer(order.id, Choice::Skip, false);
    assert_eq!(row(&transfers, 0).said, "Skipped");
    assert!(transfers.start().is_none());
}

#[test]
fn a_count_that_fails_or_is_stopped_says_so() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Server(FilesError::Denied)));
    assert!(row(&transfers, 0).problem);
    transfers.retry(order.id);
    let again = transfers.start().unwrap();
    assert!(matches!(again.job, Job::CountRemote { .. }));
    transfers.stop(again.id);
    transfers.told(again.id, refused(FetchError::Stopped));
    assert_eq!(row(&transfers, 0).said, "Stopped");
}

#[test]
fn fetches_a_folder_by_making_its_folders_then_fetching_its_files() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    let fetch = |from: &str, folder: &str, name: &str| Job::Fetch {
        from: from.as_bytes().to_vec(),
        folder: PathBuf::from(folder),
        name: name.into(),
        replace: false,
        restart: false,
        resume: false,
    };
    let make = |parent: &str, name: &str| Job::MakeDisk {
        parent: PathBuf::from(parent),
        name: name.into(),
    };
    assert_eq!(
        jobs(&mut transfers, id, 6),
        [
            make("/Users/me/Downloads", "docs"),
            make("/Users/me/Downloads/docs", "a"),
            make("/Users/me/Downloads/docs/a", "b"),
            fetch("/srv/docs/top.txt", "/Users/me/Downloads/docs", "top.txt"),
            fetch(
                "/srv/docs/a/mid.txt",
                "/Users/me/Downloads/docs/a",
                "mid.txt"
            ),
            fetch(
                "/srv/docs/a/b/deep.txt",
                "/Users/me/Downloads/docs/a/b",
                "deep.txt"
            ),
        ]
    );
    // Nothing else is asked: it is over.
    assert!(transfers.start().is_none());
    assert_eq!(row(&transfers, 0).said, "Done: 3 files, 115 B");
    assert!(!row(&transfers, 0).problem);
}

#[test]
fn sends_a_folder_by_making_its_folders_then_sending_its_files() {
    let mut transfers = Transfers::default();
    transfers.send_folder(PathBuf::from("/Users/me/photos"), b"/srv/drop");
    let count = transfers.start().unwrap();
    assert_eq!(
        count.job,
        Job::CountDisk {
            from: "/Users/me/photos".into()
        }
    );
    transfers.told(count.id, counted(small()));
    transfers.answer(count.id, Choice::Start, false);
    let send = |from: &str, folder: &str, name: &str| Job::Send {
        from: PathBuf::from(from),
        folder: folder.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        way: Way::New,
        restart: false,
        resume: false,
        expect: None,
    };
    let make = |parent: &str, name: &str| Job::MakeRemote {
        parent: parent.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
    };
    assert_eq!(
        jobs(&mut transfers, count.id, 6),
        [
            make("/srv/drop", "photos"),
            make("/srv/drop/photos", "a"),
            make("/srv/drop/photos/a", "b"),
            send("/Users/me/photos/top.txt", "/srv/drop/photos", "top.txt"),
            send(
                "/Users/me/photos/a/mid.txt",
                "/srv/drop/photos/a",
                "mid.txt"
            ),
            send(
                "/Users/me/photos/a/b/deep.txt",
                "/srv/drop/photos/a/b",
                "deep.txt"
            ),
        ]
    );
}

#[test]
fn a_sent_folder_says_which_folder_of_the_server_changed_once_over() {
    let mut transfers = Transfers::default();
    let id = sending_a_folder(&mut transfers, small());
    for _ in 0..5 {
        transfers.start().unwrap();
        assert_eq!(transfers.told(id, arrived()), None);
    }
    transfers.start().unwrap();
    assert_eq!(transfers.told(id, arrived()), Some(b"/srv/drop".to_vec()));
}

#[test]
fn tells_how_far_a_folder_is_by_its_bytes() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    // The three folders, then top.txt.
    for _ in 0..4 {
        transfers.start().unwrap();
        transfers.told(id, arrived());
    }
    transfers.start().unwrap();
    transfers.told(id, News::Advanced { done: 5, total: 10 });
    let running = row(&transfers, 0);
    // 100 and half of 10, of 115.
    let fraction = running.fraction.unwrap();
    assert!((fraction - 105.0 / 115.0).abs() < 0.001, "{fraction}");
    assert!(
        running.said.contains("105 B") && running.said.contains("115 B"),
        "{}",
        running.said
    );
    assert!(
        running.said.contains("1 of 3") || running.said.contains('1'),
        "{}",
        running.said
    );
    assert!(running.can_stop && !running.problem);
}

#[test]
fn a_file_of_a_folder_bearing_its_name_asks_what_to_do_about_that_file() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    for _ in 0..3 {
        transfers.start().unwrap();
        transfers.told(id, arrived());
    }
    // top.txt is there already.
    transfers.start().unwrap();
    transfers.told(id, refused(FetchError::Taken));
    let asked = row(&transfers, 0);
    assert!(asked.said.contains("top.txt"), "{}", asked.said);
    assert_eq!(
        choices(&transfers, 0),
        [Choice::Replace, Choice::KeepBoth, Choice::Skip]
    );
    assert!(transfers.asking() && transfers.start().is_none());

    transfers.answer(id, Choice::Replace, false);
    let again = transfers.start().unwrap();
    let Job::Fetch { name, replace, .. } = &again.job else {
        panic!("{again:?}");
    };
    assert_eq!((name.to_str(), *replace), (Some("top.txt"), true));
    transfers.told(id, arrived());
    // On to the next file, not back to the same one.
    let Job::Fetch { name, .. } = transfers.start().unwrap().job else {
        panic!("not a fetching");
    };
    assert_eq!(name.to_str(), Some("mid.txt"));
}

#[test]
fn a_choice_for_all_holds_for_the_other_files_of_the_folder() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    for _ in 0..3 {
        transfers.start().unwrap();
        transfers.told(id, arrived());
    }
    transfers.start().unwrap();
    transfers.told(id, refused(FetchError::Taken));
    assert!(row(&transfers, 0).grouped);
    transfers.answer(id, Choice::Skip, true);
    assert!(!transfers.asking());
    transfers.start().unwrap();
    transfers.told(id, refused(FetchError::Taken));
    // Skipped without asking.
    assert!(!transfers.asking());
    transfers.start().unwrap();
    transfers.told(id, refused(FetchError::Taken));
    assert!(transfers.start().is_none());
    let over = row(&transfers, 0);
    assert!(over.said.contains('3'), "{}", over.said);
}

#[test]
fn a_file_that_fails_does_not_stop_the_others() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    for _ in 0..3 {
        transfers.start().unwrap();
        transfers.told(id, arrived());
    }
    transfers.start().unwrap();
    transfers.told(id, refused(FetchError::Server(FilesError::Denied)));
    for _ in 0..2 {
        transfers.start().unwrap();
        transfers.told(id, arrived());
    }
    assert!(transfers.start().is_none());
    let over = row(&transfers, 0);
    assert!(over.problem && over.can_retry, "{over:?}");
    assert!(
        over.said.contains('2') && over.said.contains('1'),
        "{}",
        over.said
    );
}

#[test]
fn nothing_goes_into_a_folder_that_could_not_be_made() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    // The root, then a fails.
    transfers.start().unwrap();
    transfers.told(id, arrived());
    transfers.start().unwrap();
    let taken = TransferError::Folder(FolderError::NotAFolder);
    transfers.told(id, News::Ended(Err(taken)));
    // b is below a: not tried. Its files neither.
    let mut asked = Vec::new();
    while let Some(order) = transfers.start() {
        asked.push(order.job);
        transfers.told(id, arrived());
    }
    let names: Vec<_> = asked
        .iter()
        .map(|job| match job {
            Job::Fetch { name, .. } => name.to_string_lossy().into_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(names, ["top.txt"]);
    let over = row(&transfers, 0);
    assert!(over.problem, "{over:?}");
}

#[test]
fn a_folder_may_be_stopped_while_a_file_of_it_is_carried() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    transfers.start().unwrap();
    assert!(transfers.stop(id), "the session is told");
    transfers.told(id, refused(FetchError::Stopped));
    assert_eq!(row(&transfers, 0).said, "Stopped");
    assert!(transfers.start().is_none());
    // Tried again, it is counted anew.
    transfers.retry(id);
    assert!(matches!(
        transfers.start().unwrap().job,
        Job::CountRemote { .. }
    ));
}

#[test]
fn a_folder_asking_is_stopped_at_once() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(b"/srv/docs".to_vec(), PathBuf::from("/Users/me/Downloads"));
    let order = transfers.start().unwrap();
    transfers.told(order.id, counted(small()));
    assert!(!transfers.stop(order.id));
    assert_eq!(row(&transfers, 0).said, "Stopped");
}

#[test]
fn a_folder_with_a_name_this_disk_refuses_asks_for_another_before_counting() {
    let mut transfers = Transfers::default();
    transfers.fetch_folder(
        b"/srv/a\xe2\x80\xaeb".to_vec(),
        PathBuf::from("/Users/me/Downloads"),
    );
    assert!(transfers.start().is_none());
    assert_eq!(choices(&transfers, 0), [Choice::Rename, Choice::Skip]);
    transfers.answer(1, Choice::Rename, false);
    let order = transfers.start().unwrap();
    assert!(matches!(order.job, Job::CountRemote { .. }));
    transfers.told(order.id, counted(tree(&[], &[("x", 1)], 0)));
    transfers.answer(order.id, Choice::Start, false);
    let Job::MakeDisk { name, .. } = transfers.start().unwrap().job else {
        panic!("not a folder");
    };
    assert_eq!(name.to_str(), Some("a_b"));
}

#[test]
fn the_end_of_the_session_cuts_a_folder_short() {
    let mut transfers = Transfers::default();
    let id = fetching_a_folder(&mut transfers, small());
    transfers.start().unwrap();
    transfers.told(id, arrived());
    transfers.session_ended();
    let cut = row(&transfers, 0);
    assert!(cut.problem && !cut.can_retry && !cut.can_stop, "{cut:?}");
    assert!(!transfers.busy());
}

#[test]
fn says_why_a_folder_failed_in_each_language() {
    let errors = [
        TransferError::Folder(FolderError::NotAFolder),
        TransferError::Folder(FolderError::Name),
        TransferError::Folder(FolderError::Disk("No space".to_owned())),
        TransferError::Folder(FolderError::Server(FilesError::Denied)),
        TransferError::Count("No such file".to_owned()),
    ];
    let mut said = Vec::new();
    for error in errors {
        for language in LANGUAGES {
            let mut transfers = Transfers::default();
            transfers.send_folder(PathBuf::from("/Users/me/photos"), b"/srv/drop");
            let order = transfers.start().unwrap();
            transfers.told(order.id, News::Ended(Err(error.clone())));
            let row = transfers.row(0, language).unwrap();
            assert!(row.problem && row.can_retry);
            said.push(row.said);
        }
    }
    let count = said.len();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), count, "{said:?}");
}

fn resumes(order: &Order) -> bool {
    match &order.job {
        Job::Fetch { resume, .. } | Job::Send { resume, .. } => *resume,
        other => panic!("{other:?}"),
    }
}

#[test]
fn goes_on_with_what_an_earlier_transfer_left_only_once_chosen() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    sent(&mut transfers, &["/tmp/b"]);
    let order = transfers.start().unwrap();
    assert!(!resumes(&order));
    transfers.told(order.id, refused(FetchError::Partial));
    // What going on checks, and that it proves nothing more, is said.
    let asked = row(&transfers, 0);
    assert!(
        asked.explained[0].contains("64 KiB"),
        "{:?}",
        asked.explained
    );
    assert_eq!(asked.choices[0].choice, Choice::Resume);

    transfers.answer(order.id, Choice::Resume, false);
    let again = transfers.start().unwrap();
    assert!(resumes(&again));
    assert_eq!(fetch_name(&again), ("a".to_owned(), false, false));
    transfers.told(again.id, arrived());

    let order = transfers.start().unwrap();
    transfers.told(order.id, unsent(UploadError::Partial));
    transfers.answer(order.id, Choice::Resume, false);
    let again = transfers.start().unwrap();
    assert!(resumes(&again));
    assert_eq!(send_name(&again), ("b".to_owned(), Way::New, false));
}

#[test]
fn a_part_that_does_not_match_can_only_be_started_again() {
    for mismatch in [refused(FetchError::Mismatch), unsent(UploadError::Mismatch)] {
        let mut transfers = Transfers::default();
        if matches!(mismatch, News::Ended(Err(TransferError::Fetch(_)))) {
            fetched(&mut transfers, &["/srv/a"]);
        } else {
            sent(&mut transfers, &["/tmp/a"]);
        }
        let order = transfers.start().unwrap();
        transfers.told(order.id, mismatch);
        assert_eq!(choices(&transfers, 0), [Choice::Restart, Choice::Skip]);
        assert!(
            row(&transfers, 0).said.contains("match"),
            "{}",
            row(&transfers, 0).said
        );
        // Going on is not taken, whatever is said.
        transfers.answer(order.id, Choice::Resume, false);
        assert!(transfers.asking());
        transfers.answer(order.id, Choice::Restart, false);
        let again = transfers.start().unwrap();
        assert!(!resumes(&again));
    }
}

#[test]
fn starting_over_chosen_for_all_holds_for_a_part_that_does_not_match() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, refused(FetchError::Partial));
    transfers.answer(a.id, Choice::Restart, true);
    transfers.start().unwrap();
    transfers.told(a.id, arrived());
    let b = transfers.start().unwrap();
    transfers.told(b.id, refused(FetchError::Mismatch));
    assert!(!transfers.asking());
    assert!(!resumes(&transfers.start().unwrap()));
}

#[test]
fn going_on_chosen_for_all_holds_where_it_is_offered_only() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a", "/srv/b"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, refused(FetchError::Partial));
    transfers.answer(a.id, Choice::Resume, true);
    transfers.start().unwrap();
    transfers.told(a.id, arrived());
    let b = transfers.start().unwrap();
    transfers.told(b.id, refused(FetchError::Partial));
    // Taken for it, without asking.
    assert!(!transfers.asking());
    assert!(resumes(&transfers.start().unwrap()));
}

#[test]
fn a_part_gone_on_with_that_does_not_match_asks_again_without_going_on() {
    let mut transfers = Transfers::default();
    fetched(&mut transfers, &["/srv/a"]);
    let order = transfers.start().unwrap();
    transfers.told(order.id, refused(FetchError::Partial));
    transfers.answer(order.id, Choice::Resume, false);
    let again = transfers.start().unwrap();
    transfers.told(again.id, refused(FetchError::Mismatch));
    assert_eq!(choices(&transfers, 0), [Choice::Restart, Choice::Skip]);
}

#[test]
fn files_and_folders_dropped_together_are_sent_each_as_what_it_is() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("notes.txt");
    let folder = temp.path().join("photos");
    std::fs::write(&file, "x").unwrap();
    std::fs::create_dir(&folder).unwrap();
    let missing = temp.path().join("gone");
    let mut transfers = Transfers::default();

    transfers.send_paths(
        &[folder.clone(), file.clone(), missing.clone()],
        b"/srv/drop",
    );

    // The files first, as one choice; each folder counted before any copy.
    let names: Vec<_> = rows(&transfers).into_iter().map(|row| row.name).collect();
    assert_eq!(names, ["notes.txt", "gone", "photos"]);
    let first = transfers.start().unwrap();
    assert!(matches!(first.job, Job::Send { .. }), "{first:?}");
    transfers.told(first.id, arrived());
    // What cannot be found is still asked of the server's side, which says why.
    let second = transfers.start().unwrap();
    assert!(matches!(second.job, Job::Send { .. }));
    transfers.told(
        second.id,
        unsent(UploadError::Local("No such file".to_owned())),
    );
    let third = transfers.start().unwrap();
    assert_eq!(third.job, Job::CountDisk { from: folder });
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_not_taken_for_a_folder() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut transfers = Transfers::default();

    transfers.send_paths(&[link], b"/srv/drop");

    // Sent as a file, which the sending refuses: nothing goes through a link.
    let order = transfers.start().unwrap();
    assert!(matches!(order.job, Job::Send { .. }), "{order:?}");
}

#[test]
fn nothing_dropped_asks_nothing() {
    let mut transfers = Transfers::default();
    transfers.send_paths(&[], b"/srv/drop");
    assert!(transfers.is_empty() && transfers.start().is_none());
}

// Removing.

fn removed_file(path: &str) -> Job {
    Job::RemoveFile {
        path: path.as_bytes().to_vec(),
    }
}

fn removed_folder(path: &str) -> Job {
    Job::RemoveFolder {
        path: path.as_bytes().to_vec(),
    }
}

fn denied() -> News {
    News::Ended(Err(TransferError::Remove(RemoveError::Server(
        FilesError::Denied,
    ))))
}

/// What a count for the removal of `/srv/docs` finds in the small tree.
fn removal_small() -> Tree {
    tree(
        &["docs", "docs/a", "docs/a/b"],
        &[
            ("docs/top.txt", 100),
            ("docs/a/mid.txt", 10),
            ("docs/a/b/deep.txt", 5),
        ],
        0,
    )
}

fn counting_for_removal(parent: &str, items: &[(&str, bool)]) -> Job {
    Job::CountForRemoval {
        parent: parent.as_bytes().to_vec(),
        items: items
            .iter()
            .map(|&(name, folder)| (name.as_bytes().to_vec(), folder))
            .collect(),
    }
}

/// A folder of the server counted for removal, and said to go.
fn removing_a_folder(transfers: &mut Transfers, found: Tree) -> u64 {
    transfers.remove(b"/srv/docs".to_vec(), true);
    let order = transfers.start().unwrap();
    assert_eq!(order.job, counting_for_removal("/srv", &[("docs", true)]));
    transfers.told(order.id, counted(found));
    transfers.answer(order.id, Choice::Delete, false);
    order.id
}

#[test]
fn removes_nothing_before_the_user_says_so() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/a.txt".to_vec(), false);

    assert!(transfers.start().is_none());
    assert!(transfers.asking());
    let asked = row(&transfers, 0);
    assert_eq!(asked.name, "a.txt");
    assert!(asked.said.contains("a.txt"), "{}", asked.said);
    assert!(asked.said.contains("cannot be undone"), "{}", asked.said);
    // Cancelling is offered after deleting, never taken for it.
    assert_eq!(choices(&transfers, 0), [Choice::Delete, Choice::Skip]);
    assert_eq!(asked.choices[1].label, "Cancel");
    assert!(!asked.grouped);

    transfers.answer(1, Choice::Skip, false);
    assert!(transfers.start().is_none());
    assert_eq!(row(&transfers, 0).said, "Skipped");
}

#[test]
fn removes_a_file_once_said_and_tells_which_folder_changed() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/a.txt".to_vec(), false);
    transfers.answer(1, Choice::Delete, false);

    let order = transfers.start().unwrap();
    assert_eq!(order.job, removed_file("/srv/a.txt"));
    assert_eq!(transfers.told(order.id, arrived()), Some(b"/srv".to_vec()));
    assert_eq!(row(&transfers, 0).said, "Deleted: 1 file");
    assert!(transfers.start().is_none());
}

#[test]
fn a_file_at_the_root_of_the_server_says_the_root_changed() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/a.txt".to_vec(), false);
    transfers.answer(1, Choice::Delete, false);
    let order = transfers.start().unwrap();
    assert_eq!(transfers.told(order.id, arrived()), Some(b"/".to_vec()));
}

#[test]
fn counts_a_folder_before_asking_and_says_what_goes() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/docs".to_vec(), true);
    let order = transfers.start().unwrap();
    assert!(matches!(order.job, Job::CountForRemoval { .. }));
    assert!(transfers.start().is_none());
    let found = tree(
        &["docs", "docs/a", "docs/a/b"],
        &[("docs/x", 100), ("docs/a/y", 20)],
        2,
    );
    transfers.told(order.id, counted(found));

    let asked = row(&transfers, 0);
    assert!(asked.said.contains("2 files"), "{}", asked.said);
    assert!(asked.said.contains("3 folders"), "{}", asked.said);
    assert!(asked.said.contains("120 B"), "{}", asked.said);
    assert!(asked.said.contains("cannot be undone"), "{}", asked.said);
    // What could not be read stays, and is said.
    assert!(asked.said.contains('2'), "{}", asked.said);
    assert_eq!(choices(&transfers, 0), [Choice::Delete, Choice::Skip]);
    assert!(transfers.start().is_none());
}

#[test]
fn removes_the_files_then_the_folders_deepest_first() {
    let mut transfers = Transfers::default();
    let id = removing_a_folder(&mut transfers, removal_small());

    assert_eq!(
        jobs(&mut transfers, id, 6),
        [
            removed_file("/srv/docs/top.txt"),
            removed_file("/srv/docs/a/mid.txt"),
            removed_file("/srv/docs/a/b/deep.txt"),
            removed_folder("/srv/docs/a/b"),
            removed_folder("/srv/docs/a"),
            removed_folder("/srv/docs"),
        ]
    );
    assert!(transfers.start().is_none());
    assert_eq!(row(&transfers, 0).said, "Deleted: 3 files, 3 folders");
    assert!(!row(&transfers, 0).problem);
}

#[test]
fn the_server_is_told_which_folder_changed_once_a_folder_is_removed() {
    let mut transfers = Transfers::default();
    let id = removing_a_folder(&mut transfers, removal_small());
    for _ in 0..5 {
        transfers.start().unwrap();
        assert_eq!(transfers.told(id, arrived()), None);
    }
    transfers.start().unwrap();
    assert_eq!(transfers.told(id, arrived()), Some(b"/srv".to_vec()));
}

#[test]
fn a_file_that_stays_keeps_its_folders_and_the_others_go() {
    let mut transfers = Transfers::default();
    let id = removing_a_folder(&mut transfers, removal_small());
    let mut asked = Vec::new();
    while let Some(order) = transfers.start() {
        let job = order.job.clone();
        asked.push(job.clone());
        // a/mid.txt cannot be removed.
        if job == removed_file("/srv/docs/a/mid.txt") {
            transfers.told(id, denied());
        } else {
            transfers.told(id, arrived());
        }
    }

    // Not tried: a and the folder itself still hold a file.
    assert_eq!(
        asked,
        [
            removed_file("/srv/docs/top.txt"),
            removed_file("/srv/docs/a/mid.txt"),
            removed_file("/srv/docs/a/b/deep.txt"),
            removed_folder("/srv/docs/a/b"),
        ]
    );
    let over = row(&transfers, 0);
    assert!(over.problem && over.can_retry, "{over:?}");
    // Three went; the file and the two folders it holds did not.
    assert!(over.said.contains("3 deleted"), "{}", over.said);
    assert!(over.said.contains("3 not deleted"), "{}", over.said);
    assert!(over.said.contains("Access denied"), "{}", over.said);
}

#[test]
fn a_folder_that_cannot_be_removed_keeps_those_above_it() {
    let mut transfers = Transfers::default();
    let id = removing_a_folder(
        &mut transfers,
        tree(&["docs", "docs/a"], &[("docs/a/x", 1)], 0),
    );
    let mut asked = Vec::new();
    while let Some(order) = transfers.start() {
        asked.push(order.job.clone());
        if order.job == removed_folder("/srv/docs/a") {
            transfers.told(id, denied());
        } else {
            transfers.told(id, arrived());
        }
    }
    assert_eq!(
        asked,
        [removed_file("/srv/docs/a/x"), removed_folder("/srv/docs/a")]
    );
    assert!(row(&transfers, 0).problem);
}

#[test]
fn a_tree_too_large_to_be_seen_whole_is_not_removed() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/docs".to_vec(), true);
    let order = transfers.start().unwrap();
    let mut cut = small();
    cut.cut = true;
    transfers.told(order.id, counted(cut));
    let row = row(&transfers, 0);
    assert!(row.problem && row.choices.is_empty(), "{row:?}");
    assert!(!transfers.asking() && transfers.start().is_none());
}

#[test]
fn the_root_of_the_server_is_not_offered_for_removal() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/".to_vec(), true);
    transfers.remove(b"//".to_vec(), false);
    transfers.remove(Vec::new(), true);
    assert!(transfers.is_empty());
}

#[test]
fn a_removal_may_be_given_up_while_counted_and_tried_again() {
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/docs".to_vec(), true);
    let order = transfers.start().unwrap();
    assert!(transfers.stop(order.id));
    transfers.told(order.id, refused(FetchError::Stopped));
    assert_eq!(row(&transfers, 0).said, "Stopped");
    transfers.retry(order.id);
    assert!(matches!(
        transfers.start().unwrap().job,
        Job::CountForRemoval { .. }
    ));

    // A file is asked about again, not removed unasked.
    let mut transfers = Transfers::default();
    transfers.remove(b"/srv/a.txt".to_vec(), false);
    transfers.answer(1, Choice::Skip, false);
    transfers.retry(1);
    assert!(transfers.start().is_none());
    assert!(transfers.asking());
}

#[test]
fn a_removal_stopped_between_two_steps_goes_no_further() {
    let mut transfers = Transfers::default();
    let id = removing_a_folder(&mut transfers, removal_small());
    transfers.start().unwrap();
    assert!(transfers.stop(id));
    transfers.told(id, arrived());
    assert_eq!(row(&transfers, 0).said, "Stopped");
    assert!(transfers.start().is_none());
}

#[test]
fn says_why_a_removal_failed_in_each_language() {
    let errors = [
        TransferError::Remove(RemoveError::Name),
        TransferError::Remove(RemoveError::Server(FilesError::Denied)),
        TransferError::Remove(RemoveError::Server(FilesError::Missing)),
        TransferError::Remove(RemoveError::Server(FilesError::Refused("busy".to_owned()))),
    ];
    let mut said = Vec::new();
    for error in errors {
        for language in LANGUAGES {
            let mut transfers = Transfers::default();
            transfers.remove(b"/srv/a.txt".to_vec(), false);
            transfers.answer(1, Choice::Delete, false);
            let order = transfers.start().unwrap();
            transfers.told(order.id, News::Ended(Err(error.clone())));
            let row = transfers.row(0, language).unwrap();
            assert!(row.problem && row.can_retry, "{row:?}");
            said.push(row.said);
        }
    }
    let count = said.len();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), count, "{said:?}");
}

#[test]
fn every_language_asks_before_a_removal() {
    for language in LANGUAGES {
        let mut transfers = Transfers::default();
        transfers.remove(b"/srv/a.txt".to_vec(), false);
        let single = transfers.row(0, language).unwrap();
        transfers.remove(b"/srv/docs".to_vec(), true);
        let order = transfers.start().unwrap();
        transfers.told(order.id, counted(small()));
        let many = transfers.row(1, language).unwrap();
        for row in [single, many] {
            assert_eq!(row.choices.len(), 2, "{language:?}");
            assert!(row.choices.iter().all(|offered| !offered.label.is_empty()));
            assert!(!row.said.is_empty());
        }
    }
}

#[test]
fn several_files_are_asked_about_once_and_removed_one_by_one() {
    let mut transfers = Transfers::default();
    transfers.remove_many(
        b"/srv",
        &[(b"a.txt".to_vec(), false), (b"b.txt".to_vec(), false)],
    );

    // Nothing to count: asked at once, once.
    assert!(transfers.start().is_none());
    assert_eq!(transfers.len(), 1);
    let asked = row(&transfers, 0);
    assert!(asked.said.contains("2 files"), "{}", asked.said);
    assert!(asked.said.contains("cannot be undone"), "{}", asked.said);
    transfers.answer(1, Choice::Delete, false);
    assert_eq!(
        jobs(&mut transfers, 1, 2),
        [removed_file("/srv/a.txt"), removed_file("/srv/b.txt")]
    );
    assert_eq!(row(&transfers, 0).said, "Deleted: 2 files");
}

#[test]
fn files_and_folders_are_counted_together_and_removed_deepest_last() {
    let mut transfers = Transfers::default();
    transfers.remove_many(
        b"/srv",
        &[(b"a.txt".to_vec(), false), (b"docs".to_vec(), true)],
    );
    let count = transfers.start().unwrap();
    assert_eq!(
        count.job,
        counting_for_removal("/srv", &[("a.txt", false), ("docs", true)])
    );
    let found = tree(&["docs", "docs/sub"], &[("a.txt", 0), ("docs/sub/x", 5)], 0);
    transfers.told(count.id, counted(found));
    assert_eq!(choices(&transfers, 0), [Choice::Delete, Choice::Skip]);
    transfers.answer(count.id, Choice::Delete, false);

    assert_eq!(
        jobs(&mut transfers, count.id, 4),
        [
            removed_file("/srv/a.txt"),
            removed_file("/srv/docs/sub/x"),
            removed_folder("/srv/docs/sub"),
            removed_folder("/srv/docs"),
        ]
    );
    assert_eq!(row(&transfers, 0).said, "Deleted: 2 files, 2 folders");
}

#[test]
fn a_removal_of_several_is_named_by_the_first_and_says_how_many_follow() {
    let mut transfers = Transfers::default();
    transfers.remove_many(
        b"/srv",
        &[
            (b"a.txt".to_vec(), false),
            (b"b.txt".to_vec(), false),
            (b"c.txt".to_vec(), false),
        ],
    );
    assert_eq!(row(&transfers, 0).name, "a.txt (+2)");
    assert_eq!(row(&transfers, 0).route, "/srv");
}

#[test]
fn nothing_chosen_removes_nothing() {
    let mut transfers = Transfers::default();
    transfers.remove_many(b"/srv", &[]);
    transfers.remove_many(b"/srv", &[(Vec::new(), false)]);
    assert!(transfers.is_empty());
}
// Copying inside the server.

fn copied_file(from: &str, folder: &str, name: &str) -> Job {
    Job::CopyRemote {
        from: from.as_bytes().to_vec(),
        folder: folder.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        way: Way::New,
        restart: false,
    }
}

#[test]
fn copies_a_file_of_the_server_into_a_folder_of_the_server() {
    let mut transfers = Transfers::default();
    transfers.copy_on_server(b"/srv/a.txt".to_vec(), b"/srv/dest", false);

    let order = transfers.start().unwrap();
    assert_eq!(order.job, copied_file("/srv/a.txt", "/srv/dest", "a.txt"));
    let row = row(&transfers, 0);
    assert!(row.sends && !row.removes && row.copies, "{row:?}");
    assert_eq!(row.route, "/srv/a.txt → /srv/dest");
    assert_eq!(
        transfers.told(order.id, arrived()),
        Some(b"/srv/dest".to_vec())
    );
    assert_eq!(row_of(&transfers).said, "Done");
}

fn row_of(transfers: &Transfers) -> TransferRow {
    row(transfers, 0)
}

#[test]
fn a_copy_whose_name_is_borne_is_asked_about_and_never_written_over_in_place() {
    let mut transfers = Transfers::default();
    transfers.copy_on_server(b"/srv/a.txt".to_vec(), b"/srv", false);
    let order = transfers.start().unwrap();
    // The server could write over it in place: a copy is not offered that.
    transfers.told(order.id, taken_there(true, true));
    assert_eq!(
        choices(&transfers, 0),
        [Choice::Replace, Choice::KeepBoth, Choice::Skip]
    );

    transfers.answer(order.id, Choice::Replace, false);
    let again = transfers.start().unwrap();
    let Job::CopyRemote { way, .. } = again.job else {
        panic!("not a copy");
    };
    assert_eq!(way, Way::Rename);
    // Taken once more, as by a link: not offered again.
    transfers.told(again.id, taken_there(false, true));
    assert_eq!(choices(&transfers, 0), [Choice::KeepBoth, Choice::Skip]);

    transfers.answer(order.id, Choice::KeepBoth, false);
    let third = transfers.start().unwrap();
    assert_eq!(third.job, copied_file("/srv/a.txt", "/srv", "a (2).txt"));
}

#[test]
fn what_an_earlier_copy_left_can_only_be_started_again() {
    let mut transfers = Transfers::default();
    transfers.copy_on_server(b"/srv/a.txt".to_vec(), b"/srv/dest", false);
    let order = transfers.start().unwrap();
    transfers.told(order.id, unsent(UploadError::Partial));
    // A copy has no part to go on with.
    assert_eq!(choices(&transfers, 0), [Choice::Restart, Choice::Skip]);
    transfers.answer(order.id, Choice::Restart, false);
    let again = transfers.start().unwrap();
    let Job::CopyRemote { restart, .. } = again.job else {
        panic!("not a copy");
    };
    assert!(restart);
}

#[test]
fn copies_a_folder_of_the_server_by_making_its_folders_then_copying_its_files() {
    let mut transfers = Transfers::default();
    transfers.copy_on_server(b"/srv/docs".to_vec(), b"/srv/dest", true);
    let count = transfers.start().unwrap();
    assert_eq!(
        count.job,
        Job::CountRemote {
            from: b"/srv/docs".to_vec()
        }
    );
    transfers.told(count.id, counted(small()));
    assert_eq!(choices(&transfers, 0), [Choice::Start, Choice::Skip]);
    transfers.answer(count.id, Choice::Start, false);

    let make = |parent: &str, name: &str| Job::MakeRemote {
        parent: parent.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
    };
    assert_eq!(
        jobs(&mut transfers, count.id, 6),
        [
            make("/srv/dest", "docs"),
            make("/srv/dest/docs", "a"),
            make("/srv/dest/docs/a", "b"),
            copied_file("/srv/docs/top.txt", "/srv/dest/docs", "top.txt"),
            copied_file("/srv/docs/a/mid.txt", "/srv/dest/docs/a", "mid.txt"),
            copied_file("/srv/docs/a/b/deep.txt", "/srv/dest/docs/a/b", "deep.txt"),
        ]
    );
    assert_eq!(row_of(&transfers).said, "Done: 3 files, 115 B");
}

#[test]
fn a_folder_copied_into_its_own_folder_is_a_folder_completed_file_by_file() {
    let mut transfers = Transfers::default();
    transfers.copy_on_server(b"/srv/docs".to_vec(), b"/srv", true);
    let count = transfers.start().unwrap();
    transfers.told(count.id, counted(tree(&[], &[("x", 1)], 0)));
    transfers.answer(count.id, Choice::Start, false);
    // The folder is there already: made as is; its file asks.
    transfers.start().unwrap();
    transfers.told(count.id, arrived());
    transfers.start().unwrap();
    transfers.told(count.id, taken_there(true, true));
    assert!(
        row_of(&transfers).said.starts_with("x:"),
        "{}",
        row_of(&transfers).said
    );
    assert_eq!(
        choices(&transfers, 0),
        [Choice::Replace, Choice::KeepBoth, Choice::Skip]
    );
}

#[test]
fn a_copy_that_failed_says_why_in_each_language() {
    for language in LANGUAGES {
        let mut transfers = Transfers::default();
        transfers.copy_on_server(b"/srv/a.txt".to_vec(), b"/srv", false);
        let order = transfers.start().unwrap();
        transfers.told(order.id, unsent(UploadError::Server(FilesError::Denied)));
        let row = transfers.row(0, language).unwrap();
        assert!(
            row.problem && row.can_retry && !row.said.is_empty(),
            "{row:?}"
        );
    }
}

// Making a folder and renaming.

#[test]
fn makes_a_folder_at_once_since_the_user_gave_its_name() {
    let mut transfers = Transfers::default();
    transfers.new_folder(b"/srv", b"photos");

    assert!(!transfers.asking());
    let order = transfers.start().unwrap();
    assert_eq!(
        order.job,
        Job::NewFolder {
            parent: b"/srv".to_vec(),
            name: b"photos".to_vec()
        }
    );
    let row = row(&transfers, 0);
    assert_eq!((row.name.as_str(), row.route.as_str()), ("photos", "/srv"));
    assert!(row.makes && !row.renames);
    assert_eq!(transfers.told(order.id, arrived()), Some(b"/srv".to_vec()));
    assert_eq!(row_of(&transfers).said, "Done");
}

#[test]
fn renames_at_once_and_says_which_folder_changed() {
    let mut transfers = Transfers::default();
    transfers.rename(b"/srv", b"old.txt", b"new.txt");

    let order = transfers.start().unwrap();
    assert_eq!(
        order.job,
        Job::RenameRemote {
            parent: b"/srv".to_vec(),
            name: b"old.txt".to_vec(),
            new_name: b"new.txt".to_vec()
        }
    );
    let row = row(&transfers, 0);
    assert_eq!(row.name, "old.txt → new.txt");
    assert!(row.renames && !row.makes);
    assert_eq!(transfers.told(order.id, arrived()), Some(b"/srv".to_vec()));
}

#[test]
fn a_name_taken_is_said_and_the_gesture_may_be_made_again() {
    for language in LANGUAGES {
        let mut transfers = Transfers::default();
        transfers.rename(b"/srv", b"a", b"b");
        let order = transfers.start().unwrap();
        let taken = TransferError::Folder(FolderError::Taken);
        assert_eq!(transfers.told(order.id, News::Ended(Err(taken))), None);
        let row = transfers.row(0, language).unwrap();
        assert!(
            row.problem && row.can_retry && row.choices.is_empty(),
            "{row:?}"
        );
        assert!(!row.said.is_empty());
    }
}

#[test]
fn no_name_no_folder_and_no_rename() {
    let mut transfers = Transfers::default();
    transfers.new_folder(b"/srv", b"");
    transfers.new_folder(b"/srv", b"a/b");
    transfers.new_folder(b"relative", b"x");
    transfers.rename(b"/srv", b"", b"x");
    transfers.rename(b"/srv", b"a", b"");
    transfers.rename(b"/srv", b"a", b"a");
    assert!(transfers.is_empty());
}

// Editing a file of the server.

fn stale_there(by_rename: bool, in_place: bool) -> News {
    unsent(UploadError::Stale(present(by_rename, in_place)))
}

#[test]
fn fetches_a_file_to_edit_into_the_folder_given_and_tells_its_date() {
    let mut transfers = Transfers::default();
    let id = transfers.edit_fetch(b"/etc/app.conf".to_vec(), PathBuf::from("/private/edits/1"));

    let order = transfers.start().unwrap();
    assert_eq!(order.id, id);
    assert_eq!(
        order.job,
        Job::Fetch {
            from: b"/etc/app.conf".to_vec(),
            folder: "/private/edits/1".into(),
            name: OsString::from("app.conf"),
            replace: false,
            restart: false,
            resume: false,
        }
    );
    let arrived = News::Ended(Ok(Arrived {
        changed: false,
        modified: Some(1_700_000_000),
    }));
    assert_eq!(transfers.told(id, arrived), None);
}

#[test]
fn writes_an_edit_back_under_the_way_chosen_and_expecting_what_was_seen() {
    let mut transfers = Transfers::default();
    let expect = Some(Expect {
        size: Some(12),
        modified: Some(5),
    });
    let id = transfers.edit_send(
        PathBuf::from("/private/edits/1/app.conf"),
        b"/etc",
        b"app.conf",
        Way::InPlace,
        expect,
    );

    let order = transfers.start().unwrap();
    assert_eq!(order.id, id);
    assert_eq!(
        send_name(&order),
        ("app.conf".to_owned(), Way::InPlace, false)
    );
    let Job::Send { expect: asked, .. } = &order.job else {
        panic!("not a sending");
    };
    assert_eq!(*asked, expect);
    assert_eq!(transfers.told(id, arrived()), Some(b"/etc".to_vec()));
}

#[test]
fn a_file_changed_on_the_server_is_asked_about_and_what_is_chosen_goes_ahead() {
    let mut transfers = Transfers::default();
    let expect = Some(Expect {
        size: Some(1),
        modified: Some(1),
    });
    let id = transfers.edit_send(
        PathBuf::from("/private/edits/1/a"),
        b"/etc",
        b"a",
        Way::InPlace,
        expect,
    );
    let order = transfers.start().unwrap();
    transfers.told(id, stale_there(true, true));

    let asked = row(&transfers, 0);
    assert!(asked.said.contains("changed"), "{}", asked.said);
    assert_eq!(
        choices(&transfers, 0),
        [
            Choice::Replace,
            Choice::ReplaceInPlace,
            Choice::KeepBoth,
            Choice::Skip
        ]
    );
    // It is not gone over unasked.
    assert!(transfers.start().is_none());

    transfers.answer(order.id, Choice::ReplaceInPlace, false);
    let again = transfers.start().unwrap();
    let Job::Send { way, expect, .. } = again.job else {
        panic!("not a sending");
    };
    // The user saw what is there: nothing is expected of it any more.
    assert_eq!((way, expect), (Way::InPlace, None));
}

#[test]
fn keeping_both_after_a_change_writes_a_new_name_without_expecting() {
    let mut transfers = Transfers::default();
    let expect = Some(Expect {
        size: Some(1),
        modified: Some(1),
    });
    let id = transfers.edit_send(
        PathBuf::from("/p/a.txt"),
        b"/etc",
        b"a.txt",
        Way::Rename,
        expect,
    );
    transfers.start().unwrap();
    transfers.told(id, stale_there(true, true));
    transfers.answer(id, Choice::KeepBoth, false);
    let again = transfers.start().unwrap();
    assert_eq!(send_name(&again), ("a (2).txt".to_owned(), Way::New, false));
    let Job::Send { expect, .. } = again.job else {
        panic!("not a sending");
    };
    assert_eq!(expect, None);
}

#[test]
fn what_changed_is_not_a_choice_made_for_all_what_is_taken() {
    let mut transfers = Transfers::default();
    sent(&mut transfers, &["/tmp/a", "/tmp/b"]);
    let a = transfers.start().unwrap();
    transfers.told(a.id, taken_there(true, true));
    transfers.answer(a.id, Choice::Replace, true);
    transfers.start().unwrap();
    transfers.told(a.id, arrived());
    let b = transfers.start().unwrap();
    // Changed meanwhile: the choice for names taken does not hold for it.
    transfers.told(b.id, stale_there(true, true));
    assert!(transfers.asking());
}
