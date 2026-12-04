// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A folder as one transfer: counted first, then made folder by folder and
//! copied file by file. The files it asks about are asked about one at a time,
//! as a lone file is.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::{
    Arrived, Choice, Item, Job, News, Question, State, TransferError, TransferRow, shown,
    shown_path,
};
use crate::{
    i18n::{Language, Text},
    sftp::{FetchError, FolderError, Tree, TreeFile, UploadError, Way, inside, kept_name},
};

/// Where a folder comes from and goes.
#[derive(Debug, Clone)]
pub(super) enum Seed {
    /// A folder of the server, to be written in a folder of this disk under
    /// `name`.
    Fetch {
        from: Vec<u8>,
        folder: PathBuf,
        name: OsString,
    },
    /// A folder of this disk, to be written in a folder of the server under
    /// `name`.
    Send {
        from: PathBuf,
        folder: Vec<u8>,
        name: Vec<u8>,
    },
    /// A folder of the server, to be copied with what it holds into another
    /// folder of the server, under `name`.
    Copy {
        from: Vec<u8>,
        folder: Vec<u8>,
        name: Vec<u8>,
    },
    /// Files and folders of a folder of the server, to be removed with what
    /// they hold.
    Remove {
        parent: Vec<u8>,
        items: Vec<(Vec<u8>, bool)>,
    },
}

/// What a step of a folder transfer is.
enum Step {
    /// The folder itself.
    Root,
    /// A folder below it, from it.
    Folder(Vec<u8>),
    /// A file, from the root, and its size.
    File(Vec<u8>, u64),
}

/// A folder being transferred.
#[derive(Debug, Clone)]
pub(super) struct Run {
    pub(super) seed: Seed,
    /// What it holds, once counted.
    pub(super) tree: Option<Tree>,
    /// The step being carried: the root, the folders, then the files.
    cursor: usize,
    /// The transfer of that step.
    pub(super) child: Option<Box<Item>>,
    /// What the step is called, safe to show.
    label: String,
    ok: usize,
    /// The folders that went, the root included.
    folders_done: usize,
    skipped: usize,
    failed: usize,
    /// The folders that stayed because something in them did.
    kept: usize,
    /// The bytes of the files that arrived.
    bytes: u64,
    /// The first reason something was not copied.
    reason: Option<TransferError>,
    /// The folders that could not be made, from the root: nothing goes in them.
    bad: Vec<Vec<u8>>,
    /// Whether the source of a file changed while it was carried.
    changed: bool,
}

/// A path of this disk made of names a server gave.
fn disk_path(base: &Path, names: &[u8]) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    if names.is_empty() {
        return Some(path);
    }
    for name in names.split(|&byte| byte == b'/') {
        path.push(kept_name(name)?);
    }
    Some(path)
}

/// A path of this disk made of names it gave.
fn own_path(base: &Path, names: &[u8]) -> PathBuf {
    let mut path = base.to_path_buf();
    for name in names.split(|&byte| byte == b'/') {
        #[cfg(unix)]
        path.push(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(name));
        #[cfg(not(unix))]
        path.push(String::from_utf8_lossy(name).into_owned());
    }
    path
}

/// A path split into the folder holding it and its name.
fn split(path: &[u8]) -> (&[u8], &[u8]) {
    match path.iter().rposition(|&byte| byte == b'/') {
        Some(at) => (&path[..at], &path[at + 1..]),
        None => (&[], path),
    }
}

impl Run {
    pub(super) fn new(seed: Seed) -> Self {
        // Files removed have nothing below them to count.
        let tree = match &seed {
            Seed::Remove { items, .. } if items.iter().all(|(_, folder)| !folder) => Some(Tree {
                files: items
                    .iter()
                    .map(|(name, _)| TreeFile {
                        path: name.clone(),
                        size: 0,
                    })
                    .collect(),
                ..Tree::default()
            }),
            _ => None,
        };
        Self {
            seed,
            tree,
            cursor: 0,
            child: None,
            label: String::new(),
            ok: 0,
            folders_done: 0,
            skipped: 0,
            failed: 0,
            kept: 0,
            bytes: 0,
            reason: None,
            bad: Vec::new(),
            changed: false,
        }
    }

    /// The name of the folder at its destination.
    pub(super) fn name(&self) -> Vec<u8> {
        match &self.seed {
            Seed::Fetch { name, .. } => name.as_encoded_bytes().to_vec(),
            Seed::Send { name, .. } | Seed::Copy { name, .. } => name.clone(),
            Seed::Remove { items, .. } => {
                let first = items.first().map_or(&[][..], |(name, _)| name);
                match items.len() {
                    0 | 1 => first.to_vec(),
                    more => [first, format!(" (+{})", more - 1).as_bytes()].concat(),
                }
            }
        }
    }

