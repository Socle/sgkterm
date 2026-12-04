// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The transfers of a session, without their drawing: what waits, what the
//! session is asked to carry, what is asked of the user, and what is told of
//! each. One runs at a time. Nothing is replaced, begun again or renamed unless
//! the user chose it.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod folder;

use folder::{Run, Seed};

use crate::{
    i18n::{Language, Text},
    sftp::{
        Expect, FetchError, FolderError, Mark, Present, RemoveError, Tree, UploadError, Way,
        adapted_name, kept_name,
    },
    ssh::printable,
};

/// The last number tried to keep two files of one name.
const LAST_NUMBER: u32 = 999;
/// The longest name the disks take, in bytes.
const LONGEST: usize = 255;
/// The longest ending a numbered name keeps after its number, in bytes.
const ENDING: usize = 16;

/// What marks the files fetched as come from elsewhere: see [`Mark`].
pub type Marker = Arc<Mark<'static>>;

/// A transfer as asked of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// A file of the server written on this disk: see [`crate::sftp::Fetch`].
    Fetch {
        /// Its path on the server.
        from: Vec<u8>,
        /// The folder of this disk.
        folder: PathBuf,
        /// Its name there.
        name: std::ffi::OsString,
        /// Whether what bears that name is replaced.
        replace: bool,
        /// Whether what an earlier transfer left is dropped.
        restart: bool,
        /// Whether what an earlier transfer left is gone on with.
        resume: bool,
    },
    /// A file of this disk sent to the server: see [`crate::sftp::Upload`].
    Send {
        /// The file on this disk.
        from: PathBuf,
        /// The folder of the server.
        folder: Vec<u8>,
        /// Its name there.
        name: Vec<u8>,
        /// What becomes of what bears that name.
        way: Way,
        /// Whether what an earlier transfer left is dropped.
        restart: bool,
        /// Whether what an earlier transfer left is gone on with.
        resume: bool,
        /// What the file already there was when last seen, if it is to be as
        /// it was for the sending to go over it.
        expect: Option<Expect>,
    },
    /// Walks a folder of the server, to say what it holds.
    CountRemote {
        /// Its path on the server.
        from: Vec<u8>,
    },
    /// Walks a folder of this disk, to say what it holds.
    CountDisk {
        /// Its path.
        from: PathBuf,
    },
    /// A file of the server copied into a folder of the same server.
    CopyRemote {
        /// Its path on the server.
        from: Vec<u8>,
        /// The folder of the server it goes in.
        folder: Vec<u8>,
        /// Its name there.
        name: Vec<u8>,
        /// What becomes of what bears that name: never written over in place.
        way: Way,
        /// Whether what an earlier copy left is dropped.
        restart: bool,
    },
    /// Walks a folder of the server to remove it: everything is met.
    CountForRemoval {
        /// The folder of the server they are in.
        parent: Vec<u8>,
        /// What was chosen there, by name, and whether it is a folder.
        items: Vec<(Vec<u8>, bool)>,
    },
    /// Removes a file, a link or a device of the server.
    RemoveFile {
        /// Its path on the server.
        path: Vec<u8>,
    },
    /// Removes an empty folder of the server.
    RemoveFolder {
        /// Its path on the server.
        path: Vec<u8>,
    },
    /// Makes a folder on the server, which must be new.
    NewFolder {
        /// The folder to make it in.
        parent: Vec<u8>,
        /// Its name.
        name: Vec<u8>,
    },
    /// Gives something of a folder of the server another name.
    RenameRemote {
        /// The folder it is in.
        parent: Vec<u8>,
        /// Its name.
        name: Vec<u8>,
        /// The name it takes.
        new_name: Vec<u8>,
    },
    /// Makes a folder on this disk, unless it is there.
    MakeDisk {
        /// The folder to make it in.
        parent: PathBuf,
        /// Its name.
        name: std::ffi::OsString,
    },
    /// Makes a folder on the server, unless it is there.
    MakeRemote {
        /// The folder to make it in.
        parent: Vec<u8>,
        /// Its name.
        name: Vec<u8>,
    },
}

/// A transfer the session is to carry now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// What its news name.
    pub id: u64,
    /// What to transfer.
    pub job: Job,
}

/// Why a transfer did not arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// Of a file of the server.
    Fetch(FetchError),
    /// Of a file of this disk.
    Send(UploadError),
    /// Of a folder to make.
    Folder(FolderError),
    /// Of something to remove.
    Remove(RemoveError),
    /// This disk could not be walked, and says why.
    Count(String),
    /// A folder holds more than is copied whole: nothing was.
    TooLarge,
}

