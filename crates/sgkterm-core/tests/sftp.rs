// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files of a server, read from a server in memory that may answer anything.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use russh_sftp::{
    protocol::{File, FileAttributes, Handle, Name, SftpHandle, SftpString, Status, StatusCode},
    server,
};
use sgkterm_core::sftp::{Bounds, Files, FilesError, Kind, Listing};

const FOLDER: u32 = 0o040_755;
const FILE: u32 = 0o100_644;
const LINK: u32 = 0o120_777;
const SOCKET: u32 = 0o140_755;

type Batch = Vec<(Vec<u8>, u32)>;

fn named(names: &[(&str, u32)]) -> Batch {
    names
        .iter()
        .map(|(name, mode)| (name.as_bytes().to_vec(), *mode))
        .collect()
}

/// What the server answers about the one folder it is asked for.
enum Script {
    /// These replies, then the end.
    Replies(Vec<Batch>),
    /// The same reply for ever.
    Endless(Batch),
    /// It does not open the folder.
    Refuses(StatusCode),
    /// It opens it, then says nothing more.
    Silent,
}

struct Fake {
    script: Script,
    sent: usize,
    closed: Arc<AtomicUsize>,
    /// What it answers when asked where a folder is.
    place: Batch,
}

impl server::Handler for Fake {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn opendir(&mut self, id: u32, _: SftpString) -> Result<Handle, StatusCode> {
        match self.script {
            Script::Refuses(status) => Err(status),
            _ => Ok(Handle {
                id,
                handle: SftpHandle::from("folder"),
            }),
        }
    }

    async fn readdir(&mut self, id: u32, _: SftpHandle) -> Result<Name, StatusCode> {
        let batch = match &self.script {
            Script::Replies(replies) => replies.get(self.sent).ok_or(StatusCode::Eof)?,
            Script::Endless(batch) => batch,
            Script::Silent => return std::future::pending().await,
            Script::Refuses(status) => return Err(*status),
        };
        let files = batch
            .iter()
            .map(|(name, mode)| File {
                filename: SftpString::from(name),
                longname: String::new(),
                attrs: FileAttributes {
                    size: Some(12),
                    permissions: Some(*mode),
                    mtime: Some(1_700_000_000),
                    ..FileAttributes::empty()
                },
            })
            .collect();
        self.sent += 1;
        Ok(Name { id, files })
    }

    async fn realpath(&mut self, id: u32, _: SftpString) -> Result<Name, StatusCode> {
        let files = self
            .place
            .iter()
            .map(|(name, _)| File {
                filename: SftpString::from(name),
                longname: String::new(),
                attrs: FileAttributes::empty(),
            })
            .collect();
        Ok(Name { id, files })
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        self.closed.fetch_add(1, Ordering::SeqCst);
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}

/// Lists the folder of a server answering as `script` says, and tells how many
/// times it was asked to close it.
async fn list(script: Script, bounds: Bounds) -> (Result<Listing, FilesError>, usize) {
    let (near, far) = tokio::io::duplex(64 * 1024);
    let closed = Arc::new(AtomicUsize::new(0));
    let fake = Fake {
        script,
        sent: 0,
        closed: Arc::clone(&closed),
        place: Vec::new(),
    };
    server::run(far, fake).await;
    let files = Files::open(near, bounds).await.unwrap();
    let listing = files.list(b"/srv").await;
    (listing, closed.load(Ordering::SeqCst))
}

fn names(listing: &Listing) -> Vec<&[u8]> {
    listing
        .entries
        .iter()
        .map(|entry| entry.name.as_slice())
        .collect()
}

#[tokio::test]
async fn lists_folders_first_with_what_the_server_knows() {
    let mut second = named(&[("Zoo", FOLDER), ("link", LINK), ("agent", SOCKET)]);
    // A name need not be UTF-8.
    second.push((b"caf\xe9".to_vec(), FILE));
    let first = named(&[
        (".", FOLDER),
        ("..", FOLDER),
        ("notes", FILE),
        ("etc", FOLDER),
    ]);

    let (listing, closed) = list(Script::Replies(vec![first, second]), Bounds::default()).await;
    let listing = listing.unwrap();

    assert_eq!(
        names(&listing),
        [&b"etc"[..], b"Zoo", b"agent", b"caf\xe9", b"link", b"notes"]
    );
    let kinds: Vec<_> = listing.entries.iter().map(|entry| entry.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Folder,
            Kind::Folder,
            Kind::Other,
            Kind::File,
            Kind::Link,
            Kind::File
        ]
    );
    let notes = listing.entries.last().unwrap();
    assert_eq!(notes.size, Some(12));
    assert_eq!(notes.modified, Some(1_700_000_000));
    assert_eq!(notes.permissions, Some(0o644));
    assert!(!listing.cut);
    assert_eq!(listing.refused, 0);
    assert_eq!(closed, 1);
}

