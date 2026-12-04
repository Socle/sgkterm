// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Walking the folders of a server, and of this disk, before copying them, and
//! making the folders a copy needs.

use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    fs, io,
    ops::ControlFlow,
    path::Path,
    sync::{Arc, Mutex},
};

use russh_sftp::{
    protocol::{
        Attrs, File, FileAttributes, Handle, Name, SftpHandle, SftpString, Status, StatusCode,
    },
    server,
};
use sgkterm_core::sftp::{
    Bounds, Files, FilesError, FolderError, RemoveError, Tree, TreeBounds, TreeFile,
    make_disk_folder, walk_disk,
};
use tempfile::TempDir;

#[derive(Clone, Debug)]
enum Node {
    File(u64),
    Folder,
    Link,
    Pipe,
}

impl Node {
    fn attributes(&self) -> FileAttributes {
        let (size, mode) = match self {
            Self::File(size) => (*size, 0o100_644),
            Self::Folder => (4096, 0o040_755),
            Self::Link => (7, 0o120_777),
            Self::Pipe => (0, 0o010_644),
        };
        FileAttributes {
            size: Some(size),
            permissions: Some(mode),
            ..FileAttributes::empty()
        }
    }
}

#[derive(Default)]
struct Disk {
    nodes: BTreeMap<Vec<u8>, Node>,
    /// Folders that may not be opened.
    closed: Vec<Vec<u8>>,
    /// What the folder asked for was read, by handle.
    read: HashMap<Vec<u8>, bool>,
    /// A folder created behind the back of its creator.
    appears: Option<Vec<u8>>,
    /// The server stops answering after that many listings.
    lists_left: Option<usize>,
    /// Paths that may not be removed.
    locked: Vec<Vec<u8>>,
}

struct Fake(Arc<Mutex<Disk>>);

fn done(id: u32) -> Result<Status, StatusCode> {
    Ok(Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    })
}

