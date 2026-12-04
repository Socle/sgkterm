// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Editing a file of the server: fetched, opened, written back when saved.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
};

use sgkterm_core::{
    edit::{Edits, Event, Stamp},
    sftp::{Expect, Kind, Present, UploadError, Way},
    transfers::{Arrived, Choice, Job, News, TransferError, Transfers},
};

/// The files of the local disk, as the model sees them.
#[derive(Default)]
struct Disk(RefCell<HashMap<PathBuf, Stamp>>);

impl Disk {
    fn put(&self, path: &str, size: u64, modified: u64) {
        self.0
            .borrow_mut()
            .insert(PathBuf::from(path), Stamp { size, modified });
    }
    fn of(&self) -> impl Fn(&Path) -> Option<Stamp> + '_ {
        |path| self.0.borrow().get(path).copied()
    }
}

fn present() -> Present {
    Present {
        kind: Kind::File,
        size: Some(3),
        modified: None,
        by_rename: true,
        in_place: true,
    }
}

fn arrived(modified: u32) -> News {
    News::Ended(Ok(Arrived {
        changed: false,
        modified: Some(modified),
    }))
}

struct Setup {
    transfers: Transfers,
    edits: Edits,
    disk: Disk,
    edit: u64,
}

/// An edit whose file arrived and was opened.
fn opened() -> Setup {
    let mut transfers = Transfers::default();
    let mut edits = Edits::default();
    let disk = Disk::default();
    let edit = edits.begin(&mut transfers, b"/etc/app.conf".to_vec(), "/p/1".into());
    let order = transfers.start().unwrap();
    disk.put("/p/1/app.conf", 10, 100);
    transfers.told(order.id, arrived(50));
    let events = edits.told(order.id, &arrived(50), &disk.of());
    assert_eq!(
        events,
        [Event::Ready {
            edit,
            local: "/p/1/app.conf".into()
        }]
    );
    Setup {
        transfers,
        edits,
        disk,
        edit,
    }
}

#[test]
fn begins_by_fetching_the_file_into_the_folder_of_the_edit() {
    let mut transfers = Transfers::default();
    let mut edits = Edits::default();
    edits.begin(&mut transfers, b"/etc/app.conf".to_vec(), "/p/1".into());
    let order = transfers.start().unwrap();
    let Job::Fetch { from, folder, .. } = order.job else {
        panic!("not a fetching");
    };
    assert_eq!((from, folder), (b"/etc/app.conf".to_vec(), "/p/1".into()));
}

#[test]
fn a_file_not_fetched_is_no_edit() {
    let mut transfers = Transfers::default();
    let mut edits = Edits::default();
    let disk = Disk::default();
    let edit = edits.begin(&mut transfers, b"/etc/app.conf".to_vec(), "/p/1".into());
    let order = transfers.start().unwrap();
    let news = News::Ended(Err(TransferError::Fetch(
        sgkterm_core::sftp::FetchError::Stopped,
    )));
    assert_eq!(
        edits.told(order.id, &news, &disk.of()),
        [Event::Failed {
            edit,
            folder: "/p/1".into()
        }]
    );
    assert!(edits.is_empty());
}

#[test]
fn nothing_is_sent_while_the_file_is_as_it_was() {
    let mut s = opened();
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    assert!(s.transfers.start().is_none());
}

#[test]
fn a_saved_file_asks_the_way_once_it_stays_as_it_is_for_two_polls() {
    let mut s = opened();
    s.disk.put("/p/1/app.conf", 12, 200);
    // The editor may be writing still: it is awaited.
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    s.disk.put("/p/1/app.conf", 13, 201);
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    assert_eq!(
        s.edits.poll(&mut s.transfers, &s.disk.of()),
        [Event::AskWay { edit: s.edit }]
    );
    // Asked once, not at each poll.
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    assert!(s.transfers.start().is_none());
}

