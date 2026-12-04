// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fetching a file from a server in memory that may answer anything.

use std::{
    ffi::OsStr,
    fs, io,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use russh_sftp::{
    protocol::{
        Attrs, Data, FileAttributes, Handle, OpenFlags, SftpHandle, SftpString, Status, StatusCode,
    },
    server,
};
use sgkterm_core::sftp::{
    Bounds, Fetch, FetchError, Fetched, Files, FilesError, adapted_name, kept_name,
};
use tempfile::TempDir;

const FOLDER: u32 = 0o040_755;
const FILE: u32 = 0o100_644;
const PIPE: u32 = 0o010_644;
const WRITTEN: u32 = 1_700_000_000;

/// How the server answers a reading.
#[derive(Clone, Copy)]
enum Serves {
    /// All that was asked, as far as the file goes.
    All,
    /// Never more than this many bytes.
    Short(usize),
    /// One byte more than asked.
    Over,
    /// No byte, without saying the file is over.
    Nothing,
    /// It says nothing more.
    Silent,
    /// All that was asked, after this long.
    Late(Duration),
    /// All up to this offset, then it fails.
    Until(u64),
}

/// The one file of a server.
#[derive(Clone)]
struct Remote {
    content: Vec<u8>,
    mode: Option<u32>,
    /// The size it says the file has, whatever it holds.
    size: Option<u64>,
    /// The size and date it says once the file was read.
    later: Option<(u64, u32)>,
    serves: Serves,
    refuses: Option<StatusCode>,
}

impl Remote {
    fn holding(content: impl Into<Vec<u8>>) -> Self {
        let content = content.into();
        Self {
            size: Some(content.len() as u64),
            content,
            mode: Some(FILE),
            later: None,
            serves: Serves::All,
            refuses: None,
        }
    }
}

/// What the server was asked.
#[derive(Debug, Default)]
struct Asked {
    /// Each file opened, with the bits of how.
    opened: Vec<(Vec<u8>, u32)>,
    closed: usize,
    read: bool,
    /// How many bytes were asked for in all.
    requested: u64,
}

struct Fake {
    remote: Remote,
    asked: Arc<Mutex<Asked>>,
}

impl Fake {
    fn attributes(&self, id: u32, size: Option<u64>, written: u32) -> Attrs {
        Attrs {
            id,
            attrs: FileAttributes {
                size,
                permissions: self.remote.mode,
                mtime: Some(written),
                ..FileAttributes::empty()
            },
        }
    }
}

impl server::Handler for Fake {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn stat(&mut self, id: u32, _: SftpString) -> Result<Attrs, StatusCode> {
        Ok(self.attributes(id, self.remote.size, WRITTEN))
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if let Some(status) = self.remote.refuses {
            return Err(status);
        }
        let opened = (filename.into_bytes(), flags.bits());
        self.asked.lock().unwrap().opened.push(opened);
        Ok(Handle {
            id,
            handle: SftpHandle::from("file"),
        })
    }

    async fn fstat(&mut self, id: u32, _: SftpHandle) -> Result<Attrs, StatusCode> {
        let read = self.asked.lock().unwrap().read;
        Ok(match self.remote.later {
            Some((size, written)) if read => self.attributes(id, Some(size), written),
            _ => self.attributes(id, self.remote.size, WRITTEN),
        })
    }

    async fn read(
        &mut self,
        id: u32,
        _: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        {
            let mut asked = self.asked.lock().unwrap();
            asked.read = true;
            asked.requested += u64::from(len);
        }
        let mut len = len as usize;
        match self.remote.serves {
            Serves::All => {}
            Serves::Short(most) => len = len.min(most),
            Serves::Over => {
                return Ok(Data {
                    id,
                    data: vec![b'x'; len + 1],
                });
            }
            Serves::Nothing => {
                return Ok(Data {
                    id,
                    data: Vec::new(),
                });
            }
            Serves::Silent => return std::future::pending().await,
            Serves::Late(long) => tokio::time::sleep(long).await,
            Serves::Until(end) if offset >= end => return Err(StatusCode::ConnectionLost),
            Serves::Until(_) => {}
        }
        let content = &self.remote.content;
        let start = usize::try_from(offset).unwrap().min(content.len());
        let end = (start + len).min(content.len());
        if start == end {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: content[start..end].to_vec(),
        })
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        self.asked.lock().unwrap().closed += 1;
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}

async fn server_of(remote: Remote, bounds: Bounds) -> (Files, Arc<Mutex<Asked>>) {
    let (near, far) = tokio::io::duplex(64 * 1024);
    let asked = Arc::new(Mutex::new(Asked::default()));
    let fake = Fake {
        remote,
        asked: Arc::clone(&asked),
    };
    server::run(far, fake).await;
    (Files::open(near, bounds).await.unwrap(), asked)
}

fn unmarked(_: &fs::File) -> io::Result<()> {
    Ok(())
}

/// A fetching of `/srv/report` into `folder` as `report`, nothing chosen.
fn into(folder: &Path) -> Fetch<'_> {
    Fetch {
        from: b"/srv/report",
        folder,
        name: OsStr::new("report"),
        replace: false,
        restart: false,
        resume: false,
        mark: &unmarked,
    }
}