    /// Whether what is removed from the server is what is carried.
    pub(super) fn removes(&self) -> bool {
        matches!(self.seed, Seed::Remove { .. })
    }

    /// Whether what is removed is a lone file, a link or a device.
    pub(super) fn removes_a_file(&self) -> bool {
        matches!(&self.seed, Seed::Remove { items, .. } if items.len() == 1 && !items[0].1)
    }

    /// Whether the destination is the server.
    pub(super) fn sends(&self) -> bool {
        matches!(self.seed, Seed::Send { .. } | Seed::Copy { .. })
    }

    /// Whether the copy is inside the server.
    pub(super) fn copies(&self) -> bool {
        matches!(self.seed, Seed::Copy { .. })
    }

    /// The job counting what the folder holds.
    pub(super) fn count_job(&self) -> Job {
        match &self.seed {
            Seed::Fetch { from, .. } | Seed::Copy { from, .. } => {
                Job::CountRemote { from: from.clone() }
            }
            Seed::Send { from, .. } => Job::CountDisk { from: from.clone() },
            Seed::Remove { parent, items } => Job::CountForRemoval {
                parent: parent.clone(),
                items: items.clone(),
            },
        }
    }

    /// Where it comes from and goes.
    pub(super) fn route(&self) -> String {
        match &self.seed {
            Seed::Fetch { from, folder, .. } => {
                format!("{} → {}", shown(from), shown_path(folder))
            }
            Seed::Send { from, folder, .. } => {
                format!("{} → {}", shown_path(from), shown(folder))
            }
            Seed::Copy { from, folder, .. } => format!("{} → {}", shown(from), shown(folder)),
            Seed::Remove { parent, .. } => shown(parent),
        }
    }

    /// The folder of the server that a sending changes.
    fn changes(&self) -> Option<Vec<u8>> {
        match &self.seed {
            Seed::Send { folder, .. } | Seed::Copy { folder, .. } => Some(folder.clone()),
            Seed::Fetch { .. } => None,
            Seed::Remove { parent, .. } => Some(parent.clone()),
        }
    }

    fn steps(&self) -> usize {
        // What is removed has no folder of its own to make or to remove first.
        let own = usize::from(!self.removes());
        self.tree
            .as_ref()
            .map_or(0, |tree| own + tree.folders.len() + tree.files.len())
    }

    fn step(&self, at: usize) -> Option<Step> {
        let tree = self.tree.as_ref()?;
        let folders = tree.folders.len();
        if self.removes() {
            // The files, then the folders from the deepest, then the root.
            let files = tree.files.len();
            return match at {
                at if at < files => {
                    let file = &tree.files[at];
                    Some(Step::File(file.path.clone(), file.size))
                }
                at if at < files + folders => Some(Step::Folder(
                    tree.folders[folders - 1 - (at - files)].clone(),
                )),
                _ => None,
            };
        }
        match at {
            0 => Some(Step::Root),
            at if at <= folders => Some(Step::Folder(tree.folders[at - 1].clone())),
            at => tree
                .files
                .get(at - folders - 1)
                .map(|file| Step::File(file.path.clone(), file.size)),
        }
    }

    /// How many files are still to be carried, the one in hand included.
    pub(super) fn files_left(&self) -> usize {
        let Some(tree) = &self.tree else {
            return 0;
        };
        let done = self.cursor.saturating_sub(1 + tree.folders.len());
        tree.files.len().saturating_sub(done)
    }

    /// Whether the step lies in a folder that could not be made.
    fn is_barred(&self, step: &Step) -> bool {
        let path: &[u8] = match step {
            Step::Root => &[],
            Step::Folder(path) | Step::File(path, _) => path,
        };
        if self.removes() {
            // A folder stays when something in it did.
            return match step {
                Step::File(..) => false,
                Step::Root | Step::Folder(_) => self.bad.iter().any(|bad| {
                    bad.strip_prefix(path)
                        .is_some_and(|rest| rest.starts_with(b"/"))
                }),
            };
        }
        self.bad
            .iter()
            .any(|bad| bad.is_empty() || path.strip_prefix(&bad[..]).is_some_and(step_is_in))
    }