#[test]
fn the_way_chosen_sends_what_was_seen_and_holds_for_the_next_saves() {
    let mut s = opened();
    s.disk.put("/p/1/app.conf", 12, 200);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits
        .choose_way(s.edit, Some(Way::InPlace), &mut s.transfers);

    let order = s.transfers.start().unwrap();
    let Job::Send {
        from,
        folder,
        name,
        way,
        expect,
        ..
    } = order.job.clone()
    else {
        panic!("not a sending");
    };
    assert_eq!(from, PathBuf::from("/p/1/app.conf"));
    assert_eq!(
        (folder, name, way),
        (b"/etc".to_vec(), b"app.conf".to_vec(), Way::InPlace)
    );
    // What was fetched: its size and the date of the server.
    assert_eq!(
        expect,
        Some(Expect {
            size: Some(10),
            modified: Some(50)
        })
    );
    s.transfers.told(order.id, arrived(70));
    assert_eq!(
        s.edits.told(order.id, &arrived(70), &s.disk.of()),
        [Event::Saved { edit: s.edit }]
    );

    // A second save goes straight, expecting what the first one left.
    s.disk.put("/p/1/app.conf", 14, 300);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.poll(&mut s.transfers, &s.disk.of());
    let order = s.transfers.start().unwrap();
    let Job::Send { way, expect, .. } = order.job else {
        panic!("not a sending");
    };
    assert_eq!(way, Way::InPlace);
    assert_eq!(
        expect,
        Some(Expect {
            size: Some(12),
            modified: Some(70)
        })
    );
}

#[test]
fn refusing_the_way_sends_nothing_and_asks_again_at_the_next_save() {
    let mut s = opened();
    s.disk.put("/p/1/app.conf", 12, 200);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.choose_way(s.edit, None, &mut s.transfers);
    assert!(s.transfers.start().is_none());
    assert!(s.edits.unsent(s.edit));

    s.disk.put("/p/1/app.conf", 15, 400);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    assert_eq!(
        s.edits.poll(&mut s.transfers, &s.disk.of()),
        [Event::AskWay { edit: s.edit }]
    );
}

#[test]
fn a_change_on_the_server_does_not_end_the_edit_it_is_asked_about() {
    let mut s = opened();
    s.disk.put("/p/1/app.conf", 12, 200);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits
        .choose_way(s.edit, Some(Way::Rename), &mut s.transfers);
    let order = s.transfers.start().unwrap();
    let stale = News::Ended(Err(TransferError::Send(UploadError::Stale(present()))));
    s.transfers.told(order.id, stale.clone());
    assert_eq!(s.edits.told(order.id, &stale, &s.disk.of()), []);
    // The question is still waiting: nothing is lost.
    assert_eq!(s.edits.poll(&mut s.transfers, &s.disk.of()), []);
    assert!(s.edits.unsent(s.edit));
}

#[test]
fn a_sending_skipped_leaves_the_edit_unsent_but_alive() {
    let mut s = opened();
    s.disk.put("/p/1/app.conf", 12, 200);
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits.poll(&mut s.transfers, &s.disk.of());
    s.edits
        .choose_way(s.edit, Some(Way::Rename), &mut s.transfers);
    let order = s.transfers.start().unwrap();
    // Changed meanwhile, and the user gave it up: the transfer is gone.
    let stale = News::Ended(Err(TransferError::Send(UploadError::Stale(present()))));
    s.transfers.told(order.id, stale.clone());
    s.edits.told(order.id, &stale, &s.disk.of());
    s.transfers.answer(order.id, Choice::Skip, false);
    s.transfers.clear();
    assert_eq!(
        s.edits.poll(&mut s.transfers, &s.disk.of()),
        [Event::NotSaved { edit: s.edit }]
    );
    assert!(s.edits.unsent(s.edit));
}

#[test]
fn closing_removes_the_copy_only_when_the_server_has_it() {
    let mut s = opened();
    assert!(!s.edits.unsent(s.edit));
    let ended = s.edits.finish(s.edit, &s.disk.of());
    assert_eq!(ended.folder, PathBuf::from("/p/1"));
    assert!(!ended.keep);
    assert!(s.edits.is_empty());

    let mut s = opened();
    s.disk.put("/p/1/app.conf", 99, 900);
    // Edited after the last sending, never sent.
    assert!(s.edits.finish(s.edit, &s.disk.of()).keep);
}
