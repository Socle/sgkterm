// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Carrying the transfers of a session, one at a time, on a file channel of
//! their own: the folders are listed meanwhile.

use std::{
    ops::ControlFlow,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use russh::client::Handle;
use tokio::sync::{mpsc, watch};

use super::client::{Asker, Verifier, open_files};
use crate::{
    session::SessionEvent,
    sftp::{
        Copy, Fetch, FetchError, Files, FilesError, FolderError, RemoveError, TreeBounds, Upload,
        UploadError, make_disk_folder, walk_disk,
    },
    transfers::{Arrived, Job, Marker, News, Order, TransferError},
};

/// How often the advance of a transfer is told.
const TOLD: Duration = Duration::from_millis(100);

/// The transfers asked of a session, and the one it is asked to stop.
pub(super) struct Asked {
    pub(super) orders: mpsc::UnboundedReceiver<(Order, Marker)>,
    pub(super) stopped: watch::Receiver<u64>,
}

/// The bytes written and those of the file, as last said and not told yet.
type Advance = Mutex<Option<(u64, u64)>>;

/// Carries what is asked until the session ends.
pub(super) async fn carry(handle: &Handle<Verifier>, asked: Asked, asker: &Asker, delay: Duration) {
    let Asked {
        mut orders,
        stopped,
    } = asked;
    let mut kept = None;
    while let Some((order, mark)) = orders.recv().await {
        let advance = Advance::default();
        let progress = |done, total| {
            *advance.lock().unwrap_or_else(PoisonError::into_inner) = Some((done, total));
            if *stopped.borrow() == order.id {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let work = one(handle, &mut kept, &order.job, &mark, progress, delay);
        let telling = async {
            loop {
                tokio::time::sleep(TOLD).await;
                let said = advance
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take();
                if let Some((done, total)) = said {
                    let news = News::Advanced { done, total };
                    let event = SessionEvent::Transfer { id: order.id, news };
                    // A session that is gone hears nothing.
                    let _ = asker.tell(event).await;
                }
            }
        };
        let news = tokio::select! {
            news = work => news,
            () = telling => continue,
        };
        let event = SessionEvent::Transfer { id: order.id, news };
        let _ = asker.tell(event).await;
    }
}

/// Whether a file channel is still of use after a transfer ended so: one whose
/// server went silent or spoke nonsense is not.
fn sound(error: &TransferError) -> bool {
    match error {
        TransferError::Fetch(FetchError::Server(error))
        | TransferError::Remove(RemoveError::Server(error))
        | TransferError::Folder(FolderError::Server(error)) => answered(error),
        TransferError::Send(error) => sent_soundly(error),
        TransferError::Fetch(_)
        | TransferError::Folder(_)
        | TransferError::Remove(_)
        | TransferError::Count(_)
        | TransferError::TooLarge => true,
    }
}

fn sent_soundly(error: &UploadError) -> bool {
    match error {
        UploadError::Server(error) => answered(error),
        UploadError::Incomplete(why) => sent_soundly(why),
        _ => true,
    }
}

fn answered(error: &FilesError) -> bool {
    matches!(
        error,
        FilesError::Missing | FilesError::Denied | FilesError::Refused(_)
    )
}

fn ended(result: Result<Arrived, TransferError>) -> News {
    News::Ended(result)
}

fn made() -> Arrived {
    Arrived {
        changed: false,
        modified: None,
    }
}

/// What is carried on this disk alone, which needs no channel.
fn on_this_disk(job: &Job, progress: &mut impl FnMut(u64, u64) -> ControlFlow<()>) -> Option<News> {
    match job {
        Job::CountDisk { from } => {
            let mut stopped = false;
            // The walk reads the disk: it takes a thread of its own for as long.
            let walked = tokio::task::block_in_place(|| {
                walk_disk(from, TreeBounds::default(), |found| {
                    let go_on = progress(found as u64, 0);
                    stopped |= go_on.is_break();
                    go_on
                })
            });
            Some(match walked {
                Ok(_) if stopped => ended(Err(TransferError::Send(UploadError::Stopped))),
                Ok(tree) => News::Counted(tree),
                Err(error) => ended(Err(TransferError::Count(error.to_string()))),
            })
        }
        Job::MakeDisk { parent, name } => Some(ended(
            make_disk_folder(parent, name)
                .map(|_| made())
                .map_err(TransferError::Folder),
        )),
        _ => None,
    }
}

/// Carries one transfer, on the file channel kept in `kept`, opened first when
/// there is none and a server is needed.
async fn one(
    handle: &Handle<Verifier>,
    kept: &mut Option<Files>,
    job: &Job,
    mark: &Marker,
    mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    delay: Duration,
) -> News {
    if let Some(news) = on_this_disk(job, &mut progress) {
        return news;
    }
    let files = match kept.take() {
        Some(files) => files,
        None => match open_files(handle, delay).await {
            Ok(files) => files,
            Err(error) => return ended(Err(unreachable_server(job, error))),
        },
    };
    let news = match job {
        Job::Fetch {
            from,
            folder,
            name,
            replace,
            restart,
            resume,
        } => {
            let fetch = Fetch {
                from,
                folder,
                name,
                replace: *replace,
                restart: *restart,
                resume: *resume,
                mark: mark.as_ref(),
            };
            let fetched = files.fetch(fetch, progress).await;
            ended(
                fetched
                    .map(|fetched| Arrived {
                        modified: fetched.modified,
                        changed: fetched.changed,
                    })
                    .map_err(TransferError::Fetch),
            )
        }
        Job::Send {
            from,
            folder,
            name,
            way,
            restart,
            resume,
            expect,
        } => {
            let upload = Upload {
                from,
                folder,
                name,
                way: *way,
                restart: *restart,
                resume: *resume,
                expect: *expect,
            };
            let sent = files.upload(upload, progress).await;
            ended(
                sent.map(|sent| Arrived {
                    modified: sent.modified,
                    changed: sent.changed,
                })
                .map_err(TransferError::Send),
            )
        }
        Job::CopyRemote {
            from,
            folder,
            name,
            way,
            restart,
        } => {
            let copy = Copy {
                from,
                folder,
                name,
                way: *way,
                restart: *restart,
            };
            let copied = files.copy(copy, progress).await;
            ended(copied.map(|_| made()).map_err(TransferError::Send))
        }
        Job::CountRemote { from } => {
            let mut stopped = false;
            let walked = files
                .walk(from, TreeBounds::default(), |found| {
                    let go_on = progress(found as u64, 0);
                    stopped |= go_on.is_break();
                    go_on
                })
                .await;
            match walked {
                Ok(_) if stopped => ended(Err(TransferError::Fetch(FetchError::Stopped))),
                Ok(tree) => News::Counted(tree),
                Err(error) => ended(Err(TransferError::Fetch(FetchError::Server(error)))),
            }
        }
        Job::CountForRemoval { parent, items } => {
            let mut stopped = false;
            let walked = files
                .walk_items_for_removal(parent, items, TreeBounds::default(), |found| {
                    let go_on = progress(found as u64, 0);
                    stopped |= go_on.is_break();
                    go_on
                })
                .await;
            match walked {
                Ok(_) if stopped => ended(Err(TransferError::Fetch(FetchError::Stopped))),
                Ok(tree) => News::Counted(tree),
                Err(error) => ended(Err(TransferError::Remove(RemoveError::Server(error)))),
            }
        }
        Job::RemoveFile { path } => ended(
            files
                .remove_file(path)
                .await
                .map(|()| made())
                .map_err(TransferError::Remove),
        ),
        Job::RemoveFolder { path } => ended(
            files
                .remove_folder(path)
                .await
                .map(|()| made())
                .map_err(TransferError::Remove),
        ),
        Job::NewFolder { parent, name } => ended(
            files
                .create_folder(parent, name)
                .await
                .map(|()| made())
                .map_err(TransferError::Folder),
        ),
        Job::RenameRemote {
            parent,
            name,
            new_name,
        } => ended(
            files
                .rename_in(parent, name, new_name)
                .await
                .map(|()| made())
                .map_err(TransferError::Folder),
        ),
        Job::MakeRemote { parent, name } => ended(
            files
                .make_folder(parent, name)
                .await
                .map(|()| made())
                .map_err(TransferError::Folder),
        ),
        // Carried above, on this disk.
        Job::CountDisk { .. } | Job::MakeDisk { .. } => {
            ended(Err(TransferError::Count(String::new())))
        }
    };
    let sound_still = match &news {
        News::Ended(Err(error)) => sound(error),
        _ => true,
    };
    if sound_still {
        *kept = Some(files);
    }
    news
}

/// Why a transfer cannot even start: no channel opens.
fn unreachable_server(job: &Job, error: FilesError) -> TransferError {
    match job {
        Job::Fetch { .. } | Job::CountRemote { .. } => {
            TransferError::Fetch(FetchError::Server(error))
        }
        Job::MakeRemote { .. } | Job::NewFolder { .. } | Job::RenameRemote { .. } => {
            TransferError::Folder(FolderError::Server(error))
        }
        Job::CopyRemote { .. } => TransferError::Send(UploadError::Server(error)),
        Job::CountForRemoval { .. } | Job::RemoveFile { .. } | Job::RemoveFolder { .. } => {
            TransferError::Remove(RemoveError::Server(error))
        }
        _ => TransferError::Send(UploadError::Server(error)),
    }
}