    /// The job of a step.
    fn job(&self, step: &Step) -> Option<Job> {
        if let Seed::Remove { parent, .. } = &self.seed {
            return match step {
                Step::Root => None,
                Step::Folder(rel) => Some(Job::RemoveFolder {
                    path: inside(parent, rel),
                }),
                Step::File(rel, _) => Some(Job::RemoveFile {
                    path: inside(parent, rel),
                }),
            };
        }
        match (&self.seed, step) {
            (Seed::Remove { .. }, _) => None,
            (Seed::Fetch { folder, name, .. }, Step::Root) => Some(Job::MakeDisk {
                parent: folder.clone(),
                name: name.clone(),
            }),
            (Seed::Send { folder, name, .. }, Step::Root) => Some(Job::MakeRemote {
                parent: folder.clone(),
                name: name.clone(),
            }),
            (Seed::Fetch { folder, name, .. }, Step::Folder(path)) => {
                let (above, own) = split(path);
                Some(Job::MakeDisk {
                    parent: disk_path(&folder.join(name), above)?,
                    name: kept_name(own)?,
                })
            }
            (Seed::Send { folder, name, .. }, Step::Folder(path)) => {
                let (above, own) = split(path);
                Some(Job::MakeRemote {
                    parent: Self::remote_in(folder, name, above),
                    name: own.to_vec(),
                })
            }
            (Seed::Copy { folder, name, .. }, Step::Root) => Some(Job::MakeRemote {
                parent: folder.clone(),
                name: name.clone(),
            }),
            (Seed::Copy { folder, name, .. }, Step::Folder(path)) => {
                let (above, own) = split(path);
                Some(Job::MakeRemote {
                    parent: Self::remote_in(folder, name, above),
                    name: own.to_vec(),
                })
            }
            (Seed::Copy { from, folder, name }, Step::File(path, _)) => {
                let (above, own) = split(path);
                Some(Job::CopyRemote {
                    from: inside(from, path),
                    folder: Self::remote_in(folder, name, above),
                    name: own.to_vec(),
                    way: Way::New,
                    restart: false,
                })
            }
            (Seed::Fetch { from, folder, name }, Step::File(path, _)) => {
                let (above, own) = split(path);
                Some(Job::Fetch {
                    from: inside(from, path),
                    folder: disk_path(&folder.join(name), above)?,
                    name: kept_name(own)?,
                    replace: false,
                    restart: false,
                    resume: false,
                })
            }
            (Seed::Send { from, folder, name }, Step::File(path, _)) => {
                let (above, own) = split(path);
                Some(Job::Send {
                    from: own_path(from, path),
                    folder: Self::remote_in(folder, name, above),
                    name: own.to_vec(),
                    way: Way::New,
                    restart: false,
                    resume: false,
                    expect: None,
                })
            }
        }
    }

    /// The folder of the server at `above` in the folder sent.
    fn remote_in(folder: &[u8], name: &[u8], above: &[u8]) -> Vec<u8> {
        let root = inside(folder, name);
        if above.is_empty() {
            root
        } else {
            inside(&root, above)
        }
    }

    /// What the step is called when it is shown.
    fn called(step: &Step, root: &[u8]) -> String {
        match step {
            Step::Root => shown(root),
            Step::Folder(path) | Step::File(path, _) => shown(path),
        }
    }

    /// Goes on to the next step, leaving those in a folder not made.
    fn advance(&mut self) {
        self.child = None;
        self.cursor += 1;
        while let Some(step) = self.step(self.cursor) {
            if !self.is_barred(&step) {
                break;
            }
            if matches!(step, Step::File(..)) {
                self.failed += 1;
            } else if self.removes() {
                self.kept += 1;
            }
            self.cursor += 1;
        }
    }

    fn is_over(&self) -> bool {
        self.cursor >= self.steps()
    }
}

/// Whether what follows a bad folder's path is inside it: a name, not the rest
/// of a longer name.
fn step_is_in(rest: &[u8]) -> bool {
    rest.is_empty() || rest.starts_with(b"/")
}

fn is_a_folder_job(job: &Job) -> bool {
    matches!(job, Job::MakeDisk { .. } | Job::MakeRemote { .. })
}