/// A transfer that arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrived {
    /// Whether the source was written to meanwhile: what arrived may not be
    /// what it is.
    pub changed: bool,
    /// When the file of the server was last written, as the server said once it
    /// was fetched or sent.
    pub modified: Option<u32>,
}

/// What a session says of a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// It advanced.
    Advanced {
        /// The bytes written.
        done: u64,
        /// Those of the file.
        total: u64,
    },
    /// A folder was walked.
    Counted(Tree),
    /// It is over.
    Ended(Result<Arrived, TransferError>),
}

/// An answer to what a transfer asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Put the new file in the place of the one there.
    Replace,
    /// Write over the file of the server.
    ReplaceInPlace,
    /// Keep the one there, and name the new one with a number.
    KeepBoth,
    /// Write under the name proposed.
    Rename,
    /// Go on with what an earlier transfer left.
    Resume,
    /// Drop what an earlier transfer left.
    Restart,
    /// Copy the folder as counted.
    Start,
    /// Remove what is named, for good.
    Delete,
    /// Leave this file.
    Skip,
}

/// A choice offered, and the words of its button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// The choice.
    pub choice: Choice,
    /// Its words.
    pub label: String,
}

/// A transfer as listed.
#[derive(Debug, Clone, PartialEq)]
pub struct TransferRow {
    /// What names it to [`Transfers`].
    pub id: u64,
    /// Whether it goes to the server.
    pub sends: bool,
    /// Whether it removes what it names from the server.
    pub removes: bool,
    /// Whether it copies inside the server.
    pub copies: bool,
    /// Whether it makes a folder on the server.
    pub makes: bool,
    /// Whether it gives a name to something of the server.
    pub renames: bool,
    /// The name of the file it writes, safe to show.
    pub name: String,
    /// Where it comes from and goes.
    pub route: String,
    /// Where it stands.
    pub said: String,
    /// What each way of replacing costs.
    pub explained: Vec<String>,
    /// How far it is, from 0 to 1, while it runs.
    pub fraction: Option<f32>,
    /// What it asks.
    pub choices: Vec<Offered>,
    /// Whether something went wrong.
    pub problem: bool,
    /// Whether it may be stopped.
    pub can_stop: bool,
    /// Whether it may be tried again.
    pub can_retry: bool,
    /// Whether others chosen with it are not over: an answer may hold for them.
    pub grouped: bool,
}

/// What a transfer waits for the user to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    /// The name is borne already.
    Taken { replace: bool, in_place: bool },
    /// The file there is no longer what it was when last seen.
    Changed { replace: bool, in_place: bool },
    /// The disk takes no such name.
    Name,
    /// An earlier transfer left a part of the file.
    Partial,
    /// What an earlier transfer left is not the start of this file.
    Mismatch,
    /// A folder was counted and waits to be copied.
    Tree,
    /// Something of the server is about to be removed, for good.
    Remove,
}

/// The sort of a question, to which a choice made for all holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Taken,
    Changed,
    Name,
    Partial,
    Tree,
    Remove,
}

impl Question {
    fn sort(self) -> Sort {
        match self {
            Self::Taken { .. } => Sort::Taken,
            Self::Changed { .. } => Sort::Changed,
            Self::Name => Sort::Name,
            // Starting over is chosen alike for both.
            Self::Partial | Self::Mismatch => Sort::Partial,
            Self::Tree => Sort::Tree,
            Self::Remove => Sort::Remove,
        }
    }

