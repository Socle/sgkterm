// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sending a file to a server in memory, which may answer anything.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write as _,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use russh_sftp::{
    protocol::{
        Attrs, FileAttributes, Handle, OpenFlags, Packet, SftpHandle, SftpString, Status,
        StatusCode, Version,
    },
    server,
};
use sgkterm_core::sftp::{
    Bounds, Copy, Expect, Files, FilesError, Kind, Present, Upload, UploadError, Uploaded, Way,
};
use tempfile::TempDir;

const WRITTEN: u32 = 1_700_000_000;
const RENAMES: &str = "posix-rename@openssh.com";
const SYNCS: &str = "fsync@openssh.com";
const COPIES: &str = "copy-data";

/// What the server holds under a path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    File(Vec<u8>, u32),
    Folder,
    Link(Vec<u8>),
    Pipe,
}

impl Node {
    fn attributes(&self) -> FileAttributes {
        let (size, mode) = match self {
            Self::File(content, mode) => (content.len() as u64, 0o100_000 | mode),
            Self::Folder => (4096, 0o040_755),
            Self::Link(_) => (7, 0o120_777),
            Self::Pipe => (0, 0o010_644),
        };
        FileAttributes {
            size: Some(size),
            permissions: Some(mode),
            mtime: Some(WRITTEN),
            ..FileAttributes::empty()
        }
    }
}

/// How the server misbehaves.
#[derive(Default, Clone)]
struct Quirks {
    /// The extensions it does not announce.
    lacks: Vec<&'static str>,
    /// Nothing may be created in its folders.
    closed_folders: bool,
    /// This file may not be written.
    read_only: Option<&'static str>,
    /// Writing at this offset fails, and every one after it.
    full_at: Option<u64>,
    /// Writing at this offset fails, and that one only.
    hole_at: Option<u64>,
    /// It says nothing about what is written.
    silent: bool,
    /// It answers each writing after this long.
    late: Option<Duration>,
    /// It says a file holds one byte less than it does.
    short_count: bool,
    refuses_closing: bool,
    refuses_modes: bool,
    /// A file appears under this name as another is closed.
    appears: Option<&'static str>,
}

#[derive(Default)]
struct Disk {
    nodes: BTreeMap<Vec<u8>, Node>,
    handles: HashMap<String, Vec<u8>>,
    /// What was asked, in order.
    log: Vec<String>,
    /// The mode each file was created with.
    created: Vec<u32>,
    /// The size a server says of a file, whatever it holds.
    claimed: HashMap<Vec<u8>, u64>,
}

impl Disk {
    /// Where a link leads, once.
    fn followed(&self, path: &[u8]) -> Vec<u8> {
        match self.nodes.get(path) {
            Some(Node::Link(target)) => target.clone(),
            _ => path.to_vec(),
        }
    }
}

struct Fake {
    disk: Arc<Mutex<Disk>>,
    quirks: Quirks,
}

fn done(id: u32) -> Result<Status, StatusCode> {
    Ok(Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    })
}