impl Item {
    /// The next order of a folder waiting, and none when it is over.
    pub(super) fn folder_order(&mut self) -> Option<super::Order> {
        let id = self.id;
        let batch = self.batch;
        let run = self.tree.as_mut()?;
        if run.tree.is_none() {
            self.state = State::Running {
                told: None,
                stopping: false,
            };
            return Some(super::Order {
                id,
                job: run.count_job(),
            });
        }
        loop {
            if let Some(child) = &mut run.child {
                child.state = State::Running {
                    told: None,
                    stopping: false,
                };
                self.state = State::Running {
                    told: None,
                    stopping: false,
                };
                return Some(super::Order {
                    id,
                    job: child.job.clone(),
                });
            }
            let Some(step) = run.step(run.cursor) else {
                self.settle();
                return None;
            };
            match run.job(&step) {
                Some(job) => {
                    run.label = Run::called(&step, &run.name());
                    run.child = Some(Box::new(Item {
                        id,
                        batch,
                        asked: job.clone(),
                        job,
                        keeping: None,
                        state: State::Waiting,
                        tree: None,
                    }));
                }
                None => {
                    // A name this disk does not keep: left, with what is in it.
                    run.failed += usize::from(matches!(step, Step::File(..)));
                    if let Step::Folder(path) = step {
                        run.bad.push(path);
                    }
                    run.reason
                        .get_or_insert(TransferError::Folder(FolderError::Name));
                    run.advance();
                }
            }
        }
    }

    /// Ends the folder when no step is left, and waits for the next otherwise.
    /// Says which folder of the server changed, when it ends.
    fn settle(&mut self) -> Option<Vec<u8>> {
        let run = self.tree.as_mut()?;
        if !run.is_over() {
            self.state = State::Waiting;
            return None;
        }
        self.state = match run.reason.clone() {
            Some(reason) => State::Failed(reason),
            None => State::Arrived(Arrived {
                modified: None,
                changed: run.changed,
            }),
        };
        run.changes()
    }

    /// Takes what the session says of the folder being carried.
    pub(super) fn folder_news(&mut self, news: News, stopping: bool) -> Option<Vec<u8>> {
        let run = self.tree.as_mut()?;
        if run.tree.is_none() {
            match news {
                News::Advanced { done, .. } => {
                    self.state = State::Running {
                        told: Some((done, 0)),
                        stopping,
                    };
                }
                News::Counted(found) if found.cut => {
                    self.state = State::Failed(TransferError::TooLarge);
                }
                News::Counted(found) => {
                    run.tree = Some(found);
                    self.state = State::Asking(if run.removes() {
                        Question::Remove
                    } else {
                        Question::Tree
                    });
                }
                News::Ended(Err(error)) => self.refused(error),
                News::Ended(Ok(_)) => {}
            }
            return None;
        }
        let removing = run.removes();
        let child = run.child.as_mut()?;
        match news {
            News::Advanced { done, total } => {
                let told = Some((done, total));
                child.state = State::Running { told, stopping };
                self.state = State::Running { told, stopping };
                None
            }
            News::Counted(_) => None,
            News::Ended(Ok(arrived)) => {
                match run.step(run.cursor) {
                    Some(Step::File(_, size)) => {
                        run.ok += 1;
                        run.bytes += size;
                    }
                    Some(Step::Folder(_) | Step::Root) => run.folders_done += 1,
                    None => {}
                }
                run.changed |= arrived.changed;
                run.advance();
                self.settle()
            }
            News::Ended(Err(error)) if removing => {
                // What stays keeps the folders above it.
                run.failed += 1;
                match run.step(run.cursor) {
                    Some(Step::File(path, _) | Step::Folder(path)) => run.bad.push(path),
                    _ => run.bad.push(Vec::new()),
                }
                run.reason.get_or_insert(error);
                run.advance();
                self.settle()
            }
            News::Ended(Err(error)) if is_a_folder_job(&child.job) => {
                if matches!(
                    error,
                    TransferError::Fetch(FetchError::Stopped)
                        | TransferError::Send(UploadError::Stopped)
                ) {
                    self.state = State::Stopped;
                    return None;
                }
                let path = match run.step(run.cursor) {
                    Some(Step::Folder(path)) => path,
                    _ => Vec::new(),
                };
                run.bad.push(path);
                run.reason.get_or_insert(error);
                run.advance();
                self.settle()
            }
            News::Ended(Err(error)) => {
                child.refused(error);
                match child.state.clone() {
                    State::Asking(question) => self.state = State::Asking(question),
                    State::Stopped => self.state = State::Stopped,
                    State::Failed(error) => {
                        run.failed += 1;
                        run.reason.get_or_insert(error);
                        run.advance();
                        return self.settle();
                    }
                    _ => self.state = State::Waiting,
                }
                None
            }
        }
    }