    fn choices(self, sends: bool) -> Vec<Choice> {
        match self {
            Self::Taken { replace, in_place } | Self::Changed { replace, in_place } => {
                let mut choices = Vec::new();
                if replace {
                    choices.push(Choice::Replace);
                }
                if in_place && sends {
                    choices.push(Choice::ReplaceInPlace);
                }
                choices.extend([Choice::KeepBoth, Choice::Skip]);
                choices
            }
            Self::Name => vec![Choice::Rename, Choice::Skip],
            Self::Partial => vec![Choice::Resume, Choice::Restart, Choice::Skip],
            Self::Mismatch => vec![Choice::Restart, Choice::Skip],
            Self::Tree => vec![Choice::Start, Choice::Skip],
            Self::Remove => vec![Choice::Delete, Choice::Skip],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Waiting,
    Running {
        /// The bytes written and those of the file, once told.
        told: Option<(u64, u64)>,
        stopping: bool,
    },
    Asking(Question),
    Arrived(Arrived),
    Skipped,
    Stopped,
    Failed(TransferError),
    /// The session ended first.
    Cut,
}

impl State {
    fn ended(&self) -> bool {
        !matches!(self, Self::Waiting | Self::Running { .. } | Self::Asking(_))
    }
}

#[derive(Debug, Clone)]
struct Item {
    id: u64,
    /// The files chosen together bear the same.
    batch: u64,
    /// As first asked.
    asked: Job,
    /// As it is now to be carried.
    job: Job,
    /// The number tried to keep both files, and the name it is added to.
    keeping: Option<(u32, Vec<u8>)>,
    state: State,
    /// What it is made of, when it is a folder.
    tree: Option<Box<Run>>,
}

/// The transfers of one session, in the order asked.
#[derive(Debug, Clone, Default)]
pub struct Transfers {
    items: Vec<Item>,
    last: u64,
    batches: u64,
    /// What was chosen for all the files chosen together.
    for_all: Vec<(u64, Sort, Choice)>,
    /// Whether the session is over.
    over: bool,
}

/// The name at the end of a path of the server.
/// The name a file of the server bears on this disk.
pub fn local_name(name: &[u8]) -> std::ffi::OsString {
    kept_name(name).unwrap_or_else(|| adapted_name(name).into())
}

fn leaf(path: &[u8]) -> &[u8] {
    path.rsplit(|&byte| byte == b'/').next().unwrap_or(path)
}

/// Where a job begins.
fn first_state(job: &Job) -> State {
    match job {
        Job::Fetch { from, .. } if kept_name(leaf(from)).is_none() => State::Asking(Question::Name),
        _ => State::Waiting,
    }
}

/// `name` with a number before its ending, one the disks take.
fn numbered(name: &[u8], number: u32) -> Vec<u8> {
    let at = name
        .iter()
        .rposition(|&byte| byte == b'.')
        .filter(|&at| at > 0 && name.len() - at <= ENDING)
        .unwrap_or(name.len());
    let (stem, ending) = name.split_at(at);
    let number = format!(" ({number})");
    let mut kept = stem.len().min(LONGEST - number.len() - ending.len());
    // A name that is text is cut between two letters.
    if let Ok(text) = std::str::from_utf8(stem) {
        kept = text.floor_char_boundary(kept);
    }
    [&stem[..kept], number.as_bytes(), ending].concat()
}

fn name_of(job: &Job) -> &[u8] {
    match job {
        Job::Fetch { name, .. } | Job::MakeDisk { name, .. } => name.as_encoded_bytes(),
        Job::Send { name, .. }
        | Job::MakeRemote { name, .. }
        | Job::NewFolder { name, .. }
        | Job::RenameRemote { name, .. }
        | Job::CopyRemote { name, .. } => name,
        Job::CountRemote { from } => leaf(from),
        Job::CountForRemoval { items, .. } => items.first().map_or(&[], |(name, _)| name),
        Job::RemoveFile { path } | Job::RemoveFolder { path } => leaf(path),
        Job::CountDisk { from } => from.file_name().map_or(&[], |name| name.as_encoded_bytes()),
    }
}

/// Gives a job another name, replacing nothing.
fn rename(job: &mut Job, to: Vec<u8>) {
    match job {
        Job::Fetch {
            name,
            replace,
            restart,
            resume,
            ..
        } => {
            *name = kept_name(&to).unwrap_or_else(|| adapted_name(&to).into());
            (*replace, *restart, *resume) = (false, false, false);
        }
        Job::Send {
            name,
            way,
            restart,
            resume,
            expect,
            ..
        } => {
            *name = to;
            (*way, *restart, *resume) = (Way::New, false, false);
            *expect = None;
        }
        Job::CopyRemote {
            name, way, restart, ..
        } => {
            *name = to;
            (*way, *restart) = (Way::New, false);
        }
        // What is made or renamed by name has no other to keep.
        Job::NewFolder { .. } | Job::RenameRemote { .. } => {}
        // Folders are not renamed to keep both.
        Job::CountRemote { .. }
        | Job::CountDisk { .. }
        | Job::MakeDisk { .. }
        | Job::MakeRemote { .. }
        | Job::CountForRemoval { .. }
        | Job::RemoveFile { .. }
        | Job::RemoveFolder { .. } => {}
    }
}

fn shown(bytes: &[u8]) -> String {
    printable(&String::from_utf8_lossy(bytes))
}

fn shown_path(path: &Path) -> String {
    shown(path.as_os_str().as_encoded_bytes())
}

impl Item {
    /// Where the item begins, and again when it is tried again.
    fn fresh_state(&self) -> State {
        match &self.tree {
            Some(run) => match &run.seed {
                Seed::Fetch { from, .. } if kept_name(leaf(from)).is_none() => {
                    State::Asking(Question::Name)
                }
                // A file goes after being asked about; a folder, once counted.
                Seed::Remove { items, .. } if items.iter().all(|(_, folder)| !folder) => {
                    State::Asking(Question::Remove)
                }
                _ => State::Waiting,
            },
            None => first_state(&self.job),
        }
    }

    fn sends(&self) -> bool {
        matches!(
            self.job,
            Job::Send { .. }
                | Job::CountDisk { .. }
                | Job::MakeRemote { .. }
                | Job::NewFolder { .. }
                | Job::RenameRemote { .. }
                | Job::CopyRemote { .. }
        ) || self.tree.as_ref().is_some_and(|run| run.sends())
    }

    /// Takes a choice among those its question offers.
    fn apply(&mut self, choice: Choice) {
        if self.tree.is_some() {
            return self.folder_apply(choice);
        }
        // What is chosen is chosen over what the user was told is there.
        if let Job::Send { expect, .. } = &mut self.job {
            *expect = None;
        }
        match choice {
            Choice::Skip => {
                self.state = State::Skipped;
                return;
            }
            Choice::Replace => match &mut self.job {
                Job::Fetch { replace, .. } => *replace = true,
                Job::Send { way, .. } | Job::CopyRemote { way, .. } => *way = Way::Rename,
                _ => {}
            },
            Choice::ReplaceInPlace => {
                if let Job::Send { way, .. } = &mut self.job {
                    *way = Way::InPlace;
                }
            }
            Choice::KeepBoth => {
                let name = name_of(&self.job).to_vec();
                rename(&mut self.job, numbered(&name, 2));
                self.keeping = Some((2, name));
            }
            // The name proposed is that of the job already.
            Choice::Rename => {}
            Choice::Restart => match &mut self.job {
                Job::Fetch {
                    restart, resume, ..
                }
                | Job::Send {
                    restart, resume, ..
                } => (*restart, *resume) = (true, false),
                Job::CopyRemote { restart, .. } => *restart = true,
                _ => {}
            },
            Choice::Resume => match &mut self.job {
                Job::Fetch { resume, .. } | Job::Send { resume, .. } => *resume = true,
                _ => {}
            },
            // Of a folder, which does not come here.
            Choice::Start | Choice::Delete => {}
        }
        self.state = State::Waiting;
    }

    /// Tries the following number, while there is one.
    fn number(&mut self, error: TransferError) {
        match self.keeping.take() {
            Some((number, name)) if number < LAST_NUMBER => {
                rename(&mut self.job, numbered(&name, number + 1));
                self.keeping = Some((number + 1, name));
                self.state = State::Waiting;
            }
            _ => self.state = State::Failed(error),
        }
    }

    /// Takes the end of a transfer that did not arrive.
    fn refused(&mut self, error: TransferError) {
        let question = match &error {
            TransferError::Fetch(FetchError::Taken) => {
                if self.keeping.is_some() {
                    return self.number(error);
                }
                // What was to be replaced and still bears the name cannot be.
                let replace = matches!(self.job, Job::Fetch { replace: false, .. });
                Question::Taken {
                    replace,
                    in_place: false,
                }
            }
            TransferError::Send(UploadError::Taken(present)) => {
                if self.keeping.is_some() {
                    return self.number(error);
                }
                let Present {
                    by_rename,
                    in_place,
                    ..
                } = *present;
                let (chosen, copying) = match self.job {
                    Job::Send { way, .. } => (way, false),
                    Job::CopyRemote { way, .. } => (way, true),
                    _ => (Way::New, false),
                };
                Question::Taken {
                    replace: by_rename && chosen != Way::Rename,
                    // A copy is never written over a file in place.
                    in_place: in_place && !copying && chosen != Way::InPlace,
                }
            }
            TransferError::Send(UploadError::Stale(present)) => {
                // The way chosen was not refused: both stay, the user having
                // seen that what is there is not what was expected.
                let Present {
                    by_rename,
                    in_place,
                    ..
                } = *present;
                Question::Changed {
                    replace: by_rename,
                    in_place,
                }
            }
            // A copy has no part to go on with: it is started again, or left.
            TransferError::Send(UploadError::Partial)
                if matches!(self.job, Job::CopyRemote { .. }) =>
            {
                Question::Mismatch
            }
            TransferError::Fetch(FetchError::Partial)
            | TransferError::Send(UploadError::Partial) => Question::Partial,
            TransferError::Fetch(FetchError::Mismatch)
            | TransferError::Send(UploadError::Mismatch) => Question::Mismatch,
            TransferError::Fetch(FetchError::Stopped)
            | TransferError::Send(UploadError::Stopped) => {
                self.state = State::Stopped;
                return;
            }
            _ => {
                self.state = State::Failed(error);
                return;
            }
        };
        self.state = State::Asking(question);
    }

    /// What a question asks, with its choices and what they cost in `row`.
    fn describe(
        &self,
        question: Question,
        language: Language,
        row: &mut TransferRow,
        sends: bool,
    ) -> String {
        row.can_stop = true;
        let name = row.name.clone();
        let label = match &self.tree {
            Some(run) => run
                .child
                .as_ref()
                .map_or(name, |child| shown(name_of(&child.job))),
            None => name,
        };
        row.choices = question
            .choices(sends)
            .into_iter()
            .map(|choice| Offered {
                choice,
                label: language.transfer_choice(choice, sends, &label),
            })
            .collect();
        let said = match question {
            Question::Taken { replace, in_place } => {
                if sends {
                    row.explained = language.transfer_costs(replace, in_place);
                    Text::TransferTakenThere
                } else {
                    Text::TransferTakenHere
                }
            }
            Question::Changed { replace, in_place } => {
                row.explained = language.transfer_costs(replace, in_place);
                Text::TransferChanged
            }
            Question::Name => Text::TransferNameRefused,
            Question::Partial => {
                row.explained = vec![language.text(Text::TransferResumeNote).to_owned()];
                Text::TransferPartial
            }
            Question::Mismatch => Text::TransferMismatch,
            Question::Tree | Question::Remove => Text::TransferWaiting,
        };
        language.text(said).to_owned()
    }

    fn row(&self, language: Language) -> TransferRow {
        let sends = self.sends();
        let route = match (&self.tree, &self.job) {
            (Some(run), _) => run.route(),
            (None, Job::Fetch { from, folder, .. }) => {
                format!("{} → {}", shown(from), shown_path(folder))
            }
            (None, Job::Send { from, folder, .. }) => {
                format!("{} → {}", shown_path(from), shown(folder))
            }
            (None, Job::CopyRemote { from, folder, .. }) => {
                format!("{} → {}", shown(from), shown(folder))
            }
            (None, Job::NewFolder { parent, .. } | Job::RenameRemote { parent, .. }) => {
                shown(parent)
            }
            (None, _) => String::new(),
        };
        let name = match (&self.tree, &self.job) {
            (Some(run), _) => shown(&run.name()),
            (None, Job::RenameRemote { name, new_name, .. }) => {
                format!("{} → {}", shown(name), shown(new_name))
            }
            (None, job) => shown(name_of(job)),
        };
        let mut row = TransferRow {
            id: self.id,
            sends,
            removes: self.tree.as_ref().is_some_and(|run| run.removes()),
            copies: matches!(self.job, Job::CopyRemote { .. })
                || self.tree.as_ref().is_some_and(|run| run.copies()),
            makes: matches!(self.job, Job::NewFolder { .. }),
            renames: matches!(self.job, Job::RenameRemote { .. }),
            name,
            route,
            said: String::new(),
            explained: Vec::new(),
            fraction: None,
            choices: Vec::new(),
            problem: false,
            can_stop: false,
            can_retry: false,
            grouped: false,
        };
        if let Some(row) = self.folder_row(language, row.clone()) {
            return row;
        }
        row.said = match &self.state {
            State::Waiting => {
                row.can_stop = true;
                language.text(Text::TransferWaiting).to_owned()
            }
            State::Running { told, stopping } => {
                row.can_stop = !stopping;
                row.fraction = told.map(|(done, total)| match total {
                    0 => 1.0,
                    total => (done as f32 / total as f32).min(1.0),
                });
                match told {
                    _ if *stopping => language.text(Text::TransferStopping).to_owned(),
                    Some((done, total)) => language.transfer_progress(*done, *total),
                    None => language.text(Text::TransferStarting).to_owned(),
                }
            }
            State::Asking(question) => self.describe(*question, language, &mut row, sends),
            State::Arrived(Arrived { changed: false, .. }) => {
                language.text(Text::TransferDone).to_owned()
            }
            State::Arrived(Arrived { changed: true, .. }) => {
                row.problem = true;
                language.text(Text::TransferDoneChanged).to_owned()
            }
            State::Skipped => {
                row.can_retry = true;
                language.text(Text::TransferSkipped).to_owned()
            }
            State::Stopped => {
                row.can_retry = true;
                language.text(Text::TransferStopped).to_owned()
            }
            State::Failed(error) => {
                row.problem = true;
                row.can_retry = true;
                language.transfer_failure(error)
            }
            State::Cut => {
                row.problem = true;
                language.text(Text::TransferCut).to_owned()
            }
        };
        row
    }
}

impl Transfers {
    fn add(&mut self, jobs: impl Iterator<Item = Job>) {
        self.batches += 1;
        for job in jobs {
            self.last += 1;
            let state = if self.over {
                State::Cut
            } else {
                first_state(&job)
            };
            self.items.push(Item {
                id: self.last,
                batch: self.batches,
                asked: job.clone(),
                job,
                keeping: None,
                state,
                tree: None,
            });
        }
    }

    /// Adds one job and tells its number.
    fn add_one(&mut self, job: Job) -> u64 {
        self.add(std::iter::once(job));
        self.last
    }

    /// Copies a file or a folder of the server, with what is in it, into a
    /// folder of the same server.
    pub fn copy_on_server(&mut self, from: Vec<u8>, folder: &[u8], is_a_folder: bool) {
        let name = leaf(&from).to_vec();
        if name.is_empty() {
            return;
        }
        if is_a_folder {
            self.add_folder(Seed::Copy {
                from,
                folder: folder.to_vec(),
                name,
            });
            return;
        }
        self.add(std::iter::once(Job::CopyRemote {
            from,
            folder: folder.to_vec(),
            name,
            way: Way::New,
            restart: false,
        }));
    }

    /// Makes a folder in a folder of the server, under the name the user gave.
    pub fn new_folder(&mut self, parent: &[u8], name: &[u8]) {
        if name.is_empty() || name.contains(&b'/') || !parent.starts_with(b"/") {
            return;
        }
        self.add(std::iter::once(Job::NewFolder {
            parent: parent.to_vec(),
            name: name.to_vec(),
        }));
    }

    /// Gives something of a folder of the server the name the user gave it.
    pub fn rename(&mut self, parent: &[u8], name: &[u8], new_name: &[u8]) {
        let alone = |name: &[u8]| !name.is_empty() && !name.contains(&b'/');
        if !alone(name) || !alone(new_name) || name == new_name || !parent.starts_with(b"/") {
            return;
        }
        self.add(std::iter::once(Job::RenameRemote {
            parent: parent.to_vec(),
            name: name.to_vec(),
            new_name: new_name.to_vec(),
        }));
    }

    /// Removes a file, a link or a folder, and what is in it, from the server,
    /// once the user said so: nothing is asked of the server before. The root is
    /// not offered.
    pub fn remove(&mut self, path: Vec<u8>, is_a_folder: bool) {
        let mut path = path;
        while path.len() > 1 && path.ends_with(b"/") {
            path.pop();
        }
        if path.iter().all(|&byte| byte == b'/') {
            return;
        }
        let at = path.iter().rposition(|&byte| byte == b'/').unwrap_or(0);
        let parent = if at == 0 {
            b"/".to_vec()
        } else {
            path[..at].to_vec()
        };
        let name = path[at + 1..].to_vec();
        self.remove_many(&parent, &[(name, is_a_folder)]);
    }

    /// Removes what was chosen in a folder of the server, with all it holds,
    /// asking once for all of it. Each is named by its name in the folder, with
    /// whether it is a folder.
    pub fn remove_many(&mut self, parent: &[u8], items: &[(Vec<u8>, bool)]) {
        let items: Vec<_> = items
            .iter()
            .filter(|(name, _)| !name.is_empty() && !name.contains(&b'/'))
            .cloned()
            .collect();
        if items.is_empty() || !parent.starts_with(b"/") {
            return;
        }
        self.add_folder(Seed::Remove {
            parent: parent.to_vec(),
            items,
        });
    }

    /// Adds a folder, which is counted before any of it is copied.
    fn add_folder(&mut self, seed: Seed) {
        self.batches += 1;
        self.last += 1;
        let run = Run::new(seed);
        let job = run.count_job();
        let mut item = Item {
            id: self.last,
            batch: self.batches,
            asked: job.clone(),
            job,
            keeping: None,
            state: State::Waiting,
            tree: Some(Box::new(run)),
        };
        item.state = if self.over {
            State::Cut
        } else {
            item.fresh_state()
        };
        self.items.push(item);
    }

    /// Fetches the folder of the server at `from`, with what is in it, into a
    /// folder of this disk.
    pub fn fetch_folder(&mut self, from: Vec<u8>, folder: PathBuf) {
        let name = leaf(&from);
        let name = kept_name(name).unwrap_or_else(|| adapted_name(name).into());
        self.add_folder(Seed::Fetch { from, folder, name });
    }

    /// Sends the folder of this disk at `from`, with what is in it, into a
    /// folder of the server.
    pub fn send_folder(&mut self, from: PathBuf, folder: &[u8]) {
        let Some(name) = from
            .file_name()
            .map(|name| name.as_encoded_bytes().to_vec())
        else {
            return;
        };
        self.add_folder(Seed::Send {
            from,
            folder: folder.to_vec(),
            name,
        });
    }

    /// Fetches the files of the server at `paths` into a folder of this disk.
    pub fn fetch(&mut self, paths: &[Vec<u8>], folder: PathBuf) {
        self.add(paths.iter().map(|from| {
            let name = leaf(from);
            Job::Fetch {
                from: from.clone(),
                folder: folder.clone(),
                // Where the disk takes it not, the name to propose.
                name: kept_name(name).unwrap_or_else(|| adapted_name(name).into()),
                replace: false,
                restart: false,
                resume: false,
            }
        }));
    }

    /// Sends the files of this disk into a folder of the server.
    pub fn send(&mut self, files: &[PathBuf], folder: &[u8]) {
        self.add(files.iter().filter_map(|from| {
            let name = from.file_name()?.as_encoded_bytes().to_vec();
            Some(Job::Send {
                from: from.clone(),
                folder: folder.to_vec(),
                name,
                way: Way::New,
                restart: false,
                resume: false,
                expect: None,
            })
        }));
    }

    /// Fetches a file of the server to edit it, into a folder made for it.
    /// The number tells the transfer, whose end is to be told.
    pub fn edit_fetch(&mut self, from: Vec<u8>, folder: PathBuf) -> u64 {
        let name = local_name(leaf(&from));
        self.add_one(Job::Fetch {
            from,
            folder,
            name,
            replace: false,
            restart: false,
            resume: false,
        })
    }

    /// Writes an edited file back, the way chosen once for the edit, as long
    /// as the file of the server is still what was seen.
    pub fn edit_send(
        &mut self,
        from: PathBuf,
        folder: &[u8],
        name: &[u8],
        way: Way,
        expect: Option<Expect>,
    ) -> u64 {
        self.add_one(Job::Send {
            from,
            folder: folder.to_vec(),
            name: name.to_vec(),
            way,
            restart: false,
            resume: false,
            expect,
        })
    }

    /// Sends what was chosen or dropped, files and folders together, into a
    /// folder of the server. A link is no folder: it is sent as a file, which
    /// refuses it, so that nothing goes through it.
    pub fn send_paths(&mut self, paths: &[PathBuf], folder: &[u8]) {
        let is_folder =
            |path: &PathBuf| std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir());
        let (folders, files): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(is_folder);
        if !files.is_empty() {
            self.send(&files, folder);
        }
        for from in folders {
            self.send_folder(from, folder);
        }
    }

    /// The transfer the session is to carry now: none while one runs, or when
    /// none waits.
    pub fn start(&mut self) -> Option<Order> {
        let running = |item: &Item| matches!(item.state, State::Running { .. });
        if self.items.iter().any(running) {
            return None;
        }
        for item in &mut self.items {
            if item.state != State::Waiting {
                continue;
            }
            if item.tree.is_some() {
                if let Some(order) = item.folder_order() {
                    return Some(order);
                }
                continue;
            }
            item.state = State::Running {
                told: None,
                stopping: false,
            };
            return Some(Order {
                id: item.id,
                job: item.job.clone(),
            });
        }
        None
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// Takes what the session says of the transfer running. Says which folder
    /// of the server changed, when one did.
    pub fn told(&mut self, id: u64, news: News) -> Option<Vec<u8>> {
        let item = self.item(id)?;
        let State::Running { told, stopping } = &mut item.state else {
            return None;
        };
        let stopping = *stopping;
        if item.tree.is_some() {
            let changed = item.folder_news(news, stopping);
            // Asked to stop, it asks nothing more.
            if stopping && matches!(item.state, State::Asking(_) | State::Waiting) {
                item.state = State::Stopped;
            }
            self.answer_for_all(id);
            return changed;
        }
        let ended = match news {
            News::Advanced { done, total } => {
                *told = Some((done, total));
                return None;
            }
            News::Counted(_) => return None,
            News::Ended(ended) => ended,
        };
        let changed = match &ended {
            Ok(_) | Err(TransferError::Send(UploadError::Incomplete(_))) => match &item.job {
                Job::Send { folder, .. } | Job::CopyRemote { folder, .. } => Some(folder.clone()),
                Job::NewFolder { parent, .. } | Job::RenameRemote { parent, .. } => {
                    Some(parent.clone())
                }
                _ => None,
            },
            Err(_) => None,
        };
        match ended {
            Ok(arrived) => item.state = State::Arrived(arrived),
            Err(error) => item.refused(error),
        }
        // Asked to stop, it asks nothing more.
        if stopping && matches!(item.state, State::Asking(_) | State::Waiting) {
            item.state = State::Stopped;
        }
        self.answer_for_all(id);
        changed
    }

    /// Answers a new question with what was chosen for all, when it offers it.
    fn answer_for_all(&mut self, id: u64) {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        let State::Asking(question) = item.state else {
            return;
        };
        let chosen = self
            .for_all
            .iter()
            .rev()
            .find(|(batch, sort, _)| (*batch, *sort) == (item.batch, question.sort()));
        if let Some(&(_, _, choice)) = chosen
            && question.choices(item.sends()).contains(&choice)
        {
            item.apply(choice);
        }
    }

    /// Takes the answer of the user to what a transfer asks, for it alone or
    /// for all the files chosen with it that ask the same.
    pub fn answer(&mut self, id: u64, choice: Choice, for_all: bool) {
        let Some(item) = self.item(id) else {
            return;
        };
        let State::Asking(question) = item.state else {
            return;
        };
        if !question.choices(item.sends()).contains(&choice) {
            return;
        }
        let batch = item.batch;
        item.apply(choice);
        if !for_all {
            return;
        }
        self.for_all.push((batch, question.sort(), choice));
        let others: Vec<u64> = self.items.iter().map(|item| item.id).collect();
        for other in others {
            self.answer_for_all(other);
        }
    }

    /// Stops a transfer. Says whether the session is to be told: it then says
    /// when the transfer stopped.
    pub fn stop(&mut self, id: u64) -> bool {
        let Some(item) = self.item(id) else {
            return false;
        };
        match &mut item.state {
            State::Waiting | State::Asking(_) => {
                item.state = State::Stopped;
                false
            }
            State::Running { stopping, .. } => !std::mem::replace(stopping, true),
            _ => false,
        }
    }

    /// Has a transfer that did not arrive wait again, as first asked.
    pub fn retry(&mut self, id: u64) {
        if self.over {
            return;
        }
        let batch = self.batches + 1;
        let Some(item) = self.item(id) else {
            return;
        };
        if matches!(
            item.state,
            State::Failed(_) | State::Stopped | State::Skipped
        ) {
            // Tried alone: what was chosen for all does not hold any more.
            item.batch = batch;
            item.job = item.asked.clone();
            item.keeping = None;
            if let Some(run) = &mut item.tree {
                **run = Run::new(run.seed.clone());
            }
            item.state = item.fresh_state();
            self.batches = batch;
        }
    }

    /// Takes off the list what is over.
    pub fn clear(&mut self) {
        self.items.retain(|item| !item.state.ended());
    }

    /// Whether the transfer is not over: it runs, waits or asks.
    pub fn is_live(&self, id: u64) -> bool {
        self.items
            .iter()
            .any(|item| item.id == id && !item.state.ended())
    }

    /// Whether something on the list is over.
    pub fn has_ended(&self) -> bool {
        self.items.iter().any(|item| item.state.ended())
    }

    /// Ends what was not over: nothing runs without the session.
    pub fn session_ended(&mut self) {
        self.over = true;
        for item in &mut self.items {
            if item.state.ended() {
                continue;
            }
            let half = matches!(item.state, State::Running { .. })
                && matches!(
                    item.job,
                    Job::Send {
                        way: Way::InPlace,
                        ..
                    }
                );
            item.state = if half {
                let lost = UploadError::Server(crate::sftp::FilesError::Lost);
                State::Failed(TransferError::Send(UploadError::Incomplete(Box::new(lost))))
            } else {
                State::Cut
            };
        }
    }

    /// Whether something runs, waits or asks: it would be lost with the
    /// session.
    pub fn busy(&self) -> bool {
        self.items.iter().any(|item| !item.state.ended())
    }

    /// Whether a transfer waits for an answer.
    pub fn asking(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item.state, State::Asking(_)))
    }

    /// How many transfers are listed.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The transfer of that rank.
    pub fn row(&self, rank: usize, language: Language) -> Option<TransferRow> {
        let item = self.items.get(rank)?;
        let mut row = item.row(language);
        row.can_retry &= !self.over;
        row.grouped = if item.tree.is_some() {
            item.folder_is_grouped()
        } else {
            self.items.iter().any(|other| {
                other.batch == item.batch && other.id != item.id && !other.state.ended()
            })
        };
        Some(row)
    }
}