fn text(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// The next number of the data of an extension.
fn number(data: &mut &[u8]) -> u64 {
    let (number, rest) = data.split_at(8);
    *data = rest;
    u64::from_be_bytes(number.try_into().unwrap())
}

/// The next string of the data of an extension.
fn string(data: &mut &[u8]) -> Vec<u8> {
    let (length, rest) = data.split_at(4);
    let length = u32::from_be_bytes(length.try_into().unwrap()) as usize;
    let (string, rest) = rest.split_at(length);
    *data = rest;
    string.to_vec()
}

impl Fake {
    fn note(&self, what: String) {
        self.disk.lock().unwrap().log.push(what);
    }

    fn held(&self, handle: &SftpHandle) -> Vec<u8> {
        let handle = String::from_utf8_lossy(handle.as_ref()).into_owned();
        self.disk.lock().unwrap().handles[&handle].clone()
    }
}

impl server::Handler for Fake {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, StatusCode> {
        let mut version = Version::new();
        for extension in [RENAMES, SYNCS, COPIES] {
            if !self.quirks.lacks.contains(&extension) {
                version
                    .extensions
                    .insert(extension.to_owned(), "1".to_owned());
            }
        }
        Ok(version)
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let disk = self.disk.lock().unwrap();
        let path = path.into_bytes();
        let node = disk.nodes.get(&path).ok_or(StatusCode::NoSuchFile)?;
        let mut attrs = node.attributes();
        if let Some(size) = disk.claimed.get(&path) {
            attrs.size = Some(*size);
        }
        Ok(Attrs { id, attrs })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let disk = self.disk.lock().unwrap();
        let path = disk.followed(&path.into_bytes());
        let node = disk.nodes.get(&path).ok_or(StatusCode::NoSuchFile)?;
        let mut attrs = node.attributes();
        if let Some(size) = disk.claimed.get(&path) {
            attrs.size = Some(*size);
        }
        Ok(Attrs { id, attrs })
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        let path = filename.into_bytes();
        self.note(format!("open {} {}", text(&path), flags.bits()));
        let mut disk = self.disk.lock().unwrap();
        if flags.contains(OpenFlags::EXCLUDE) && disk.nodes.contains_key(&path) {
            return Err(StatusCode::Failure);
        }
        if self.quirks.read_only.map(str::as_bytes) == Some(&path[..]) {
            return Err(StatusCode::PermissionDenied);
        }
        let path = disk.followed(&path);
        match disk.nodes.get_mut(&path) {
            Some(Node::File(content, _)) => {
                if flags.contains(OpenFlags::TRUNCATE) {
                    content.clear();
                }
            }
            Some(_) => return Err(StatusCode::Failure),
            None if !flags.contains(OpenFlags::CREATE) => return Err(StatusCode::NoSuchFile),
            None if self.quirks.closed_folders => return Err(StatusCode::PermissionDenied),
            None => {
                let mode = attrs.permissions.unwrap_or(0o666) & 0o7777;
                disk.created.push(mode);
                disk.nodes
                    .insert(path.clone(), Node::File(Vec::new(), mode));
            }
        }
        let handle = format!("{id}");
        disk.handles.insert(handle.clone(), path);
        Ok(Handle {
            id,
            handle: SftpHandle::from(handle.as_str()),
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        if self.quirks.silent {
            return std::future::pending().await;
        }
        if let Some(long) = self.quirks.late {
            tokio::time::sleep(long).await;
        }
        let full = self.quirks.full_at.is_some_and(|at| offset >= at);
        if full || self.quirks.hole_at == Some(offset) {
            return Err(StatusCode::Failure);
        }
        let path = self.held(&handle);
        let mut disk = self.disk.lock().unwrap();
        let Some(Node::File(content, _)) = disk.nodes.get_mut(&path) else {
            return Err(StatusCode::Failure);
        };
        let start = usize::try_from(offset).unwrap();
        if content.len() < start + data.len() {
            content.resize(start + data.len(), 0);
        }
        content[start..start + data.len()].copy_from_slice(&data);
        done(id)
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<russh_sftp::protocol::Data, StatusCode> {
        let path = self.held(&handle);
        let disk = self.disk.lock().unwrap();
        let Some(Node::File(content, _)) = disk.nodes.get(&path) else {
            return Err(StatusCode::Failure);
        };
        let start = usize::try_from(offset).unwrap().min(content.len());
        let end = (start + len as usize).min(content.len());
        if start == end {
            return Err(StatusCode::Eof);
        }
        Ok(russh_sftp::protocol::Data {
            id,
            data: content[start..end].to_vec(),
        })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, StatusCode> {
        let path = self.held(&handle);
        let mut attrs = self.disk.lock().unwrap().nodes[&path].attributes();
        if self.quirks.short_count {
            attrs.size = attrs.size.map(|size| size.saturating_sub(1));
        }
        Ok(Attrs { id, attrs })
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        if self.quirks.refuses_modes && attrs.permissions.is_some() {
            return Err(StatusCode::PermissionDenied);
        }
        let path = self.held(&handle);
        let mut disk = self.disk.lock().unwrap();
        let Some(Node::File(content, mode)) = disk.nodes.get_mut(&path) else {
            return Err(StatusCode::Failure);
        };
        if let Some(size) = attrs.size {
            content.truncate(usize::try_from(size).unwrap());
        }
        if let Some(permissions) = attrs.permissions {
            *mode = permissions & 0o7777;
        }
        done(id)
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, StatusCode> {
        let path = self.held(&handle);
        self.note(format!("close {}", text(&path)));
        if let Some(name) = self.quirks.appears {
            let node = Node::File(b"another's".to_vec(), 0o644);
            self.disk
                .lock()
                .unwrap()
                .nodes
                .insert(name.as_bytes().to_vec(), node);
        }
        if self.quirks.refuses_closing {
            return Err(StatusCode::Failure);
        }
        done(id)
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Result<Status, StatusCode> {
        let path = filename.into_bytes();
        self.note(format!("remove {}", text(&path)));
        let removed = self.disk.lock().unwrap().nodes.remove(&path);
        removed.ok_or(StatusCode::NoSuchFile)?;
        done(id)
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: SftpString,
        newpath: SftpString,
    ) -> Result<Status, StatusCode> {
        let (old, new) = (oldpath.into_bytes(), newpath.into_bytes());
        self.note(format!("rename {} {}", text(&old), text(&new)));
        let mut disk = self.disk.lock().unwrap();
        if disk.nodes.contains_key(&new) {
            return Err(StatusCode::Failure);
        }
        let node = disk.nodes.remove(&old).ok_or(StatusCode::NoSuchFile)?;
        disk.nodes.insert(new, node);
        done(id)
    }

    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<Packet, StatusCode> {
        let mut data = &data[..];
        match request.as_str() {
            RENAMES => {
                let (old, new) = (string(&mut data), string(&mut data));
                self.note(format!("replace {} {}", text(&old), text(&new)));
                let mut disk = self.disk.lock().unwrap();
                if disk.nodes.get(&new) == Some(&Node::Folder) {
                    return Err(StatusCode::Failure);
                }
                let node = disk.nodes.remove(&old).ok_or(StatusCode::NoSuchFile)?;
                disk.nodes.insert(new, node);
            }
            SYNCS => self.note("sync".to_owned()),
            COPIES => {
                let from = String::from_utf8_lossy(&string(&mut data)).into_owned();
                let (offset, length) = (number(&mut data), number(&mut data));
                let to = String::from_utf8_lossy(&string(&mut data)).into_owned();
                let at = number(&mut data);
                self.note("copy-data".to_owned());
                let mut disk = self.disk.lock().unwrap();
                let (source, target) = (disk.handles[&from].clone(), disk.handles[&to].clone());
                let Some(Node::File(content, _)) = disk.nodes.get(&source).cloned() else {
                    return Err(StatusCode::Failure);
                };
                let start = usize::try_from(offset).unwrap().min(content.len());
                let end = match length {
                    0 => content.len(),
                    length => (start + usize::try_from(length).unwrap()).min(content.len()),
                };
                let Some(Node::File(copy, _)) = disk.nodes.get_mut(&target) else {
                    return Err(StatusCode::Failure);
                };
                let at = usize::try_from(at).unwrap();
                copy.resize(copy.len().max(at + end - start), 0);
                copy[at..at + end - start].copy_from_slice(&content[start..end]);
            }
            _ => return Err(StatusCode::OpUnsupported),
        }
        done(id).map(Packet::Status)
    }
}

const DEST: &str = "/srv/report";

/// A server holding `nodes` besides its folder, and a file of this disk to send.
struct Setup {
    files: Files,
    disk: Arc<Mutex<Disk>>,
    local: TempDir,
    from: PathBuf,
}

impl Setup {
    async fn new(content: &[u8], nodes: &[(&str, Node)], quirks: Quirks) -> Self {
        Self::within(content, nodes, quirks, Bounds::default()).await
    }

    async fn within(
        content: &[u8],
        nodes: &[(&str, Node)],
        quirks: Quirks,
        bounds: Bounds,
    ) -> Self {
        let mut disk = Disk::default();
        disk.nodes.insert(b"/srv".to_vec(), Node::Folder);
        for (path, node) in nodes {
            disk.nodes.insert(path.as_bytes().to_vec(), node.clone());
        }
        let disk = Arc::new(Mutex::new(disk));
        let (near, far) = tokio::io::duplex(64 * 1024);
        let fake = Fake {
            disk: Arc::clone(&disk),
            quirks,
        };
        server::run(far, fake).await;
        let local = TempDir::new().unwrap();
        let from = local.path().join("report");
        fs::write(&from, content).unwrap();
        mode(&from, 0o644);
        Self {
            files: Files::open(near, bounds).await.unwrap(),
            disk,
            local,
            from,
        }
    }

    /// A sending of the file to `/srv/report`, replacing nothing.
    fn upload(&self) -> Upload<'_> {
        Upload {
            from: &self.from,
            folder: b"/srv",
            name: b"report",
            way: Way::New,
            restart: false,
            resume: false,
            expect: None,
        }
    }

    async fn send(&self, way: Way) -> Result<Uploaded, UploadError> {
        let upload = Upload {
            way,
            ..self.upload()
        };
        self.files.upload(upload, go_on).await
    }

    /// Has the server say that a file holds `size` bytes.
    fn say_size(&self, path: &str, size: u64) {
        self.disk
            .lock()
            .unwrap()
            .claimed
            .insert(path.as_bytes().to_vec(), size);
    }

    fn set(&self, path: &str, node: Node) {
        self.disk
            .lock()
            .unwrap()
            .nodes
            .insert(path.as_bytes().to_vec(), node);
    }

    fn node(&self, path: &str) -> Option<Node> {
        self.disk
            .lock()
            .unwrap()
            .nodes
            .get(path.as_bytes())
            .cloned()
    }

    /// The paths held besides the folder.
    fn held(&self) -> Vec<String> {
        let disk = self.disk.lock().unwrap();
        disk.nodes
            .keys()
            .filter(|path| *path != b"/srv")
            .map(|path| text(path))
            .collect()
    }

    fn log(&self) -> Vec<String> {
        self.disk.lock().unwrap().log.clone()
    }
}

#[cfg(unix)]
fn mode(file: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(not(unix))]
fn mode(_: &Path, _: u32) {}

fn go_on(_: u64, _: u64) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

/// Bytes that no wrong order would leave unchanged.
fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at / 7 + at / 40_009) as u8).collect()
}

fn file(content: &str, mode: u32) -> Node {
    Node::File(content.into(), mode)
}

const PART: &str = "/srv/report.262144-";

/// The one part left on the server.
fn part(setup: &Setup) -> (String, Vec<u8>) {
    let parts: Vec<_> = setup
        .held()
        .into_iter()
        .filter(|path| path.ends_with(".sgkterm-part"))
        .collect();
    assert_eq!(parts.len(), 1, "{:?}", setup.held());
    let Some(Node::File(content, _)) = setup.node(&parts[0]) else {
        panic!("{} holds no bytes", parts[0]);
    };
    (parts[0].clone(), content)
}

#[tokio::test]
async fn sends_a_new_file_whole() {
    let content = bytes(3 * 1024 * 1024 + 17);
    let setup = Setup::new(&content, &[], Quirks::default()).await;
    let mut told = Vec::new();

    let sent = setup
        .files
        .upload(setup.upload(), |done, size| {
            told.push((done, size));
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    let size = content.len() as u64;
    assert_eq!(
        sent,
        Uploaded {
            path: DEST.into(),
            bytes: size,
            changed: false,
            modified: Some(WRITTEN)
        }
    );
    assert!(setup.node(DEST) == Some(Node::File(content, 0o644)));
    assert_eq!(setup.held(), [DEST]);
    assert_eq!(told.first(), Some(&(0, size)));
    assert_eq!(told.last(), Some(&(size, size)));
    assert!(told.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    // Under another name, never one already borne, flushed and closed before it
    // takes its own.
    let log = setup.log();
    let part = format!("{DEST}.{size}-");
    let new = (OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE).bits();
    assert!(log[0].starts_with(&format!("open {part}")), "{log:?}");
    assert!(log[0].ends_with(&format!(".sgkterm-part {new}")), "{log:?}");
    assert_eq!(log[1], "sync");
    assert!(log[2].starts_with(&format!("close {part}")), "{log:?}");
    assert!(log[3].starts_with(&format!("rename {part}")), "{log:?}");
    assert_eq!(log.len(), 4);
}

#[tokio::test]
async fn sends_an_empty_file() {
    let setup = Setup::new(b"", &[], Quirks::default()).await;

    assert_eq!(setup.send(Way::New).await.unwrap().bytes, 0);
    assert_eq!(setup.node(DEST), Some(file("", 0o644)));
}

#[tokio::test]
async fn asks_no_flushing_of_a_server_that_knows_none() {
    let quirks = Quirks {
        lacks: vec![SYNCS],
        ..Quirks::default()
    };
    let setup = Setup::new(b"content", &[], quirks).await;

    setup.send(Way::New).await.unwrap();

    assert!(!setup.log().contains(&"sync".to_owned()));
}

#[cfg(unix)]
#[tokio::test]
async fn a_new_file_gets_the_ordinary_rights_of_its_source() {
    for (source, created) in [
        (0o600, 0o600),
        (0o4755, 0o755),
        (0o2770, 0o770),
        (0o400, 0o600),
    ] {
        let setup = Setup::new(b"content", &[], Quirks::default()).await;
        mode(&setup.from, source);

        setup.send(Way::New).await.unwrap();

        assert_eq!(setup.disk.lock().unwrap().created, [created], "{source:o}");
    }
}

fn present(kind: Kind, size: u64, by_rename: bool, in_place: bool) -> UploadError {
    UploadError::Taken(Present {
        kind,
        size: Some(size),
        modified: Some(WRITTEN),
        by_rename,
        in_place,
    })
}

#[tokio::test]
async fn leaves_what_bears_the_name_alone_and_says_how_it_may_be_replaced() {
    let setup = Setup::new(b"new", &[(DEST, file("old", 0o640))], Quirks::default()).await;

    let kept = setup.send(Way::New).await;

    assert_eq!(kept.unwrap_err(), present(Kind::File, 3, true, true));
    assert_eq!(setup.node(DEST), Some(file("old", 0o640)));
    // What was tried to know it leaves nothing.
    assert_eq!(setup.held(), [DEST]);
}

#[tokio::test]
async fn offers_no_way_that_cannot_work() {
    for (quirks, by_rename, in_place) in [
        (
            Quirks {
                lacks: vec![RENAMES],
                ..Quirks::default()
            },
            false,
            true,
        ),
        (
            Quirks {
                closed_folders: true,
                ..Quirks::default()
            },
            false,
            true,
        ),
        (
            Quirks {
                read_only: Some(DEST),
                ..Quirks::default()
            },
            true,
            false,
        ),
    ] {
        let setup = Setup::new(b"new", &[(DEST, file("old", 0o640))], quirks).await;

        let kept = setup.send(Way::New).await;

        let expected = present(Kind::File, 3, by_rename, in_place);
        assert_eq!(kept.unwrap_err(), expected);
        assert_eq!(setup.node(DEST), Some(file("old", 0o640)));
        assert_eq!(setup.held(), [DEST]);
    }
}

#[tokio::test]
async fn renames_over_nothing_without_the_means() {
    let quirks = Quirks {
        lacks: vec![RENAMES],
        ..Quirks::default()
    };
    let setup = Setup::new(b"new", &[(DEST, file("old", 0o640))], quirks).await;

    let kept = setup.send(Way::Rename).await;

    assert_eq!(kept.unwrap_err(), present(Kind::File, 3, false, true));
    assert_eq!(setup.node(DEST), Some(file("old", 0o640)));
    assert_eq!(setup.held(), [DEST]);
}

#[tokio::test]
async fn replaces_neither_a_folder_nor_a_device() {
    for (node, kind, size) in [
        (Node::Folder, Kind::Folder, 4096),
        (Node::Pipe, Kind::Other, 0),
    ] {
        for way in [Way::New, Way::Rename, Way::InPlace] {
            let setup = Setup::new(b"new", &[(DEST, node.clone())], Quirks::default()).await;

            let kept = setup.send(way).await;

            let expected = present(kind, size, false, false);
            assert_eq!(kept.unwrap_err(), expected, "{way:?}");
            assert_eq!(setup.node(DEST), Some(node.clone()));
            assert!(setup.log().is_empty(), "{:?}", setup.log());
        }
    }
}

#[tokio::test]
async fn replaces_at_once_a_file_keeping_its_ordinary_rights() {
    for (old, kept) in [(0o640, 0o640), (0o4755, 0o755), (0o400, 0o400)] {
        let setup = Setup::new(b"new", &[(DEST, file("old", old))], Quirks::default()).await;

        setup.send(Way::Rename).await.unwrap();

        assert_eq!(setup.node(DEST), Some(file("new", kept)), "{old:o}");
        assert_eq!(setup.held(), [DEST]);
        // Read by its owner only until it is whole.
        assert_eq!(setup.disk.lock().unwrap().created, [0o600]);
        let log = setup.log();
        assert!(log.iter().any(|asked| asked.starts_with("replace ")));
        let old = format!("open {DEST} ");
        assert!(!log.iter().any(|asked| asked.starts_with(&old)), "{log:?}");
    }
}

#[tokio::test]
async fn replacing_a_link_at_once_leaves_what_it_leads_to() {
    let nodes = [
        (DEST, Node::Link("/srv/target".into())),
        ("/srv/target", file("old", 0o600)),
    ];
    let setup = Setup::new(b"new", &nodes, Quirks::default()).await;

    setup.send(Way::Rename).await.unwrap();

    assert_eq!(setup.node(DEST), Some(file("new", 0o600)));
    assert_eq!(setup.node("/srv/target"), Some(file("old", 0o600)));
}

#[tokio::test]
async fn keeps_the_file_there_when_its_rights_cannot_be_given() {
    let quirks = Quirks {
        refuses_modes: true,
        ..Quirks::default()
    };
    let setup = Setup::new(b"new", &[(DEST, file("old", 0o640))], quirks).await;

    let sent = setup.send(Way::Rename).await;

    assert_eq!(sent.unwrap_err(), UploadError::Server(FilesError::Denied));
    assert_eq!(setup.node(DEST), Some(file("old", 0o640)));
}

#[tokio::test]
async fn writes_over_a_file_where_it_is() {
    let setup = Setup::new(
        b"new",
        &[(DEST, file("older and longer", 0o4750))],
        Quirks::default(),
    )
    .await;

    let sent = setup.send(Way::InPlace).await.unwrap();

    assert!(!sent.changed);
    assert_eq!(setup.node(DEST), Some(file("new", 0o4750)));
    assert_eq!(setup.held(), [DEST]);
    let log = setup.log();
    assert!(!log.iter().any(|asked| asked.starts_with("re")), "{log:?}");
}

#[tokio::test]
async fn writing_over_follows_a_link_to_a_file() {
    let nodes = [
        (DEST, Node::Link("/srv/target".into())),
        ("/srv/target", file("old", 0o600)),
    ];
    let setup = Setup::new(b"new", &nodes, Quirks::default()).await;

    setup.send(Way::InPlace).await.unwrap();

    assert_eq!(setup.node(DEST), Some(Node::Link("/srv/target".into())));
    assert_eq!(setup.node("/srv/target"), Some(file("new", 0o600)));
}

#[tokio::test]
async fn writes_over_no_link_leading_elsewhere_than_to_a_file() {
    for target in ["/srv/nowhere", "/srv"] {
        let setup = Setup::new(
            b"new",
            &[(DEST, Node::Link(target.into()))],
            Quirks::default(),
        )
        .await;

        let kept = setup.send(Way::InPlace).await;

        assert_eq!(kept.unwrap_err(), present(Kind::Link, 7, true, false));
        assert_eq!(setup.held(), [DEST]);
    }
}

#[tokio::test]
async fn sends_as_new_where_the_file_to_replace_is_gone() {
    for way in [Way::Rename, Way::InPlace] {
        let setup = Setup::new(b"new", &[], Quirks::default()).await;

        setup.send(way).await.unwrap();

        assert_eq!(setup.node(DEST), Some(file("new", 0o644)), "{way:?}");
        assert_eq!(setup.held(), [DEST]);
    }
}

#[tokio::test]
async fn says_that_a_file_written_over_is_not_whole() {
    let quirks = Quirks {
        full_at: Some(64 * 1024),
        ..Quirks::default()
    };
    let content = bytes(256 * 1024);
    let setup = Setup::new(&content, &[(DEST, file("old", 0o640))], quirks).await;

    let sent = setup.send(Way::InPlace).await;

    let UploadError::Incomplete(why) = sent.unwrap_err() else {
        panic!("not said incomplete");
    };
    assert!(
        matches!(*why, UploadError::Server(FilesError::Refused(_))),
        "{why:?}"
    );
    assert!(setup.node(DEST) == Some(Node::File(bytes(64 * 1024), 0o640)));
}

#[tokio::test]
async fn touches_no_file_it_may_not_write() {
    let quirks = Quirks {
        read_only: Some(DEST),
        ..Quirks::default()
    };
    let setup = Setup::new(b"new", &[(DEST, file("old", 0o440))], quirks).await;

    let sent = setup.send(Way::InPlace).await;

    assert_eq!(sent.unwrap_err(), UploadError::Server(FilesError::Denied));
    assert_eq!(setup.node(DEST), Some(file("old", 0o440)));
}

#[tokio::test]
async fn a_sending_cut_keeps_the_start_of_the_file_under_another_name() {
    for (way, there) in [(Way::New, None), (Way::Rename, Some(file("old", 0o640)))] {
        let quirks = Quirks {
            full_at: Some(64 * 1024),
            ..Quirks::default()
        };
        let nodes: Vec<_> = there.iter().map(|node| (DEST, node.clone())).collect();
        let setup = Setup::new(&bytes(256 * 1024), &nodes, quirks).await;

        let sent = setup.send(way).await;

        assert!(
            matches!(sent, Err(UploadError::Server(FilesError::Refused(_)))),
            "{sent:?}"
        );
        assert_eq!(setup.node(DEST), there);
        let (name, content) = part(&setup);
        assert!(name.starts_with(PART), "{name}");
        assert!(content == bytes(64 * 1024), "{} bytes", content.len());
    }
}

#[tokio::test]
async fn leaves_no_hole_in_what_it_keeps() {
    let quirks = Quirks {
        hole_at: Some(32 * 1024),
        ..Quirks::default()
    };
    let setup = Setup::new(&bytes(256 * 1024), &[], quirks).await;

    setup.send(Way::New).await.unwrap_err();

    let (_, content) = part(&setup);
    assert!(content == bytes(32 * 1024), "{} bytes", content.len());
}

#[tokio::test]
async fn stops_when_told_to() {
    let setup = Setup::new(&bytes(256 * 1024), &[], Quirks::default()).await;

    let sent = setup
        .files
        .upload(setup.upload(), |done, _| {
            if done == 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .await;

    assert_eq!(sent.unwrap_err(), UploadError::Stopped);
    let (_, content) = part(&setup);
    assert!(content == bytes(32 * 1024), "{} bytes", content.len());
    assert!(setup.log().last().unwrap().starts_with("close "));
}

#[tokio::test]
async fn stopped_before_anything_leaves_the_server_as_it_was() {
    for way in [Way::New, Way::Rename, Way::InPlace] {
        let there = (DEST, file("old", 0o640));
        let nodes: &[_] = if way == Way::New { &[] } else { &[there] };
        let setup = Setup::new(b"new", nodes, Quirks::default()).await;
        let upload = Upload {
            way,
            ..setup.upload()
        };

        let sent = setup
            .files
            .upload(upload, |_, _| ControlFlow::Break(()))
            .await;

        assert_eq!(sent.unwrap_err(), UploadError::Stopped, "{way:?}");
        assert!(setup.log().is_empty(), "{:?}", setup.log());
        assert_eq!(setup.held().len(), nodes.len());
    }
}

#[tokio::test]
async fn starts_over_a_part_only_when_chosen() {
    let setup = Setup::new(&bytes(256 * 1024), &[], Quirks::default()).await;
    // What an interrupted sending of this very file would be called.
    let _ = setup
        .files
        .upload(setup.upload(), |done, _| {
            if done == 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .await;
    let (name, before) = part(&setup);

    let kept = setup.send(Way::New).await;
    assert_eq!(kept.unwrap_err(), UploadError::Partial);
    assert_eq!(part(&setup), (name, before));

    let restart = Upload {
        restart: true,
        ..setup.upload()
    };
    setup.files.upload(restart, go_on).await.unwrap();
    assert_eq!(setup.held(), [DEST]);
    assert!(setup.node(DEST) == Some(Node::File(bytes(256 * 1024), 0o644)));
}

#[tokio::test]
async fn writes_under_no_name_leading_elsewhere() {
    let setup = Setup::new(b"new", &[], Quirks::default()).await;

    for (folder, name) in [
        (&b"/srv"[..], &b""[..]),
        (b"/srv", b"."),
        (b"/srv", b".."),
        (b"/srv", b"../report"),
        (b"/srv", b"a/report"),
        (b"/srv", b"nul\0byte"),
        (b"srv", b"report"),
        (b"", b"report"),
        (b"/sr\0v", b"report"),
    ] {
        let upload = Upload {
            folder,
            name,
            ..setup.upload()
        };
        let sent = setup.files.upload(upload, go_on).await;
        assert_eq!(sent.unwrap_err(), UploadError::Name, "{folder:?} {name:?}");
    }

    assert!(setup.log().is_empty());
}

#[tokio::test]
async fn puts_a_file_at_the_root() {
    let setup = Setup::new(b"new", &[], Quirks::default()).await;
    let upload = Upload {
        folder: b"/",
        ..setup.upload()
    };

    let sent = setup.files.upload(upload, go_on).await.unwrap();

    assert_eq!(sent.path, b"/report");
}

#[tokio::test]
async fn sends_only_a_file_of_this_disk() {
    let setup = Setup::new(b"new", &[], Quirks::default()).await;
    let missing = setup.local.path().join("missing");

    for (from, local) in [
        (setup.local.path(), false),
        (Path::new("/dev/null"), false),
        (&missing, true),
    ] {
        let upload = Upload {
            from,
            ..setup.upload()
        };
        let sent = setup.files.upload(upload, go_on).await.unwrap_err();
        if local {
            assert!(matches!(sent, UploadError::Local(_)), "{sent:?}");
        } else {
            assert_eq!(sent, UploadError::NotAFile, "{from:?}");
        }
    }

    assert!(setup.log().is_empty());
}

/// Writes more at the end of the source, once.
fn grow(from: &Path) {
    let mut source = fs::OpenOptions::new().append(true).open(from).unwrap();
    source.write_all(b"more").unwrap();
}

#[tokio::test]
async fn puts_nothing_in_place_of_a_source_written_meanwhile() {
    for (way, there) in [(Way::New, None), (Way::Rename, Some(file("old", 0o640)))] {
        let nodes: Vec<_> = there.iter().map(|node| (DEST, node.clone())).collect();
        let setup = Setup::new(b"content", &nodes, Quirks::default()).await;
        let upload = Upload {
            way,
            ..setup.upload()
        };
        let mut grown = false;

        let sent = setup
            .files
            .upload(upload, |done, size| {
                if done == size && !std::mem::replace(&mut grown, true) {
                    grow(&setup.from);
                }
                ControlFlow::Continue(())
            })
            .await;

        assert_eq!(sent.unwrap_err(), UploadError::Changed, "{way:?}");
        assert_eq!(setup.node(DEST), there);
        assert_eq!(setup.held().len(), nodes.len());
    }
}

#[tokio::test]
async fn says_that_the_source_of_a_file_written_over_was_written_meanwhile() {
    let setup = Setup::new(b"content", &[(DEST, file("old", 0o640))], Quirks::default()).await;
    let upload = Upload {
        way: Way::InPlace,
        ..setup.upload()
    };
    let mut grown = false;

    let sent = setup
        .files
        .upload(upload, |done, size| {
            if done == size && !std::mem::replace(&mut grown, true) {
                grow(&setup.from);
            }
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    assert!(sent.changed);
    assert_eq!(setup.node(DEST), Some(file("content", 0o640)));
}

#[tokio::test]
async fn keeps_nothing_of_a_source_ending_early() {
    let setup = Setup::new(&bytes(256 * 1024), &[], Quirks::default()).await;
    let mut calls = 0;

    let sent = setup
        .files
        .upload(setup.upload(), |_, _| {
            // Once the sending has begun, before the source is read.
            calls += 1;
            if calls == 2 {
                fs::write(&setup.from, bytes(1000)).unwrap();
            }
            ControlFlow::Continue(())
        })
        .await;

    assert_eq!(sent.unwrap_err(), UploadError::Shorter);
    assert!(setup.held().is_empty(), "{:?}", setup.held());
}

#[tokio::test]
async fn puts_nothing_in_place_that_the_server_does_not_hold_whole() {
    for quirks in [
        Quirks {
            short_count: true,
            ..Quirks::default()
        },
        Quirks {
            refuses_closing: true,
            ..Quirks::default()
        },
    ] {
        let setup = Setup::new(b"new", &[(DEST, file("old", 0o640))], quirks).await;

        let sent = setup.send(Way::Rename).await;

        assert!(matches!(sent, Err(UploadError::Server(_))), "{sent:?}");
        assert_eq!(setup.node(DEST), Some(file("old", 0o640)));
    }
}

#[tokio::test]
async fn does_not_overwrite_what_appeared_meanwhile() {
    let quirks = Quirks {
        appears: Some(DEST),
        ..Quirks::default()
    };
    let setup = Setup::new(b"mine", &[], quirks).await;

    let sent = setup.send(Way::New).await;

    assert!(matches!(sent, Err(UploadError::Taken(_))), "{sent:?}");
    assert_eq!(setup.node(DEST), Some(file("another's", 0o644)));
    assert_eq!(part(&setup).1, b"mine");
}

#[tokio::test]
async fn gives_up_sending_to_a_server_that_goes_silent() {
    let quirks = Quirks {
        silent: true,
        ..Quirks::default()
    };
    let bounds = Bounds {
        within: Duration::from_millis(300),
        ..Bounds::default()
    };
    let setup = Setup::within(b"content", &[], quirks, bounds).await;

    let sent = setup.send(Way::New).await;

    assert_eq!(sent.unwrap_err(), UploadError::Server(FilesError::Lost));
}

#[tokio::test(start_paused = true)]
async fn waits_for_a_slow_server_to_take_a_file() {
    let quirks = Quirks {
        late: Some(Duration::from_secs(20)),
        ..Quirks::default()
    };
    let setup = Setup::new(b"content", &[], quirks).await;

    assert_eq!(setup.send(Way::New).await.unwrap().bytes, 7);
}

#[tokio::test]
async fn sends_a_file_whose_name_leaves_no_room_for_the_part() {
    for name in ["x".repeat(255), "é".repeat(127)] {
        let quirks = Quirks {
            full_at: Some(64 * 1024),
            ..Quirks::default()
        };
        let setup = Setup::new(&bytes(256 * 1024), &[], quirks).await;
        let upload = Upload {
            name: name.as_bytes(),
            ..setup.upload()
        };

        setup.files.upload(upload, go_on).await.unwrap_err();

        let (path, _) = part(&setup);
        let part = path.strip_prefix("/srv/").unwrap();
        assert!(part.len() <= 255, "{}", part.len());
        assert!(part.ends_with(".sgkterm-part"));
        assert!(!part.contains('\u{fffd}'));
    }
}

/// A sending stopped after the server held a few bytes: what it leaves.
async fn interrupted(content: &[u8], quirks: Quirks) -> Setup {
    let setup = Setup::new(content, &[], quirks).await;
    let _ = setup
        .files
        .upload(setup.upload(), |done, _| {
            if done == 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .await;
    setup
}

fn resumed(setup: &Setup) -> Upload<'_> {
    Upload {
        resume: true,
        ..setup.upload()
    }
}

/// The opening of the part in the last of the log, which says how it was.
fn last_opening(setup: &Setup) -> String {
    let log = setup.log();
    let opening = log
        .iter()
        .rev()
        .find(|line| line.starts_with("open ") && line.contains(".sgkterm-part"))
        .unwrap();
    opening.rsplit(' ').next().unwrap().to_owned()
}

#[tokio::test]
async fn goes_on_with_a_part_when_chosen() {
    let content = bytes(3 * 1024 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (name, held_before) = part(&setup);
    assert!(!held_before.is_empty() && held_before.len() < content.len());
    // What came is the start of the file.
    assert!(held_before == content[..held_before.len()]);

    let sent = setup.files.upload(resumed(&setup), go_on).await.unwrap();

    assert_eq!(sent.bytes, content.len() as u64);
    assert_eq!(setup.held(), [DEST]);
    assert!(
        setup.node(DEST) == Some(Node::File(content.clone(), 0o644)),
        "{name}"
    );
    // The part was opened to be written to, not created: WRITE alone.
    assert_eq!(last_opening(&setup), OpenFlags::WRITE.bits().to_string());
}

#[tokio::test]
async fn says_how_far_a_resumed_sending_is_from_where_it_goes_on() {
    let content = bytes(3 * 1024 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (_, held_before) = part(&setup);
    let mut told = Vec::new();

    setup
        .files
        .upload(resumed(&setup), |done, size| {
            told.push((done, size));
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    let size = content.len() as u64;
    assert_eq!(told[0], (0, size));
    assert_eq!(told[1], (held_before.len() as u64, size));
    assert_eq!(told.last(), Some(&(size, size)));
}

#[tokio::test]
async fn a_part_of_the_server_whose_end_is_not_that_of_the_file_is_not_gone_on_with() {
    let content = bytes(3 * 1024 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (name, mut tampered) = part(&setup);
    let last = tampered.len() - 10;
    tampered[last] ^= 0xff;
    setup.set(&name, Node::File(tampered.clone(), 0o644));

    let sent = setup.files.upload(resumed(&setup), go_on).await;

    assert_eq!(sent.unwrap_err(), UploadError::Mismatch);
    assert_eq!(part(&setup), (name, tampered));
}

#[tokio::test]
async fn a_part_of_the_server_longer_than_the_file_is_not_gone_on_with() {
    let content = bytes(256 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (name, _) = part(&setup);
    setup.set(&name, Node::File(bytes(300 * 1024), 0o644));

    let sent = setup.files.upload(resumed(&setup), go_on).await;

    assert_eq!(sent.unwrap_err(), UploadError::Mismatch);
}

#[tokio::test]
async fn a_part_of_the_server_that_is_a_link_is_not_gone_on_with() {
    let content = bytes(256 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (name, _) = part(&setup);
    setup.set(&name, Node::Link(b"/etc/passwd".to_vec()));

    let sent = setup.files.upload(resumed(&setup), go_on).await;

    assert_eq!(sent.unwrap_err(), UploadError::Mismatch);
}

#[tokio::test]
async fn a_part_of_the_server_already_whole_is_put_in_place() {
    let content = bytes(256 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let (name, _) = part(&setup);
    setup.set(&name, Node::File(content.clone(), 0o644));

    setup.files.upload(resumed(&setup), go_on).await.unwrap();

    assert_eq!(setup.held(), [DEST]);
    assert!(setup.node(DEST) == Some(Node::File(content, 0o644)));
}

#[tokio::test]
async fn going_on_without_a_part_is_a_plain_sending() {
    let content = bytes(256 * 1024);
    let setup = Setup::new(&content, &[], Quirks::default()).await;

    setup.files.upload(resumed(&setup), go_on).await.unwrap();

    assert_eq!(setup.held(), [DEST]);
    assert!(setup.node(DEST) == Some(Node::File(content, 0o644)));
}

#[tokio::test]
async fn starting_over_wins_over_going_on_for_a_sending() {
    let content = bytes(3 * 1024 * 1024);
    let setup = interrupted(&content, Quirks::default()).await;
    let both = Upload {
        restart: true,
        ..resumed(&setup)
    };

    setup.files.upload(both, go_on).await.unwrap();

    assert!(setup.node(DEST) == Some(Node::File(content, 0o644)));
    // Created anew: with exclusivity.
    let new = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
    assert_eq!(last_opening(&setup), new.bits().to_string());
}

// Copying inside the server.

const COPY: &str = "/srv/copy";

fn copying(setup: &Setup) -> Copy<'_> {
    let _ = setup;
    Copy {
        from: b"/srv/source",
        folder: b"/srv",
        name: b"copy",
        way: Way::New,
        restart: false,
    }
}

/// A server holding a file `/srv/source`, which may be copied.
async fn holding(content: &[u8], extra: &[(&str, Node)], quirks: Quirks) -> Setup {
    let mut nodes = vec![("/srv/source", Node::File(content.to_vec(), 0o640))];
    nodes.extend(extra.iter().cloned());
    Setup::new(b"", &nodes, quirks).await
}

fn used_copy_data(setup: &Setup) -> bool {
    setup.log().iter().any(|line| line == "copy-data")
}

#[tokio::test]
async fn copies_a_file_of_the_server_into_a_folder_of_the_server() {
    let content = bytes(3 * 1024 * 1024 + 5);
    for (lacks, uses_copy_data) in [(vec![], true), (vec![COPIES], false)] {
        let quirks = Quirks {
            lacks,
            ..Quirks::default()
        };
        let setup = holding(&content, &[], quirks).await;

        let copied = setup.files.copy(copying(&setup), go_on).await.unwrap();

        assert_eq!(copied.path, COPY.as_bytes());
        assert_eq!(copied.bytes, content.len() as u64);
        assert!(setup.node(COPY) == Some(Node::File(content.clone(), 0o640)));
        // The source is as it was, and no part is left.
        assert!(setup.node("/srv/source") == Some(Node::File(content.clone(), 0o640)));
        assert_eq!(setup.held(), [COPY, "/srv/source"]);
        // Where the server can copy, the bytes do not come here.
        assert_eq!(used_copy_data(&setup), uses_copy_data, "{:?}", setup.log());
    }
}

#[tokio::test]
async fn tells_how_far_a_copy_is() {
    let content = bytes(3 * 1024 * 1024);
    let setup = holding(
        &content,
        &[],
        Quirks {
            lacks: vec![COPIES],
            ..Quirks::default()
        },
    )
    .await;
    let mut told = Vec::new();

    setup
        .files
        .copy(copying(&setup), |done, size| {
            told.push((done, size));
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    let size = content.len() as u64;
    assert_eq!(told.first(), Some(&(0, size)));
    assert_eq!(told.last(), Some(&(size, size)));
    assert!(told.windows(2).all(|pair| pair[0].0 <= pair[1].0));
}

#[tokio::test]
async fn a_new_copy_takes_the_ordinary_rights_of_the_original_and_owner_write() {
    let setup = holding(b"data", &[], Quirks::default()).await;
    setup.set("/srv/source", Node::File(b"data".to_vec(), 0o4440));

    setup.files.copy(copying(&setup), go_on).await.unwrap();

    // Read only for the owner becomes writable by it; no special bit is kept.
    let Some(Node::File(_, mode)) = setup.node(COPY) else {
        panic!("no copy");
    };
    assert_eq!(mode, 0o640);
}

#[tokio::test]
async fn a_name_borne_is_asked_about_and_replaced_only_once_chosen() {
    let setup = holding(
        b"new content",
        &[(COPY, file("old", 0o600))],
        Quirks::default(),
    )
    .await;

    let kept = setup.files.copy(copying(&setup), go_on).await;
    let Err(UploadError::Taken(present)) = kept else {
        panic!("{kept:?}");
    };
    assert!(present.by_rename);
    assert!(setup.node(COPY) == Some(file("old", 0o600)));

    let replacing = Copy {
        way: Way::Rename,
        ..copying(&setup)
    };
    setup.files.copy(replacing, go_on).await.unwrap();
    assert!(setup.node(COPY) == Some(Node::File(b"new content".to_vec(), 0o600)));
    assert_eq!(setup.held(), [COPY, "/srv/source"]);
}

#[tokio::test]
async fn a_copy_is_never_written_over_a_file_in_place() {
    let setup = holding(b"new", &[(COPY, file("old", 0o600))], Quirks::default()).await;
    let in_place = Copy {
        way: Way::InPlace,
        ..copying(&setup)
    };

    let copied = setup.files.copy(in_place, go_on).await;

    assert!(matches!(copied, Err(UploadError::Taken(_))), "{copied:?}");
    assert!(setup.node(COPY) == Some(file("old", 0o600)));
}

#[tokio::test]
async fn copying_into_the_folder_of_the_original_under_its_own_name_is_a_name_borne() {
    let setup = holding(b"x", &[], Quirks::default()).await;
    let itself = Copy {
        name: b"source",
        ..copying(&setup)
    };

    let copied = setup.files.copy(itself, go_on).await;

    assert!(matches!(copied, Err(UploadError::Taken(_))), "{copied:?}");
    assert!(setup.node("/srv/source") == Some(file("x", 0o640)));
}

#[tokio::test]
async fn only_a_file_is_copied() {
    let setup = holding(
        b"x",
        &[("/srv/dir", Node::Folder), ("/srv/pipe", Node::Pipe)],
        Quirks::default(),
    )
    .await;

    for from in [&b"/srv/dir"[..], b"/srv/pipe"] {
        let copy = Copy {
            from,
            ..copying(&setup)
        };
        assert_eq!(
            setup.files.copy(copy, go_on).await.unwrap_err(),
            UploadError::NotAFile
        );
    }
    let missing = Copy {
        from: b"/srv/gone",
        ..copying(&setup)
    };
    assert_eq!(
        setup.files.copy(missing, go_on).await.unwrap_err(),
        UploadError::Server(FilesError::Missing)
    );
    assert_eq!(setup.held().len(), 3);
}

#[tokio::test]
async fn copies_under_no_name_leading_elsewhere() {
    let setup = holding(b"x", &[], Quirks::default()).await;
    for (from, folder, name) in [
        (&b"/srv/source"[..], &b"/srv"[..], &b""[..]),
        (b"/srv/source", b"/srv", b".."),
        (b"/srv/source", b"/srv", b"a/b"),
        (b"/srv/source", b"/srv", b"a\0b"),
        (b"/srv/source", b"srv", b"copy"),
        (b"source", b"/srv", b"copy"),
    ] {
        let copy = Copy {
            from,
            folder,
            name,
            ..copying(&setup)
        };
        assert_eq!(
            setup.files.copy(copy, go_on).await.unwrap_err(),
            UploadError::Name,
            "{name:?}"
        );
    }
    assert_eq!(setup.held(), ["/srv/source"]);
}

#[tokio::test]
async fn a_copy_stopped_leaves_nothing_behind() {
    let content = bytes(3 * 1024 * 1024);
    let quirks = Quirks {
        lacks: vec![COPIES],
        ..Quirks::default()
    };
    let setup = holding(&content, &[], quirks).await;

    // At once.
    let sent = setup
        .files
        .copy(copying(&setup), |_, _| ControlFlow::Break(()))
        .await;
    assert_eq!(sent.unwrap_err(), UploadError::Stopped);
    assert_eq!(setup.held(), ["/srv/source"]);

    // On the way.
    let sent = setup
        .files
        .copy(copying(&setup), |done, _| {
            if done == 0 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .await;
    assert_eq!(sent.unwrap_err(), UploadError::Stopped);
    assert_eq!(setup.held(), ["/srv/source"]);
}

#[tokio::test]
async fn a_source_that_ends_before_its_size_is_not_copied() {
    let quirks = Quirks {
        lacks: vec![COPIES],
        short_count: false,
        ..Quirks::default()
    };
    let setup = holding(&bytes(256 * 1024), &[], quirks).await;
    // The server says a larger file than it holds.
    setup.say_size("/srv/source", 300 * 1024);

    let copied = setup.files.copy(copying(&setup), go_on).await;

    assert!(copied.is_err(), "{copied:?}");
    assert_eq!(setup.held(), ["/srv/source"]);
}

#[tokio::test]
async fn a_part_left_by_an_earlier_copy_is_dropped_only_once_chosen() {
    let content = bytes(256 * 1024);
    let setup = holding(&content, &[], Quirks::default()).await;
    // What a copy cut short by a crash would have left.
    let part = "/srv/copy.262144-1700000000.sgkterm-part";
    setup.set(part, file("what came before", 0o640));

    let kept = setup.files.copy(copying(&setup), go_on).await;
    assert_eq!(kept.unwrap_err(), UploadError::Partial);
    assert!(setup.node(part) == Some(file("what came before", 0o640)));

    let restart = Copy {
        restart: true,
        ..copying(&setup)
    };
    setup.files.copy(restart, go_on).await.unwrap();
    assert_eq!(setup.held(), [COPY, "/srv/source"]);
    assert!(setup.node(COPY) == Some(Node::File(content, 0o640)));
}

#[tokio::test]
async fn a_folder_that_does_not_let_a_file_be_made_says_so() {
    let quirks = Quirks {
        closed_folders: true,
        ..Quirks::default()
    };
    let setup = holding(b"x", &[], quirks).await;

    let copied = setup.files.copy(copying(&setup), go_on).await;

    assert_eq!(copied.unwrap_err(), UploadError::Server(FilesError::Denied));
    assert_eq!(setup.held(), ["/srv/source"]);
}

// Writing back a file that was opened for editing.

fn expected(size: u64, modified: u32) -> Option<Expect> {
    Some(Expect {
        size: Some(size),
        modified: Some(modified),
    })
}

#[tokio::test]
async fn writes_over_a_file_that_is_as_it_was_when_it_was_opened() {
    let setup = Setup::new(
        b"new text",
        &[(DEST, file("old text", 0o644))],
        Quirks::default(),
    )
    .await;
    let back = Upload {
        way: Way::InPlace,
        expect: expected(8, WRITTEN),
        ..setup.upload()
    };

    let sent = setup.files.upload(back, go_on).await.unwrap();

    assert!(setup.node(DEST) == Some(Node::File(b"new text".to_vec(), 0o644)));
    // What the server holds now, to compare with at the next saving.
    assert_eq!(sent.modified, Some(WRITTEN));
}

#[tokio::test]
async fn refuses_a_file_that_changed_on_the_server_since_it_was_opened() {
    for (size, modified) in [(5, WRITTEN), (8, WRITTEN + 60)] {
        let setup = Setup::new(
            b"new text",
            &[(DEST, file("old text", 0o644))],
            Quirks::default(),
        )
        .await;
        for way in [Way::InPlace, Way::Rename] {
            let back = Upload {
                way,
                expect: expected(size, modified),
                ..setup.upload()
            };

            let sent = setup.files.upload(back, go_on).await;

            let Err(UploadError::Stale(there)) = sent else {
                panic!("{sent:?}");
            };
            // It is said what is there, with the ways of replacing it.
            assert!(there.in_place && there.by_rename);
            assert!(setup.node(DEST) == Some(file("old text", 0o644)));
            assert_eq!(setup.held(), [DEST]);
        }
    }
}

#[tokio::test]
async fn a_file_taken_off_the_server_meanwhile_is_made_again_from_the_edit() {
    let setup = Setup::new(b"my edit", &[], Quirks::default()).await;
    let back = Upload {
        expect: expected(8, WRITTEN),
        ..setup.upload()
    };

    setup.files.upload(back, go_on).await.unwrap();

    assert!(setup.node(DEST) == Some(Node::File(b"my edit".to_vec(), 0o644)));
}

#[tokio::test]
async fn a_new_file_says_the_date_the_server_gives_it() {
    let setup = Setup::new(b"x", &[], Quirks::default()).await;
    let sent = setup.send(Way::New).await.unwrap();
    assert_eq!(sent.modified, Some(WRITTEN));
}
