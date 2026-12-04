// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Editing a file of the server: it is fetched into a folder made for it,
//! opened with the program of the system, and written back each time the user
//! saves it, as long as the file of the server is still what was seen.

use std::path::{Path, PathBuf};

use crate::{
    sftp::{Expect, UploadError, Way},
    transfers::{News, TransferError, Transfers, local_name},
};

/// What a local file looks like: its size and its date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// Its size in bytes.
    pub size: u64,
    /// When it was last written, in an unit of the disk's choosing.
    pub modified: u64,
}

/// What happened to an edit, for the interface to act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The file is here: it is to be opened.
    Ready {
        /// The edit.
        edit: u64,
        /// Where the file is.
        local: PathBuf,
    },
    /// The file could not be fetched: there is no edit.
    Failed {
        /// The edit.
        edit: u64,
        /// The folder made for it, to be removed.
        folder: PathBuf,
    },
    /// The file was saved and the way to write it back is not chosen yet.
    AskWay {
        /// The edit.
        edit: u64,
    },
    /// What was saved is on the server.
    Saved {
        /// The edit.
        edit: u64,
    },
    /// What was saved is not on the server, and is kept where it is.
    NotSaved {
        /// The edit.
        edit: u64,
    },
}

/// What is left of an edit when it ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// The folder made for it.
    pub folder: PathBuf,
    /// Whether the copy is not on the server and must be kept.
    pub keep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Being fetched, as this transfer.
    Fetching(u64),
    /// Open, waiting for a save.
    Open,
    /// Being written back, as this transfer.
    Saving { transfer: u64, stamp: Stamp },
}

#[derive(Debug, Clone)]
struct Edit {
    id: u64,
    remote: Vec<u8>,
    folder: PathBuf,
    local: PathBuf,
    phase: Phase,
    way: Option<Way>,
    /// What the server held when last fetched or written.
    expect: Option<Expect>,
    /// The local file as last fetched or sent.
    sent: Option<Stamp>,
    /// The local file as last looked at, when it differs from `sent`.
    candidate: Option<Stamp>,
    /// Whether the way is being asked.
    asking: bool,
}

/// The files being edited.
#[derive(Debug, Default)]
pub struct Edits {
    items: Vec<Edit>,
    last: u64,
}

fn split(path: &[u8]) -> (&[u8], &[u8]) {
    match path.iter().rposition(|&byte| byte == b'/') {
        Some(0) => (b"/", &path[1..]),
        Some(at) => (&path[..at], &path[at + 1..]),
        None => (b"", path),
    }
}

impl Edits {
    /// Starts an edit: the file is fetched into `folder`. Tells its number.
    pub fn begin(&mut self, transfers: &mut Transfers, remote: Vec<u8>, folder: PathBuf) -> u64 {
        self.last += 1;
        let transfer = transfers.edit_fetch(remote.clone(), folder.clone());
        let local = folder.join(local_name(split(&remote).1));
        self.items.push(Edit {
            id: self.last,
            remote,
            folder,
            local,
            phase: Phase::Fetching(transfer),
            way: None,
            expect: None,
            sent: None,
            candidate: None,
            asking: false,
        });
        self.last
    }

    fn item(&mut self, id: u64) -> Option<&mut Edit> {
        self.items.iter_mut().find(|edit| edit.id == id)
    }

    /// Whether nothing is being edited.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether what was saved of the edit is not on the server.
    pub fn unsent(&self, id: u64) -> bool {
        self.items
            .iter()
            .find(|edit| edit.id == id)
            .is_some_and(|edit| edit.candidate.is_some() || edit.sent.is_none())
    }