    /// Takes a choice about a folder: to copy it, or what to do about one of
    /// its files.
    pub(super) fn folder_apply(&mut self, choice: Choice) {
        let Some(run) = self.tree.as_mut() else {
            return;
        };
        match (&self.state, run.child.as_mut()) {
            (State::Asking(Question::Tree | Question::Name | Question::Remove), None) => {
                self.state = match choice {
                    Choice::Start | Choice::Rename | Choice::Delete => State::Waiting,
                    _ => State::Skipped,
                };
            }
            (State::Asking(_), Some(child)) => {
                child.apply(choice);
                if child.state == State::Skipped {
                    run.skipped += 1;
                    run.advance();
                    self.settle();
                } else {
                    self.state = State::Waiting;
                }
            }
            _ => {}
        }
    }

    /// A folder as listed.
    pub(super) fn folder_row(
        &self,
        language: Language,
        mut row: TransferRow,
    ) -> Option<TransferRow> {
        let run = self.tree.as_ref()?;
        let sends = run.sends();
        let total = run.tree.as_ref().map_or(0, |tree| tree.files.len());
        let bytes_total = run.tree.as_ref().map_or(0, |tree| tree.bytes);
        let left_out = run.tree.as_ref().map_or(0, |tree| tree.left_out);
        row.said = match &self.state {
            State::Running { told, stopping } => {
                row.can_stop = !stopping;
                let counted = run.tree.is_some();
                let now = match (&run.child, told) {
                    (Some(child), Some((done, _)))
                        if matches!(child.job, Job::Fetch { .. } | Job::Send { .. }) =>
                    {
                        *done
                    }
                    _ => 0,
                };
                if counted && run.removes() {
                    let steps = run.steps();
                    row.fraction = Some((run.cursor as f32 / steps.max(1) as f32).min(1.0));
                } else if counted {
                    let bytes = run.bytes + now;
                    row.fraction = Some(if bytes_total == 0 {
                        1.0
                    } else {
                        (bytes as f32 / bytes_total as f32).min(1.0)
                    });
                }
                if *stopping {
                    language.text(Text::TransferStopping).to_owned()
                } else if !counted {
                    match told {
                        Some((found, _)) => language.tree_counting(*found),
                        None => language.text(Text::TransferStarting).to_owned(),
                    }
                } else if run.removes() {
                    language.remove_progress(run.cursor, run.steps())
                } else {
                    language.tree_progress(run.ok, total, run.bytes + now, bytes_total)
                }
            }
            State::Asking(Question::Tree) => {
                row.can_stop = true;
                let folders = run.tree.as_ref().map_or(0, |tree| tree.folders.len());
                row.choices = vec![Choice::Start, Choice::Skip]
                    .into_iter()
                    .map(|choice| super::Offered {
                        choice,
                        label: language.transfer_choice(choice, sends, &row.name),
                    })
                    .collect();
                language.tree_confirm(total, folders, bytes_total, left_out)
            }
            State::Asking(Question::Remove) => {
                row.can_stop = true;
                row.choices = [Choice::Delete, Choice::Skip]
                    .into_iter()
                    .map(|choice| super::Offered {
                        choice,
                        label: if choice == Choice::Skip {
                            language.text(Text::Cancel).to_owned()
                        } else {
                            language.transfer_choice(choice, false, &row.name)
                        },
                    })
                    .collect();
                if run.removes_a_file() {
                    language.remove_confirm_file(&row.name)
                } else {
                    let folders = run.tree.as_ref().map_or(0, |tree| tree.folders.len());
                    language.remove_confirm(total, folders, bytes_total, left_out)
                }
            }
            State::Asking(question) if run.child.is_some() => {
                let said = self.describe(*question, language, &mut row, sends);
                format!("{}: {said}", run.label)
            }
            State::Arrived(Arrived { changed, .. }) => {
                row.problem = *changed;
                if *changed {
                    language.text(Text::TransferDoneChanged).to_owned()
                } else {
                    if run.removes() {
                        language.remove_done(run.ok, run.folders_done)
                    } else {
                        language.tree_done(run.ok, run.skipped, run.bytes, left_out)
                    }
                }
            }
            State::Failed(error) if run.tree.is_some() && run.cursor > 0 => {
                row.problem = true;
                row.can_retry = true;
                let said = language.transfer_failure(error);
                if run.removes() {
                    language.remove_partial(run.ok + run.folders_done, run.failed + run.kept, &said)
                } else {
                    language.tree_partial(run.ok, run.failed, &said)
                }
            }
            _ => return None,
        };
        Some(row)
    }

    /// Whether the folder has files left to carry besides the one in hand: an
    /// answer may hold for them.
    pub(super) fn folder_is_grouped(&self) -> bool {
        self.tree
            .as_ref()
            .is_some_and(|run| run.child.is_some() && run.files_left() > 1)
    }
}