impl server::Handler for Fake {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let disk = self.0.lock().unwrap();
        let node = disk
            .nodes
            .get(&path.into_bytes())
            .ok_or(StatusCode::NoSuchFile)?;
        Ok(Attrs {
            id,
            attrs: node.attributes(),
        })
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, StatusCode> {
        let path = path.into_bytes();
        let mut disk = self.0.lock().unwrap();
        if disk.closed.contains(&path) {
            return Err(StatusCode::PermissionDenied);
        }
        if let Some(left) = &mut disk.lists_left {
            if *left == 0 {
                return Err(StatusCode::ConnectionLost);
            }
            *left -= 1;
        }
        disk.read.insert(path.clone(), false);
        Ok(Handle {
            id,
            handle: SftpHandle::from(path),
        })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, StatusCode> {
        let folder = handle.as_ref().to_vec();
        let mut disk = self.0.lock().unwrap();
        if std::mem::replace(disk.read.get_mut(&folder).unwrap(), true) {
            return Err(StatusCode::Eof);
        }
        let mut prefix = folder.clone();
        if !prefix.ends_with(b"/") {
            prefix.push(b'/');
        }
        let files = disk
            .nodes
            .iter()
            .filter_map(|(path, node)| {
                let name = path.strip_prefix(&prefix[..])?;
                (!name.is_empty() && !name.contains(&b'/')).then(|| File {
                    filename: SftpString::from(name),
                    longname: String::new(),
                    attrs: node.attributes(),
                })
            })
            .collect();
        Ok(Name { id, files })
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: SftpString,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        let path = path.into_bytes();
        let mut disk = self.0.lock().unwrap();
        let parent = &path[..path.iter().rposition(|&b| b == b'/').unwrap()];
        let parent = if parent.is_empty() { b"/" } else { parent };
        if !matches!(disk.nodes.get(parent), Some(Node::Folder)) {
            return Err(StatusCode::NoSuchFile);
        }
        if disk.closed.contains(&parent.to_vec()) {
            return Err(StatusCode::PermissionDenied);
        }
        if disk.appears.as_ref() == Some(&path) {
            // Made by another between the question and the making.
            disk.nodes.insert(path, Node::Folder);
            return Err(StatusCode::Failure);
        }
        if disk.nodes.contains_key(&path) {
            return Err(StatusCode::Failure);
        }
        disk.nodes.insert(path, Node::Folder);
        done(id)
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Result<Status, StatusCode> {
        let path = filename.into_bytes();
        let mut disk = self.0.lock().unwrap();
        if disk.locked.contains(&path) {
            return Err(StatusCode::PermissionDenied);
        }
        match disk.nodes.get(&path) {
            None => Err(StatusCode::NoSuchFile),
            // A folder is not removed as a file.
            Some(Node::Folder) => Err(StatusCode::Failure),
            Some(_) => {
                disk.nodes.remove(&path);
                done(id)
            }
        }
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        let path = path.into_bytes();
        let mut disk = self.0.lock().unwrap();
        if disk.locked.contains(&path) {
            return Err(StatusCode::PermissionDenied);
        }
        let inside = [&path[..], b"/"].concat();
        match disk.nodes.get(&path) {
            None => Err(StatusCode::NoSuchFile),
            Some(Node::Folder) if disk.nodes.keys().any(|key| key.starts_with(&inside)) => {
                Err(StatusCode::Failure)
            }
            Some(Node::Folder) => {
                disk.nodes.remove(&path);
                done(id)
            }
            Some(_) => Err(StatusCode::Failure),
        }
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: SftpString,
        newpath: SftpString,
    ) -> Result<Status, StatusCode> {
        let (old, new) = (oldpath.into_bytes(), newpath.into_bytes());
        let mut disk = self.0.lock().unwrap();
        if disk.locked.contains(&old) {
            return Err(StatusCode::PermissionDenied);
        }
        if disk.nodes.contains_key(&new) {
            return Err(StatusCode::Failure);
        }
        let node = disk.nodes.remove(&old).ok_or(StatusCode::NoSuchFile)?;
        disk.nodes.insert(new.clone(), node);
        // What a folder holds goes with it.
        let inside = [&old[..], b"/"].concat();
        let moved: Vec<_> = disk
            .nodes
            .keys()
            .filter(|key| key.starts_with(&inside))
            .cloned()
            .collect();
        for key in moved {
            let node = disk.nodes.remove(&key).unwrap();
            disk.nodes
                .insert([&new[..], b"/", &key[inside.len()..]].concat(), node);
        }
        done(id)
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        done(id)
    }
}

struct Setup {
    files: Files,
    disk: Arc<Mutex<Disk>>,
}

impl Setup {
    async fn new(nodes: &[(&str, Node)]) -> Self {
        let mut disk = Disk::default();
        disk.nodes.insert(b"/srv".to_vec(), Node::Folder);
        for (path, node) in nodes {
            disk.nodes.insert(path.as_bytes().to_vec(), node.clone());
        }
        let disk = Arc::new(Mutex::new(disk));
        let (near, far) = tokio::io::duplex(64 * 1024);
        server::run(far, Fake(Arc::clone(&disk))).await;
        let files = Files::open(near, Bounds::default()).await.unwrap();
        Self { files, disk }
    }

    async fn walk(&self, bounds: TreeBounds) -> Result<Tree, FilesError> {
        self.files
            .walk(b"/srv", bounds, |_| ControlFlow::Continue(()))
            .await
    }
}

fn file(path: &str, size: u64) -> TreeFile {
    TreeFile {
        path: path.into(),
        size,
    }
}

fn names(tree: &Tree) -> (Vec<String>, Vec<String>) {
    let text = |path: &[u8]| String::from_utf8_lossy(path).into_owned();
    (
        tree.folders.iter().map(|path| text(path)).collect(),
        tree.files.iter().map(|file| text(&file.path)).collect(),
    )
}

#[tokio::test]
async fn walks_the_folders_below_a_folder_parents_first() {
    let setup = Setup::new(&[
        ("/srv/a", Node::Folder),
        ("/srv/a/b", Node::Folder),
        ("/srv/a/b/deep.txt", Node::File(5)),
        ("/srv/a/mid.txt", Node::File(10)),
        ("/srv/top.txt", Node::File(100)),
        ("/srv/z", Node::Folder),
    ])
    .await;
    let tree = setup.walk(TreeBounds::default()).await.unwrap();
    let (folders, files) = names(&tree);
    assert_eq!(folders, ["a", "z", "a/b"]);
    let mut files = files;
    files.sort();
    assert_eq!(files, ["a/b/deep.txt", "a/mid.txt", "top.txt"]);
    assert_eq!(tree.bytes, 115);
    assert_eq!((tree.left_out, tree.cut), (0, false));
    assert!(tree.files.contains(&file("a/mid.txt", 10)));
}

#[tokio::test]
async fn an_empty_folder_is_a_tree_of_nothing() {
    let setup = Setup::new(&[]).await;
    let tree = setup.walk(TreeBounds::default()).await.unwrap();
    assert_eq!(tree, Tree::default());
}

#[tokio::test]
async fn leaves_out_links_devices_and_names_this_disk_cannot_keep() {
    let setup = Setup::new(&[
        ("/srv/ok.txt", Node::File(1)),
        ("/srv/link", Node::Link),
        ("/srv/pipe", Node::Pipe),
        ("/srv/bad\u{202e}name", Node::File(2)),
        ("/srv/ctl\u{1}", Node::File(2)),
        ("/srv/dir", Node::Folder),
        ("/srv/dir/link", Node::Link),
        ("/srv/dir/inner.txt", Node::File(3)),
    ])
    .await;
    let tree = setup.walk(TreeBounds::default()).await.unwrap();
    let (folders, mut files) = names(&tree);
    files.sort();
    assert_eq!(folders, ["dir"]);
    assert_eq!(files, ["dir/inner.txt", "ok.txt"]);
    // A link is never followed, whatever it leads to.
    assert_eq!(tree.left_out, 5);
    assert_eq!(tree.bytes, 4);
}

#[tokio::test]
async fn a_folder_that_may_not_be_read_is_left_out_and_counted() {
    let setup = Setup::new(&[
        ("/srv/secret", Node::Folder),
        ("/srv/secret/x", Node::File(9)),
        ("/srv/open.txt", Node::File(1)),
    ])
    .await;
    setup
        .disk
        .lock()
        .unwrap()
        .closed
        .push(b"/srv/secret".to_vec());
    let tree = setup.walk(TreeBounds::default()).await.unwrap();
    let (folders, files) = names(&tree);
    assert_eq!(
        (folders, files),
        (vec!["secret".to_owned()], vec!["open.txt".to_owned()])
    );
    assert_eq!((tree.left_out, tree.cut), (1, false));
}

#[tokio::test]
async fn the_root_that_may_not_be_read_is_an_error() {
    let setup = Setup::new(&[]).await;
    setup.disk.lock().unwrap().closed.push(b"/srv".to_vec());
    assert_eq!(
        setup.walk(TreeBounds::default()).await,
        Err(FilesError::Denied)
    );
}

#[tokio::test]
async fn a_server_that_goes_silent_ends_the_walk() {
    let setup = Setup::new(&[
        ("/srv/a", Node::Folder),
        ("/srv/b", Node::Folder),
        ("/srv/a/x", Node::File(1)),
    ])
    .await;
    setup.disk.lock().unwrap().lists_left = Some(2);
    assert_eq!(
        setup.walk(TreeBounds::default()).await,
        Err(FilesError::Lost)
    );
}

#[tokio::test]
async fn goes_no_further_than_its_bounds_and_says_so() {
    let mut nodes = vec![("/srv/f".to_owned(), Node::Folder)];
    for n in 0..6 {
        nodes.push((format!("/srv/f{n}.txt"), Node::File(1)));
    }
    // Four folders deep.
    nodes.extend([
        ("/srv/d1".to_owned(), Node::Folder),
        ("/srv/d1/d2".to_owned(), Node::Folder),
        ("/srv/d1/d2/d3".to_owned(), Node::Folder),
        ("/srv/d1/d2/d3/d4".to_owned(), Node::Folder),
    ]);
    let nodes: Vec<(&str, Node)> = nodes.iter().map(|(p, n)| (p.as_str(), n.clone())).collect();
    let setup = Setup::new(&nodes).await;
    let bounds = TreeBounds::default();

    let few_files = TreeBounds { files: 3, ..bounds };
    assert!(setup.walk(few_files).await.unwrap().cut);
    let few_folders = TreeBounds {
        folders: 2,
        ..bounds
    };
    assert!(setup.walk(few_folders).await.unwrap().cut);
    let shallow = TreeBounds { depth: 3, ..bounds };
    assert!(setup.walk(shallow).await.unwrap().cut);
    // Exactly as many as allowed is not too many.
    let exact = TreeBounds {
        files: 6,
        folders: 5,
        depth: 4,
    };
    assert!(!setup.walk(exact).await.unwrap().cut);
}

#[tokio::test]
async fn a_walk_may_be_stopped_and_tells_how_many_files_it_found() {
    let setup = Setup::new(&[
        ("/srv/a", Node::Folder),
        ("/srv/a/x", Node::File(1)),
        ("/srv/a/y", Node::File(1)),
        ("/srv/b", Node::Folder),
        ("/srv/b/z", Node::File(1)),
    ])
    .await;
    let mut told = Vec::new();
    let tree = setup
        .files
        .walk(b"/srv", TreeBounds::default(), |found| {
            told.push(found);
            ControlFlow::Break(())
        })
        .await
        .unwrap();
    // Not whole: it is not to be copied.
    assert!(tree.cut);
    assert!(!told.is_empty());

    let mut told = Vec::new();
    let tree = setup
        .files
        .walk(b"/srv", TreeBounds::default(), |found| {
            told.push(found);
            ControlFlow::Continue(())
        })
        .await
        .unwrap();
    assert!(!tree.cut);
    assert_eq!(told.last(), Some(&3));
}

#[tokio::test]
async fn makes_a_folder_and_accepts_one_that_is_there() {
    let setup = Setup::new(&[("/srv/there", Node::Folder)]).await;
    assert_eq!(setup.files.make_folder(b"/srv", b"new").await, Ok(()));
    assert!(matches!(
        setup.disk.lock().unwrap().nodes.get(&b"/srv/new"[..]),
        Some(Node::Folder)
    ));
    assert_eq!(setup.files.make_folder(b"/srv", b"there").await, Ok(()));
}

#[tokio::test]
async fn a_folder_made_by_another_meanwhile_is_as_good() {
    let setup = Setup::new(&[]).await;
    setup.disk.lock().unwrap().appears = Some(b"/srv/raced".to_vec());
    assert_eq!(setup.files.make_folder(b"/srv", b"raced").await, Ok(()));
}

#[tokio::test]
async fn makes_no_folder_where_something_else_bears_the_name() {
    let setup = Setup::new(&[
        ("/srv/file", Node::File(1)),
        ("/srv/link", Node::Link),
        ("/srv/pipe", Node::Pipe),
    ])
    .await;
    for name in [&b"file"[..], b"link", b"pipe"] {
        assert_eq!(
            setup.files.make_folder(b"/srv", name).await,
            Err(FolderError::NotAFolder),
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

#[tokio::test]
async fn makes_no_folder_with_a_name_no_file_may_bear() {
    let setup = Setup::new(&[]).await;
    for name in [&b""[..], b"a/b", b"a\0b"] {
        assert_eq!(
            setup.files.make_folder(b"/srv", name).await,
            Err(FolderError::Name)
        );
    }
    assert_eq!(
        setup.files.make_folder(b"relative", b"x").await,
        Err(FolderError::Name)
    );
}

#[tokio::test]
async fn a_folder_that_cannot_be_made_says_why() {
    let setup = Setup::new(&[]).await;
    setup.disk.lock().unwrap().closed.push(b"/srv".to_vec());
    assert_eq!(
        setup.files.make_folder(b"/srv", b"x").await,
        Err(FolderError::Server(FilesError::Denied))
    );
    assert_eq!(
        setup.files.make_folder(b"/nowhere", b"x").await,
        Err(FolderError::Server(FilesError::Missing))
    );
}

// This disk.

fn disk_tree() -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().unwrap();
    let root = temp.path().join("root");
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::write(root.join("a/b/deep.txt"), "12345").unwrap();
    fs::write(root.join("a/mid.txt"), "0123456789").unwrap();
    fs::write(root.join("top.txt"), vec![0; 100]).unwrap();
    fs::create_dir(root.join("z")).unwrap();
    (temp, root)
}

fn walked(root: &Path, bounds: TreeBounds) -> io::Result<Tree> {
    walk_disk(root, bounds, |_| ControlFlow::Continue(()))
}

#[test]
fn walks_a_folder_of_this_disk_parents_first() {
    let (_temp, root) = disk_tree();
    let tree = walked(&root, TreeBounds::default()).unwrap();
    let (folders, files) = names(&tree);
    assert_eq!(folders, ["a", "z", "a/b"]);
    assert_eq!(files, ["top.txt", "a/mid.txt", "a/b/deep.txt"]);
    assert_eq!(tree.bytes, 115);
    assert_eq!((tree.left_out, tree.cut), (0, false));
}

#[cfg(unix)]
#[test]
fn leaves_out_the_links_of_this_disk_and_what_is_not_a_file() {
    let (temp, root) = disk_tree();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("to-folder")).unwrap();
    std::os::unix::fs::symlink(root.join("top.txt"), root.join("to-file")).unwrap();
    std::os::unix::fs::symlink("nowhere", root.join("dangling")).unwrap();
    let tree = walked(&root, TreeBounds::default()).unwrap();
    let (folders, files) = names(&tree);
    assert_eq!(folders, ["a", "z", "a/b"]);
    assert_eq!(files.len(), 3);
    assert_eq!(tree.left_out, 3);
}

#[cfg(unix)]
#[test]
fn a_folder_of_this_disk_that_may_not_be_read_is_left_out() {
    use std::os::unix::fs::PermissionsExt;
    let (_temp, root) = disk_tree();
    let closed = root.join("a/b");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // A user who may read it anyway has nothing to show.
    let readable = fs::read_dir(&closed).is_ok();
    let tree = walked(&root, TreeBounds::default());
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    let tree = tree.unwrap();
    if !readable {
        assert_eq!(tree.left_out, 1);
        assert_eq!(tree.files.len(), 2);
    }
}

#[test]
fn the_root_of_this_disk_that_does_not_exist_is_an_error() {
    let (temp, _) = disk_tree();
    assert!(walked(&temp.path().join("nothing"), TreeBounds::default()).is_err());
}

#[test]
fn a_walk_of_this_disk_has_bounds_and_may_be_stopped() {
    let (_temp, root) = disk_tree();
    let bounds = TreeBounds::default();
    assert!(
        walked(&root, TreeBounds { files: 2, ..bounds })
            .unwrap()
            .cut
    );
    assert!(
        walked(
            &root,
            TreeBounds {
                folders: 2,
                ..bounds
            }
        )
        .unwrap()
        .cut
    );
    assert!(
        walked(&root, TreeBounds { depth: 1, ..bounds })
            .unwrap()
            .cut
    );
    let exact = TreeBounds {
        files: 3,
        folders: 3,
        depth: 3,
    };
    assert!(!walked(&root, exact).unwrap().cut);
    let stopped = walk_disk(&root, bounds, |_| ControlFlow::Break(())).unwrap();
    assert!(stopped.cut);
    let mut last = 0;
    walk_disk(&root, bounds, |found| {
        last = found;
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(last, 3);
}

#[test]
fn makes_a_folder_on_this_disk_and_accepts_one_that_is_there() {
    let temp = TempDir::new().unwrap();
    let made = make_disk_folder(temp.path(), OsStr::new("new")).unwrap();
    assert_eq!(made, temp.path().join("new"));
    assert!(made.is_dir());
    assert_eq!(
        make_disk_folder(temp.path(), OsStr::new("new")).unwrap(),
        made
    );
}

#[test]
fn makes_no_folder_of_this_disk_where_something_else_bears_the_name() {
    let temp = TempDir::new().unwrap();
    fs::write(temp.path().join("file"), "x").unwrap();
    assert_eq!(
        make_disk_folder(temp.path(), OsStr::new("file")),
        Err(FolderError::NotAFolder)
    );
    #[cfg(unix)]
    {
        let outside = TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("link")).unwrap();
        // A link to a folder is no folder here: nothing goes through it.
        assert_eq!(
            make_disk_folder(temp.path(), OsStr::new("link")),
            Err(FolderError::NotAFolder)
        );
        std::os::unix::fs::symlink("nowhere", temp.path().join("dangling")).unwrap();
        assert_eq!(
            make_disk_folder(temp.path(), OsStr::new("dangling")),
            Err(FolderError::NotAFolder)
        );
    }
}

#[test]
fn makes_no_folder_of_this_disk_with_a_name_it_does_not_keep() {
    let temp = TempDir::new().unwrap();
    for name in ["", ".", "..", "a/b", "a\u{202e}b", "a\u{1}b"] {
        assert_eq!(
            make_disk_folder(temp.path(), OsStr::new(name)),
            Err(FolderError::Name),
            "{name:?}"
        );
    }
    let long = "a".repeat(300);
    assert_eq!(
        make_disk_folder(temp.path(), OsStr::new(&long)),
        Err(FolderError::Name)
    );
}

#[test]
fn a_folder_of_this_disk_that_cannot_be_made_says_why() {
    let temp = TempDir::new().unwrap();
    let result = make_disk_folder(&temp.path().join("nowhere"), OsStr::new("x"));
    assert!(matches!(result, Err(FolderError::Disk(_))), "{result:?}");
}

// Removing.

fn everything(tree: &Tree) -> Vec<String> {
    let mut paths: Vec<_> = tree
        .files
        .iter()
        .map(|file| String::from_utf8_lossy(&file.path).into_owned())
        .collect();
    paths.sort();
    paths
}

#[tokio::test]
async fn walks_for_a_removal_meets_what_a_copy_leaves_out() {
    let setup = Setup::new(&[
        ("/srv/ok.txt", Node::File(1)),
        ("/srv/link", Node::Link),
        ("/srv/pipe", Node::Pipe),
        ("/srv/bad\u{202e}name", Node::File(2)),
        ("/srv/dir", Node::Folder),
        ("/srv/dir/link", Node::Link),
        ("/srv/dir/inner.txt", Node::File(3)),
    ])
    .await;

    let tree = setup
        .files
        .walk_for_removal(
            b"/srv",
            TreeBounds::default(),
            |_| ControlFlow::Continue(()),
        )
        .await
        .unwrap();

    // All goes, links and devices as themselves, whatever the name.
    assert_eq!(
        everything(&tree),
        [
            "bad\u{202e}name",
            "dir/inner.txt",
            "dir/link",
            "link",
            "ok.txt",
            "pipe"
        ]
    );
    assert_eq!(tree.folders, [b"dir".to_vec()]);
    assert_eq!((tree.left_out, tree.cut), (0, false));
    // A link has no size to count.
    assert_eq!(tree.bytes, 1 + 2 + 3);
}

#[tokio::test]
async fn a_folder_of_a_removal_that_may_not_be_read_cannot_be_emptied() {
    let setup = Setup::new(&[
        ("/srv/secret", Node::Folder),
        ("/srv/secret/x", Node::File(9)),
    ])
    .await;
    setup
        .disk
        .lock()
        .unwrap()
        .closed
        .push(b"/srv/secret".to_vec());

    let tree = setup
        .files
        .walk_for_removal(
            b"/srv",
            TreeBounds::default(),
            |_| ControlFlow::Continue(()),
        )
        .await
        .unwrap();

    // It is said: what is in it is unknown, and it cannot go.
    assert_eq!(tree.left_out, 1);
}

#[tokio::test]
async fn removes_a_file_or_a_link_and_nothing_a_link_leads_to() {
    let setup = Setup::new(&[
        ("/srv/file", Node::File(1)),
        ("/srv/link", Node::Link),
        ("/srv/pipe", Node::Pipe),
        ("/srv/keep", Node::File(2)),
    ])
    .await;

    for name in [&b"/srv/file"[..], b"/srv/link", b"/srv/pipe"] {
        assert_eq!(setup.files.remove_file(name).await, Ok(()));
    }

    let disk = setup.disk.lock().unwrap();
    assert!(disk.nodes.contains_key(&b"/srv/keep"[..]));
    assert!(!disk.nodes.contains_key(&b"/srv/file"[..]));
    assert!(!disk.nodes.contains_key(&b"/srv/link"[..]));
}

#[tokio::test]
async fn a_file_removed_as_a_folder_or_a_folder_as_a_file_is_refused() {
    let setup = Setup::new(&[("/srv/file", Node::File(1)), ("/srv/dir", Node::Folder)]).await;

    let folder = setup.files.remove_file(b"/srv/dir").await;
    assert!(
        matches!(folder, Err(RemoveError::Server(FilesError::Refused(_)))),
        "{folder:?}"
    );
    let file = setup.files.remove_folder(b"/srv/file").await;
    assert!(
        matches!(file, Err(RemoveError::Server(FilesError::Refused(_)))),
        "{file:?}"
    );
    assert!(
        setup
            .disk
            .lock()
            .unwrap()
            .nodes
            .contains_key(&b"/srv/dir"[..])
    );
}

#[tokio::test]
async fn removes_an_empty_folder_and_not_one_that_holds_something() {
    let setup = Setup::new(&[
        ("/srv/empty", Node::Folder),
        ("/srv/full", Node::Folder),
        ("/srv/full/x", Node::File(1)),
    ])
    .await;

    assert_eq!(setup.files.remove_folder(b"/srv/empty").await, Ok(()));
    let full = setup.files.remove_folder(b"/srv/full").await;
    assert!(matches!(full, Err(RemoveError::Server(_))), "{full:?}");
    assert!(
        setup
            .disk
            .lock()
            .unwrap()
            .nodes
            .contains_key(&b"/srv/full/x"[..])
    );
}

#[tokio::test]
async fn a_removal_that_is_missing_or_denied_says_so() {
    let setup = Setup::new(&[("/srv/locked", Node::File(1))]).await;
    setup
        .disk
        .lock()
        .unwrap()
        .locked
        .push(b"/srv/locked".to_vec());

    assert_eq!(
        setup.files.remove_file(b"/srv/gone").await,
        Err(RemoveError::Server(FilesError::Missing))
    );
    assert_eq!(
        setup.files.remove_file(b"/srv/locked").await,
        Err(RemoveError::Server(FilesError::Denied))
    );
}

#[tokio::test]
async fn removes_nothing_at_the_root_nor_under_a_path_that_is_none() {
    let setup = Setup::new(&[("/srv/file", Node::File(1))]).await;

    for path in [&b"/"[..], b"", b"relative", b"/srv/a\0b", b"//"] {
        assert_eq!(
            setup.files.remove_file(path).await,
            Err(RemoveError::Name),
            "{path:?}"
        );
        assert_eq!(
            setup.files.remove_folder(path).await,
            Err(RemoveError::Name),
            "{path:?}"
        );
    }
    let long = [b"/".as_slice(), &vec![b'a'; 5000]].concat();
    assert_eq!(setup.files.remove_file(&long).await, Err(RemoveError::Name));
    assert!(
        setup
            .disk
            .lock()
            .unwrap()
            .nodes
            .contains_key(&b"/srv/file"[..])
    );
}

#[tokio::test]
async fn walks_the_things_chosen_together_for_a_removal() {
    let setup = Setup::new(&[
        ("/srv/a.txt", Node::File(3)),
        ("/srv/docs", Node::Folder),
        ("/srv/docs/sub", Node::Folder),
        ("/srv/docs/sub/x", Node::File(5)),
        ("/srv/docs/link", Node::Link),
        ("/srv/untouched.txt", Node::File(9)),
    ])
    .await;
    let items = [(b"a.txt".to_vec(), false), (b"docs".to_vec(), true)];
    let mut found = Vec::new();

    let tree = setup
        .files
        .walk_items_for_removal(b"/srv", &items, TreeBounds::default(), |n| {
            found.push(n);
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    // Each from the folder they are in; the folders chosen are in the tree too.
    assert_eq!(tree.folders, [b"docs".to_vec(), b"docs/sub".to_vec()]);
    assert_eq!(everything(&tree), ["a.txt", "docs/link", "docs/sub/x"],);
    assert_eq!((tree.left_out, tree.cut), (0, false));
    assert!(!found.is_empty());
    // What was not chosen is not met.
    assert!(!everything(&tree).contains(&"untouched.txt".to_owned()));
}

#[tokio::test]
async fn several_files_chosen_need_no_walk() {
    let setup = Setup::new(&[("/srv/a", Node::File(1)), ("/srv/b", Node::File(2))]).await;
    setup.disk.lock().unwrap().lists_left = Some(0);
    let items = [(b"a".to_vec(), false), (b"b".to_vec(), false)];

    let tree = setup
        .files
        .walk_items_for_removal(b"/srv", &items, TreeBounds::default(), |_| {
            ControlFlow::Continue(())
        })
        .await
        .unwrap();

    assert_eq!(everything(&tree), ["a", "b"]);
    assert!(tree.folders.is_empty());
}

#[tokio::test]
async fn things_chosen_together_have_their_bounds_in_all() {
    let setup = Setup::new(&[
        ("/srv/a", Node::File(1)),
        ("/srv/b", Node::File(1)),
        ("/srv/c", Node::File(1)),
    ])
    .await;
    let items = [
        (b"a".to_vec(), false),
        (b"b".to_vec(), false),
        (b"c".to_vec(), false),
    ];
    let bounds = TreeBounds {
        files: 2,
        ..TreeBounds::default()
    };

    let tree = setup
        .files
        .walk_items_for_removal(b"/srv", &items, bounds, |_| ControlFlow::Continue(()))
        .await
        .unwrap();

    assert!(tree.cut);
}

// Making and renaming.

#[tokio::test]
async fn creates_a_folder_that_was_not_there_and_says_when_something_is() {
    let setup = Setup::new(&[
        ("/srv/file", Node::File(1)),
        ("/srv/dir", Node::Folder),
        ("/srv/link", Node::Link),
    ])
    .await;

    assert_eq!(setup.files.create_folder(b"/srv", b"new").await, Ok(()));
    assert!(matches!(
        setup.disk.lock().unwrap().nodes.get(&b"/srv/new"[..]),
        Some(Node::Folder)
    ));
    // Whatever bears the name, a folder too: it is asked again, not accepted.
    for name in [&b"file"[..], b"dir", b"link", b"new"] {
        assert_eq!(
            setup.files.create_folder(b"/srv", name).await,
            Err(FolderError::Taken),
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

#[tokio::test]
async fn a_new_folder_has_a_name_a_file_may_bear() {
    let setup = Setup::new(&[]).await;
    for name in [&b""[..], b".", b"..", b"a/b", b"a\0b"] {
        assert_eq!(
            setup.files.create_folder(b"/srv", name).await,
            Err(FolderError::Name),
            "{name:?}"
        );
    }
    assert_eq!(
        setup.files.create_folder(b"relative", b"x").await,
        Err(FolderError::Name)
    );
    assert_eq!(
        setup.files.create_folder(b"/nowhere", b"x").await,
        Err(FolderError::Server(FilesError::Missing))
    );
}

#[tokio::test]
async fn renames_a_file_a_link_or_a_folder_with_what_it_holds() {
    let setup = Setup::new(&[
        ("/srv/file", Node::File(1)),
        ("/srv/link", Node::Link),
        ("/srv/dir", Node::Folder),
        ("/srv/dir/inner", Node::File(2)),
    ])
    .await;

    for (old, new) in [
        (&b"file"[..], &b"file2"[..]),
        (b"link", b"link2"),
        (b"dir", b"dir2"),
    ] {
        assert_eq!(setup.files.rename_in(b"/srv", old, new).await, Ok(()));
    }

    let disk = setup.disk.lock().unwrap();
    for gone in ["/srv/file", "/srv/link", "/srv/dir", "/srv/dir/inner"] {
        assert!(!disk.nodes.contains_key(gone.as_bytes()), "{gone}");
    }
    for here in ["/srv/file2", "/srv/link2", "/srv/dir2", "/srv/dir2/inner"] {
        assert!(disk.nodes.contains_key(here.as_bytes()), "{here}");
    }
}

#[tokio::test]
async fn renames_over_nothing() {
    let setup = Setup::new(&[
        ("/srv/a", Node::File(1)),
        ("/srv/b", Node::File(2)),
        ("/srv/d", Node::Folder),
    ])
    .await;

    for new in [&b"b"[..], b"d", b"a"] {
        assert_eq!(
            setup.files.rename_in(b"/srv", b"a", new).await,
            Err(FolderError::Taken),
            "{}",
            String::from_utf8_lossy(new)
        );
    }
    let disk = setup.disk.lock().unwrap();
    assert!(matches!(
        disk.nodes.get(&b"/srv/b"[..]),
        Some(Node::File(2))
    ));
}

#[tokio::test]
async fn a_rename_that_is_missing_denied_or_to_no_name_says_so() {
    let setup = Setup::new(&[("/srv/locked", Node::File(1))]).await;
    setup
        .disk
        .lock()
        .unwrap()
        .locked
        .push(b"/srv/locked".to_vec());

    assert_eq!(
        setup.files.rename_in(b"/srv", b"gone", b"x").await,
        Err(FolderError::Server(FilesError::Missing))
    );
    assert_eq!(
        setup.files.rename_in(b"/srv", b"locked", b"x").await,
        Err(FolderError::Server(FilesError::Denied))
    );
    for new in [&b""[..], b".", b"..", b"a/b", b"a\0b"] {
        assert_eq!(
            setup.files.rename_in(b"/srv", b"locked", new).await,
            Err(FolderError::Name),
            "{new:?}"
        );
    }
    // Nor from what is none.
    for old in [&b""[..], b"..", b"a/b"] {
        assert_eq!(
            setup.files.rename_in(b"/srv", old, b"x").await,
            Err(FolderError::Name)
        );
    }
}