    /// Takes what a transfer says, when it is one of an edit.
    pub fn told(
        &mut self,
        transfer: u64,
        news: &News,
        stamp_of: &dyn Fn(&Path) -> Option<Stamp>,
    ) -> Vec<Event> {
        let News::Ended(ended) = news else {
            return Vec::new();
        };
        let Some(at) = self.items.iter().position(|edit| match edit.phase {
            Phase::Fetching(id) | Phase::Saving { transfer: id, .. } => id == transfer,
            Phase::Open => false,
        }) else {
            return Vec::new();
        };
        let edit = &mut self.items[at];
        let id = edit.id;
        match (edit.phase, ended) {
            (Phase::Fetching(_), Ok(arrived)) => {
                let stamp = stamp_of(&edit.local);
                edit.sent = stamp;
                edit.expect = stamp.map(|stamp| Expect {
                    size: Some(stamp.size),
                    modified: arrived.modified,
                });
                edit.phase = Phase::Open;
                vec![Event::Ready {
                    edit: id,
                    local: edit.local.clone(),
                }]
            }
            (Phase::Fetching(_), Err(_)) => {
                let edit = self.items.remove(at);
                vec![Event::Failed {
                    edit: id,
                    folder: edit.folder,
                }]
            }
            (Phase::Saving { stamp, .. }, Ok(arrived)) => {
                edit.sent = Some(stamp);
                edit.expect = Some(Expect {
                    size: Some(stamp.size),
                    modified: arrived.modified,
                });
                edit.phase = Phase::Open;
                if edit.candidate == Some(stamp) {
                    edit.candidate = None;
                }
                vec![Event::Saved { edit: id }]
            }
            // The file changed there: the user is asked, the sending goes on.
            (Phase::Saving { .. }, Err(TransferError::Send(UploadError::Stale(_)))) => Vec::new(),
            (Phase::Saving { .. }, Err(_)) => {
                edit.phase = Phase::Open;
                vec![Event::NotSaved { edit: id }]
            }
            (Phase::Open, _) => Vec::new(),
        }
    }

    /// Looks at the local files: one saved and left alone is written back.
    pub fn poll(
        &mut self,
        transfers: &mut Transfers,
        stamp_of: &dyn Fn(&Path) -> Option<Stamp>,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        // A file whose fetching was given up is no edit.
        self.items.retain(|edit| match edit.phase {
            Phase::Fetching(transfer) if !transfers.is_live(transfer) => {
                events.push(Event::Failed {
                    edit: edit.id,
                    folder: edit.folder.clone(),
                });
                false
            }
            _ => true,
        });
        for edit in &mut self.items {
            match edit.phase {
                Phase::Fetching(_) => {}
                // A transfer that is gone, skipped or given up, wrote nothing.
                Phase::Saving { transfer, .. } => {
                    if !transfers.is_live(transfer) {
                        edit.phase = Phase::Open;
                        events.push(Event::NotSaved { edit: edit.id });
                    }
                }
                Phase::Open => {
                    let Some(seen) = stamp_of(&edit.local) else {
                        continue;
                    };
                    if Some(seen) == edit.sent {
                        edit.candidate = None;
                        continue;
                    }
                    // The same twice: the editor is done writing.
                    if edit.candidate != Some(seen) {
                        edit.candidate = Some(seen);
                        edit.asking = false;
                        continue;
                    }
                    if edit.asking {
                        continue;
                    }
                    match edit.way {
                        None => {
                            edit.asking = true;
                            events.push(Event::AskWay { edit: edit.id });
                        }
                        Some(way) => Self::send(edit, transfers, way, seen),
                    }
                }
            }
        }
        events
    }

    fn send(edit: &mut Edit, transfers: &mut Transfers, way: Way, stamp: Stamp) {
        let (folder, name) = split(&edit.remote);
        let transfer = transfers.edit_send(edit.local.clone(), folder, name, way, edit.expect);
        edit.phase = Phase::Saving { transfer, stamp };
    }

    /// Takes the way chosen to write the file back, or none to give up what
    /// was saved. A way chosen holds for the next saves of the edit.
    pub fn choose_way(&mut self, id: u64, way: Option<Way>, transfers: &mut Transfers) {
        let Some(edit) = self.item(id) else {
            return;
        };
        edit.asking = false;
        let Some(way) = way else {
            // Asked again at the next save, not at this one.
            return;
        };
        edit.way = Some(way);
        if let (Phase::Open, Some(stamp)) = (edit.phase, edit.candidate) {
            Self::send(edit, transfers, way, stamp);
        }
    }

    /// Ends an edit. Tells what is left of it.
    pub fn finish(&mut self, id: u64, stamp_of: &dyn Fn(&Path) -> Option<Stamp>) -> Ended {
        let at = self.items.iter().position(|edit| edit.id == id);
        let Some(at) = at else {
            return Ended {
                folder: PathBuf::new(),
                keep: false,
            };
        };
        let edit = self.items.remove(at);
        let now = stamp_of(&edit.local);
        Ended {
            keep: now.is_some() && now != edit.sent,
            folder: edit.folder,
        }
    }

    /// The name of the file of an edit.
    pub fn name(&self, id: u64) -> Option<String> {
        let edit = self.items.iter().find(|edit| edit.id == id)?;
        Some(String::from_utf8_lossy(split(&edit.remote).1).into_owned())
    }

    /// The numbers of the edits.
    pub fn ids(&self) -> Vec<u64> {
        self.items.iter().map(|edit| edit.id).collect()
    }
}