fn go_on(_: u64, _: u64) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// Fetches the file of `remote` into an empty folder of its own.
async fn fetch(remote: Remote) -> (TempDir, Result<Fetched, FetchError>, Arc<Mutex<Asked>>) {
    let folder = TempDir::new().unwrap();
    let (files, asked) = server_of(remote, Bounds::default()).await;
    let fetched = files.fetch(into(folder.path()), go_on).await;
    (folder, fetched, asked)
}

/// The names in a folder.
fn held(folder: &TempDir) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Bytes that no wrong order would leave unchanged.
fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at / 7 + at / 40_009) as u8).collect()
}

#[tokio::test]
async fn fetches_a_file_whole() {
    let content = bytes(3 * 1024 * 1024 + 17);
    let folder = TempDir::new().unwrap();
    let (files, asked) = server_of(Remote::holding(content.clone()), Bounds::default()).await;
    let mut told = Vec::new();

    let fetched = files
        .fetch(into(folder.path()), |done, size| {
            told.push((done, size));
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    let file = folder.path().join("report");
    assert_eq!(
        fetched,
        Fetched {
            file: file.clone(),
            bytes: content.len() as u64,
            changed: false,
            modified: Some(WRITTEN)
        }
    );
    assert!(fs::read(file).unwrap() == content);
    assert_eq!(held(&folder), ["report"]);
    let size = content.len() as u64;
    assert_eq!(told.first(), Some(&(0, size)));
    assert_eq!(told.last(), Some(&(size, size)));
    assert!(told.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let asked = asked.lock().unwrap();
    let read = OpenFlags::READ.bits();
    assert_eq!(asked.opened, [(b"/srv/report".to_vec(), read)]);
    assert_eq!(asked.closed, 1);
}

#[tokio::test]
async fn asks_again_for_what_a_short_answer_left() {
    let content = bytes(200_000);
    let remote = Remote {
        serves: Serves::Short(999),
        ..Remote::holding(content.clone())
    };

    let (folder, fetched, _) = fetch(remote).await;

    assert!(!fetched.unwrap().changed);
    assert!(fs::read(folder.path().join("report")).unwrap() == content);
}

#[tokio::test]
async fn fetches_an_empty_file() {
    let (folder, fetched, _) = fetch(Remote::holding("")).await;

    assert_eq!(fetched.unwrap().bytes, 0);
    assert_eq!(held(&folder), ["report"]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_fetched_file_may_not_be_run_nor_read_by_more_than_its_source() {
    use std::os::unix::fs::PermissionsExt;

    // The mask of the account may take more away, never give.
    for (source, most) in [
        (Some(0o104_777), 0o666),
        (Some(0o102_755), 0o644),
        (Some(0o100_600), 0o600),
        (Some(0o100_000), 0o600),
    ] {
        let remote = Remote {
            mode: source,
            ..Remote::holding("#!/bin/sh\n")
        };

        let (folder, fetched, _) = fetch(remote).await;

        let mode = fs::metadata(fetched.unwrap().file)
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode & !most, 0, "{source:?} gave {mode:o}");
        assert_eq!(mode & 0o600, 0o600, "{source:?} gave {mode:o}");
        drop(folder);
    }
}

#[tokio::test]
async fn marks_a_file_before_it_holds_anything() {
    let folder = TempDir::new().unwrap();
    let (files, _) = server_of(Remote::holding("content"), Bounds::default()).await;
    let marked = Mutex::new(Vec::new());
    let mark = |file: &fs::File| {
        marked.lock().unwrap().push(file.metadata()?.len());
        Ok(())
    };

    let fetch = Fetch {
        mark: &mark,
        ..into(folder.path())
    };
    files.fetch(fetch, go_on).await.unwrap();

    assert_eq!(*marked.lock().unwrap(), [0]);
}

#[tokio::test]
async fn keeps_nothing_it_could_not_mark() {
    let folder = TempDir::new().unwrap();
    let (files, asked) = server_of(Remote::holding("content"), Bounds::default()).await;
    let mark = |_: &fs::File| Err(io::Error::other("no mark here"));

    let fetch = Fetch {
        mark: &mark,
        ..into(folder.path())
    };
    let fetched = files.fetch(fetch, go_on).await;

    assert_eq!(
        fetched.unwrap_err(),
        FetchError::Disk("no mark here".to_owned())
    );
    assert!(held(&folder).is_empty());
    assert_eq!(asked.lock().unwrap().closed, 1);
}

#[tokio::test]
async fn leaves_what_bears_the_name_alone() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("report");
    fs::write(&file, "mine").unwrap();
    let (files, asked) = server_of(Remote::holding("theirs"), Bounds::default()).await;

    let fetched = files.fetch(into(folder.path()), go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Taken);
    assert_eq!(fs::read(file).unwrap(), b"mine");
    assert!(asked.lock().unwrap().opened.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn follows_no_link_that_bears_the_name() {
    let elsewhere = TempDir::new().unwrap();
    let precious = elsewhere.path().join("precious");
    fs::write(&precious, "mine").unwrap();
    for target in [precious.clone(), elsewhere.path().join("nowhere")] {
        let folder = TempDir::new().unwrap();
        let link = folder.path().join("report");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (files, _) = server_of(Remote::holding("theirs"), Bounds::default()).await;

        let kept = files.fetch(into(folder.path()), go_on).await;
        assert_eq!(kept.unwrap_err(), FetchError::Taken);

        // Chosen, the link is replaced, not what it leads to.
        let replace = Fetch {
            replace: true,
            ..into(folder.path())
        };
        files.fetch(replace, go_on).await.unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_file());
        assert_eq!(fs::read(&link).unwrap(), b"theirs");
    }
    assert_eq!(fs::read(precious).unwrap(), b"mine");
    assert!(!elsewhere.path().join("nowhere").exists());
}

#[tokio::test]
async fn replaces_a_file_when_chosen() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("report");
    fs::write(&file, "mine, and much longer than theirs").unwrap();
    let (files, _) = server_of(Remote::holding("theirs"), Bounds::default()).await;

    let replace = Fetch {
        replace: true,
        ..into(folder.path())
    };
    files.fetch(replace, go_on).await.unwrap();

    assert_eq!(fs::read(file).unwrap(), b"theirs");
    assert_eq!(held(&folder), ["report"]);
}

#[tokio::test]
async fn never_replaces_a_folder() {
    let folder = TempDir::new().unwrap();
    fs::create_dir(folder.path().join("report")).unwrap();
    let (files, _) = server_of(Remote::holding("theirs"), Bounds::default()).await;

    let replace = Fetch {
        replace: true,
        ..into(folder.path())
    };
    let fetched = files.fetch(replace, go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Taken);
    assert!(folder.path().join("report").is_dir());
}

#[tokio::test]
async fn does_not_overwrite_what_appeared_meanwhile() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("report");
    let (files, _) = server_of(Remote::holding("theirs"), Bounds::default()).await;

    let fetched = files
        .fetch(into(folder.path()), |_, _| {
            fs::write(&file, "mine").unwrap();
            ControlFlow::Continue(())
        })
        .await;

    assert_eq!(fetched.unwrap_err(), FetchError::Taken);
    assert_eq!(fs::read(file).unwrap(), b"mine");
    assert_eq!(held(&folder).len(), 2, "{:?}", held(&folder));
}

#[tokio::test]
async fn writes_under_no_name_leading_elsewhere() {
    let outside = TempDir::new().unwrap();
    let folder = outside.path().join("chosen");
    fs::create_dir(&folder).unwrap();
    let (files, asked) = server_of(Remote::holding("theirs"), Bounds::default()).await;
    let long = "x".repeat(256);

    for name in [
        "",
        ".",
        "..",
        "../report",
        "a/report",
        "/etc/report",
        "nul\0byte",
        "two\nlines",
        "invoice\u{202e}fdp.app",
        &long,
    ] {
        let fetch = Fetch {
            name: OsStr::new(name),
            ..into(&folder)
        };
        let fetched = files.fetch(fetch, go_on).await;
        assert_eq!(fetched.unwrap_err(), FetchError::Name, "{name:?}");
    }

    assert!(asked.lock().unwrap().opened.is_empty());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}

#[test]
fn keeps_a_name_as_it_is_or_not_at_all() {
    for name in ["report.txt", ".profile", "a b\\c:d", "café"] {
        assert_eq!(
            kept_name(name.as_bytes()).as_deref(),
            Some(OsStr::new(name))
        );
    }
    for name in [&b""[..], b"..", b"a/b", b"bell\x07", &[b'x'; 256]] {
        assert_eq!(kept_name(name), None, "{name:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_mac_takes_no_name_that_is_not_text() {
    assert_eq!(kept_name(b"caf\xe9"), None);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_takes_a_name_that_is_not_text() {
    use std::os::unix::ffi::OsStrExt;

    assert_eq!(
        kept_name(b"caf\xe9").as_deref(),
        Some(OsStr::from_bytes(b"caf\xe9"))
    );
    assert_eq!(kept_name(b"caf\xe9\x1b"), None);
}

#[test]
fn proposes_a_name_the_disk_takes() {
    for (given, proposed) in [
        (&b"caf\xe9.txt"[..], "caf\u{fffd}.txt"),
        (b"two\nlines", "two_lines"),
        (b"a/b", "a_b"),
        (b"..", "file"),
        (b"", "file"),
        ("invoice\u{202e}fdp.app".as_bytes(), "invoice_fdp.app"),
    ] {
        assert_eq!(adapted_name(given), proposed);
    }
    // A long name is shortened between two letters, keeping its ending.
    let long = format!("{}.tar", "é".repeat(200));
    let proposed = adapted_name(long.as_bytes());
    assert!(proposed.len() <= 255, "{}", proposed.len());
    assert!(proposed.starts_with("éé") && proposed.ends_with("é.tar"));
    // Whatever is proposed is kept.
    for given in [long.as_bytes(), &[b'.'; 300], &[0xff; 300]] {
        let proposed = adapted_name(given);
        assert!(kept_name(proposed.as_bytes()).is_some(), "{proposed:?}");
    }
}

#[tokio::test]
async fn fetches_only_what_the_server_says_is_a_file() {
    for mode in [Some(FOLDER), Some(PIPE), None] {
        let remote = Remote {
            mode,
            ..Remote::holding("content")
        };

        let (folder, fetched, asked) = fetch(remote).await;

        assert_eq!(fetched.unwrap_err(), FetchError::NotAFile, "{mode:?}");
        assert!(asked.lock().unwrap().opened.is_empty());
        assert!(held(&folder).is_empty());
    }
}

#[tokio::test]
async fn fetches_no_file_of_unknown_size() {
    let remote = Remote {
        size: None,
        ..Remote::holding("content")
    };

    let (folder, fetched, _) = fetch(remote).await;

    assert!(
        matches!(fetched, Err(FetchError::Server(FilesError::Unreadable(_)))),
        "{fetched:?}"
    );
    assert!(held(&folder).is_empty());
}

#[tokio::test]
async fn says_why_a_file_cannot_be_opened() {
    let remote = Remote {
        refuses: Some(StatusCode::PermissionDenied),
        ..Remote::holding("content")
    };

    let (folder, fetched, _) = fetch(remote).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Server(FilesError::Denied));
    assert!(held(&folder).is_empty());
}

#[tokio::test]
async fn keeps_nothing_of_a_file_ending_early() {
    let remote = Remote {
        size: Some(100_000),
        ..Remote::holding(bytes(40_000))
    };

    let (folder, fetched, asked) = fetch(remote).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Shorter);
    assert!(held(&folder).is_empty());
    assert_eq!(asked.lock().unwrap().closed, 1);
}

#[tokio::test]
async fn says_that_a_file_holds_more_than_it_announced() {
    let remote = Remote {
        size: Some(4),
        ..Remote::holding("growing")
    };

    let (folder, fetched, _) = fetch(remote).await;

    let fetched = fetched.unwrap();
    assert!(fetched.changed);
    assert_eq!(fs::read(fetched.file).unwrap(), b"grow");
    drop(folder);
}

#[tokio::test]
async fn says_that_a_file_was_written_meanwhile() {
    for later in [(7, WRITTEN + 1), (9, WRITTEN)] {
        let remote = Remote {
            later: Some(later),
            ..Remote::holding("content")
        };

        let (_folder, fetched, _) = fetch(remote).await;

        assert!(fetched.unwrap().changed, "{later:?}");
    }
}

#[tokio::test]
async fn takes_no_answer_that_cannot_be_right() {
    for serves in [Serves::Over, Serves::Nothing] {
        let remote = Remote {
            serves,
            ..Remote::holding(bytes(100))
        };

        let (folder, fetched, _) = fetch(remote).await;

        assert!(
            matches!(fetched, Err(FetchError::Server(FilesError::Unreadable(_)))),
            "{fetched:?}"
        );
        assert!(held(&folder).is_empty());
    }
}

#[tokio::test]
async fn gives_up_on_a_server_that_goes_silent() {
    let remote = Remote {
        serves: Serves::Silent,
        ..Remote::holding("content")
    };
    let folder = TempDir::new().unwrap();
    let bounds = Bounds {
        within: Duration::from_millis(300),
        ..Bounds::default()
    };
    let (files, _) = server_of(remote, bounds).await;

    let fetched = files.fetch(into(folder.path()), go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Server(FilesError::Lost));
    assert!(held(&folder).is_empty());
}

/// A slow link answers late: what is waited for is the bound given, not the
/// shorter delay of the library.
#[tokio::test(start_paused = true)]
async fn waits_for_a_slow_server_as_long_as_the_bounds_say() {
    let remote = Remote {
        serves: Serves::Late(Duration::from_secs(20)),
        ..Remote::holding("content")
    };

    let (_folder, fetched, _) = fetch(remote).await;

    assert_eq!(fetched.unwrap().bytes, 7);
}

/// A file of 256 KiB whose server is lost after 64 KiB.
fn cut() -> Remote {
    Remote {
        serves: Serves::Until(64 * 1024),
        ..Remote::holding(bytes(256 * 1024))
    }
}

const PART: &str = "report.262144-1700000000.sgkterm-part";

#[tokio::test]
async fn a_fetching_cut_keeps_what_came_under_another_name() {
    let (folder, fetched, _) = fetch(cut()).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Server(FilesError::Lost));
    assert_eq!(held(&folder), [PART]);
    let part = fs::read(folder.path().join(PART)).unwrap();
    assert!(part == bytes(64 * 1024), "{} bytes", part.len());
}

#[tokio::test]
async fn stops_when_told_to() {
    let folder = TempDir::new().unwrap();
    let (files, asked) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    let fetched = files
        .fetch(into(folder.path()), |done, _| {
            if done == 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .await;

    assert_eq!(fetched.unwrap_err(), FetchError::Stopped);
    assert_eq!(held(&folder), [PART]);
    assert_eq!(asked.lock().unwrap().closed, 1);
    // Stopped before anything came, nothing is left.
    let empty = TempDir::new().unwrap();
    let stopped = files
        .fetch(into(empty.path()), |_, _| ControlFlow::Break(()))
        .await;
    assert_eq!(stopped.unwrap_err(), FetchError::Stopped);
    assert!(held(&empty).is_empty());
}

#[tokio::test]
async fn starts_over_a_part_only_when_chosen() {
    let folder = TempDir::new().unwrap();
    let part: PathBuf = folder.path().join(PART);
    fs::write(&part, "what came before").unwrap();
    let content = bytes(256 * 1024);
    let (files, _) = server_of(Remote::holding(content.clone()), Bounds::default()).await;

    let kept = files.fetch(into(folder.path()), go_on).await;
    assert_eq!(kept.unwrap_err(), FetchError::Partial);
    assert_eq!(fs::read(&part).unwrap(), b"what came before");

    let restart = Fetch {
        restart: true,
        ..into(folder.path())
    };
    files.fetch(restart, go_on).await.unwrap();
    assert_eq!(held(&folder), ["report"]);
    assert!(fs::read(folder.path().join("report")).unwrap() == content);
}

#[cfg(unix)]
#[tokio::test]
async fn starting_over_follows_no_link_left_as_a_part() {
    let folder = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    let precious = elsewhere.path().join("precious");
    fs::write(&precious, "mine").unwrap();
    std::os::unix::fs::symlink(&precious, folder.path().join(PART)).unwrap();
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    let restart = Fetch {
        restart: true,
        ..into(folder.path())
    };
    files.fetch(restart, go_on).await.unwrap();

    assert_eq!(fs::read(precious).unwrap(), b"mine");
    assert_eq!(held(&folder), ["report"]);
}

#[tokio::test]
async fn fetches_a_file_whose_name_leaves_no_room_for_the_part() {
    for name in ["x".repeat(255), "é".repeat(127)] {
        let folder = TempDir::new().unwrap();
        let (files, _) = server_of(cut(), Bounds::default()).await;

        let long = Fetch {
            name: OsStr::new(&name),
            ..into(folder.path())
        };
        let fetched = files.fetch(long, go_on).await;

        assert_eq!(fetched.unwrap_err(), FetchError::Server(FilesError::Lost));
        let parts = held(&folder);
        assert!(parts[0].len() <= 255, "{}", parts[0].len());
        assert!(parts[0].ends_with(".262144-1700000000.sgkterm-part"));
        assert!(!parts[0].contains('\u{fffd}'));
    }
}

/// The folder a fetching left a part in, after `at` bytes came.
async fn left_after(at: u64) -> (TempDir, PathBuf) {
    let folder = TempDir::new().unwrap();
    let remote = Remote {
        serves: Serves::Until(at),
        ..Remote::holding(bytes(256 * 1024))
    };
    let (files, _) = server_of(remote, Bounds::default()).await;
    let cut = files.fetch(into(folder.path()), go_on).await;
    assert_eq!(cut.unwrap_err(), FetchError::Server(FilesError::Lost));
    let part = folder.path().join(PART);
    assert_eq!(fs::metadata(&part).unwrap().len(), at);
    (folder, part)
}

fn resuming(folder: &Path) -> Fetch<'_> {
    Fetch {
        resume: true,
        ..into(folder)
    }
}

#[tokio::test]
async fn goes_on_with_a_part_when_chosen_and_asks_only_for_what_is_missing() {
    let (folder, _) = left_after(192 * 1024).await;
    let content = bytes(256 * 1024);
    let (files, asked) = server_of(Remote::holding(content.clone()), Bounds::default()).await;

    let fetched = files.fetch(resuming(folder.path()), go_on).await.unwrap();

    assert_eq!((fetched.bytes, fetched.changed), (256 * 1024, false));
    assert_eq!(held(&folder), ["report"]);
    assert!(fs::read(folder.path().join("report")).unwrap() == content);
    // The end of the part, to compare, and the rest: not the whole file.
    let requested = asked.lock().unwrap().requested;
    assert!(requested <= 64 * 1024 + 64 * 1024 + 1, "{requested}");
}

#[tokio::test]
async fn says_how_far_a_resumed_fetching_is_from_where_it_goes_on() {
    let (folder, _) = left_after(192 * 1024).await;
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;
    let mut told = Vec::new();

    files
        .fetch(resuming(folder.path()), |done, size| {
            told.push((done, size));
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    assert_eq!(told.first(), Some(&(192 * 1024, 256 * 1024)));
    assert_eq!(told.last(), Some(&(256 * 1024, 256 * 1024)));
}

#[tokio::test]
async fn a_part_whose_end_is_not_that_of_the_file_is_not_gone_on_with() {
    let (folder, part) = left_after(192 * 1024).await;
    let mut held_bytes = fs::read(&part).unwrap();
    held_bytes[192 * 1024 - 10] ^= 0xff;
    fs::write(&part, &held_bytes).unwrap();
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    let fetched = files.fetch(resuming(folder.path()), go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Mismatch);
    // Left as it was, for the user to start over or leave.
    assert_eq!(fs::read(&part).unwrap(), held_bytes);
    assert_eq!(held(&folder), [PART]);
}

#[tokio::test]
async fn the_check_of_a_part_is_no_proof_and_looks_at_its_end_only() {
    let (folder, part) = left_after(192 * 1024).await;
    let mut held_bytes = fs::read(&part).unwrap();
    // Before the last 64 KiB: not compared.
    held_bytes[10] ^= 0xff;
    fs::write(&part, &held_bytes).unwrap();
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    files.fetch(resuming(folder.path()), go_on).await.unwrap();

    let fetched = fs::read(folder.path().join("report")).unwrap();
    assert_eq!(fetched.len(), 256 * 1024);
    assert!(fetched != bytes(256 * 1024));
}

#[tokio::test]
async fn a_part_longer_than_the_file_is_not_gone_on_with() {
    let folder = TempDir::new().unwrap();
    let part = folder.path().join(PART);
    fs::write(&part, bytes(300 * 1024)).unwrap();
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    let fetched = files.fetch(resuming(folder.path()), go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Mismatch);
    assert_eq!(fs::metadata(&part).unwrap().len(), 300 * 1024);
}

#[tokio::test]
async fn a_part_already_whole_is_put_in_place() {
    let folder = TempDir::new().unwrap();
    fs::write(folder.path().join(PART), bytes(256 * 1024)).unwrap();
    let (files, asked) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    files.fetch(resuming(folder.path()), go_on).await.unwrap();

    assert_eq!(held(&folder), ["report"]);
    assert!(asked.lock().unwrap().requested <= 64 * 1024 + 1);
}

#[tokio::test]
async fn an_empty_part_is_gone_on_with_from_the_start() {
    let folder = TempDir::new().unwrap();
    fs::write(folder.path().join(PART), "").unwrap();
    let content = bytes(256 * 1024);
    let (files, _) = server_of(Remote::holding(content.clone()), Bounds::default()).await;

    files.fetch(resuming(folder.path()), go_on).await.unwrap();

    assert!(fs::read(folder.path().join("report")).unwrap() == content);
}

#[tokio::test]
async fn going_on_without_a_part_is_a_plain_fetching() {
    let folder = TempDir::new().unwrap();
    let content = bytes(256 * 1024);
    let (files, _) = server_of(Remote::holding(content.clone()), Bounds::default()).await;

    files.fetch(resuming(folder.path()), go_on).await.unwrap();

    assert_eq!(held(&folder), ["report"]);
    assert!(fs::read(folder.path().join("report")).unwrap() == content);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_left_as_a_part_is_not_gone_on_with_nor_followed() {
    let folder = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    let precious = elsewhere.path().join("precious");
    fs::write(&precious, bytes(1024)).unwrap();
    std::os::unix::fs::symlink(&precious, folder.path().join(PART)).unwrap();
    let (files, _) = server_of(Remote::holding(bytes(256 * 1024)), Bounds::default()).await;

    let fetched = files.fetch(resuming(folder.path()), go_on).await;

    assert_eq!(fetched.unwrap_err(), FetchError::Mismatch);
    assert_eq!(fs::read(precious).unwrap(), bytes(1024));
}

#[tokio::test]
async fn starting_over_wins_over_going_on() {
    let (folder, _) = left_after(192 * 1024).await;
    let content = bytes(256 * 1024);
    let (files, asked) = server_of(Remote::holding(content.clone()), Bounds::default()).await;
    let both = Fetch {
        restart: true,
        ..resuming(folder.path())
    };

    files.fetch(both, go_on).await.unwrap();

    assert!(fs::read(folder.path().join("report")).unwrap() == content);
    // All of it, and the byte after, asked to see that it ends there.
    assert_eq!(asked.lock().unwrap().requested, 256 * 1024 + 1);
}

#[tokio::test]
async fn tells_the_date_the_server_gave_the_file_it_was_fetched_from() {
    let (_folder, fetched, _) = fetch(Remote::holding(bytes(1000))).await;
    assert_eq!(fetched.unwrap().modified, Some(WRITTEN));
}