#[tokio::test]
async fn refuses_what_is_no_name_of_a_file() {
    let long = "x".repeat(2000);
    let batch = named(&[
        ("a/b", FILE),
        ("../../etc/passwd", FILE),
        ("", FILE),
        ("nul\0byte", FILE),
        (&long, FILE),
        ("ok", FILE),
    ]);

    let (listing, _) = list(Script::Replies(vec![batch]), Bounds::default()).await;
    let listing = listing.unwrap();

    assert_eq!(names(&listing), [b"ok"]);
    assert_eq!(listing.refused, 5);
}

#[tokio::test]
async fn shows_names_without_what_a_screen_would_obey() {
    let batch = named(&[("evil\u{1b}[31m\u{202e}txt", FILE)]);

    let (listing, _) = list(Script::Replies(vec![batch]), Bounds::default()).await;
    let entry = &listing.unwrap().entries[0];

    assert_eq!(entry.shown(), "evil[31mtxt");
    // The name asked back to the server stays whole.
    assert_eq!(entry.name, "evil\u{1b}[31m\u{202e}txt".as_bytes());
}

#[tokio::test]
async fn stops_a_listing_that_never_ends() {
    let batch = named(&[("a", FILE), ("b", FILE), ("c", FILE)]);
    let bounds = Bounds {
        entries: 10,
        ..Bounds::default()
    };

    let (listing, closed) = list(Script::Endless(batch), bounds).await;
    let listing = listing.unwrap();

    assert_eq!(listing.entries.len(), 10);
    assert!(listing.cut);
    assert_eq!(closed, 1);
}

#[tokio::test]
async fn counts_what_it_does_not_keep_against_the_bound() {
    let bounds = Bounds {
        entries: 5,
        ..Bounds::default()
    };

    let (listing, _) = list(Script::Endless(named(&[(".", FOLDER)])), bounds).await;
    let listing = listing.unwrap();

    assert!(listing.entries.is_empty());
    assert!(listing.cut);
}

#[tokio::test]
async fn stops_when_the_names_take_too_much_room() {
    let bounds = Bounds {
        name_bytes: 10,
        ..Bounds::default()
    };

    let (listing, _) = list(Script::Endless(named(&[("four", FILE)])), bounds).await;
    let listing = listing.unwrap();

    assert_eq!(listing.entries.len(), 2);
    assert!(listing.cut);
}

#[tokio::test]
async fn stops_a_server_that_keeps_answering_nothing() {
    let (listing, closed) = list(Script::Endless(Vec::new()), Bounds::default()).await;

    assert!(
        matches!(listing, Err(FilesError::Unreadable(_))),
        "{listing:?}"
    );
    assert_eq!(closed, 1);
}

#[tokio::test]
async fn says_why_a_folder_cannot_be_read() {
    let (denied, closed) = list(
        Script::Refuses(StatusCode::PermissionDenied),
        Bounds::default(),
    )
    .await;
    assert_eq!(denied.unwrap_err(), FilesError::Denied);
    // Nothing was opened.
    assert_eq!(closed, 0);

    let (missing, _) = list(Script::Refuses(StatusCode::NoSuchFile), Bounds::default()).await;
    assert_eq!(missing.unwrap_err(), FilesError::Missing);

    let (refused, _) = list(Script::Refuses(StatusCode::Failure), Bounds::default()).await;
    assert!(
        matches!(refused, Err(FilesError::Refused(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn gives_up_on_a_server_that_goes_silent() {
    let bounds = Bounds {
        within: Duration::from_millis(300),
        ..Bounds::default()
    };

    let (listing, _) = list(Script::Silent, bounds).await;

    assert_eq!(listing.unwrap_err(), FilesError::Lost);
}

/// Lists `folder` of a server saying a relative one is at `place`.
async fn list_at(folder: &[u8], place: &[&[u8]]) -> Result<Listing, FilesError> {
    let (near, far) = tokio::io::duplex(64 * 1024);
    let fake = Fake {
        script: Script::Replies(Vec::new()),
        sent: 0,
        closed: Arc::default(),
        place: place.iter().map(|name| (name.to_vec(), FOLDER)).collect(),
    };
    server::run(far, fake).await;
    let files = Files::open(near, Bounds::default()).await.unwrap();
    files.list(folder).await
}

#[tokio::test]
async fn tells_where_the_folder_listed_is() {
    let listing = list_at(b".", &[b"/home/alice"]).await.unwrap();
    assert_eq!(listing.folder, b"/home/alice");
    // An absolute path is where it says: nothing is asked about it.
    let listing = list_at(b"/srv", &[]).await.unwrap();
    assert_eq!(listing.folder, b"/srv");
}

#[tokio::test]
async fn refuses_what_is_no_place_of_a_folder() {
    let long = [b"/".to_vec(), vec![b'x'; 5000]].concat();
    for place in [
        vec![],
        vec![&b"home/alice"[..]],
        vec![b""],
        vec![b"/ho\0me"],
        vec![&long[..]],
        vec![b"/one", b"/two"],
    ] {
        let found = list_at(b".", &place).await;
        assert!(
            matches!(found, Err(FilesError::Unreadable(_))),
            "{place:?}: {found:?}"
        );
    }
}
