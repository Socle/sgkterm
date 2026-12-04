// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Copying a file of a server into a folder of the same server.
//!
//! As a file sent, it is written under another name and takes its own once
//! whole, and nothing there is replaced unless chosen. A copy cut short leaves
//! nothing: it is cheap to make again.

use futures_util::stream::{FuturesOrdered, StreamExt};
use russh_sftp::protocol::{FileAttributes, OpenFlags, SftpHandle};
use tokio::time::timeout;

use super::{
    CHUNK, CLOSING, Files, FilesError, Kind, by, inside, is_a_place, is_end, names_a_file,
    upload::{
        ORDINARY, OWNER_ONLY, OWNER_WRITES, Target, UploadError, Uploaded, Way, part_named,
        replaceable, rights,
    },
};
use std::ops::ControlFlow;

/// The bytes a server is asked to copy by itself at once: it tells how far it is
/// between two.
const PIECE: u64 = 16 * 1024 * 1024;
/// The bytes read, then written, before the progress is told, where the server
/// does not copy by itself.
const WINDOW: u64 = 32 * CHUNK as u64;

/// A file of the server to copy, and what was chosen about it.
#[derive(Debug, Clone, Copy)]
pub struct Copy<'a> {
    /// Its path on the server.
    pub from: &'a [u8],
    /// The folder of the server it goes in: an absolute path.
    pub folder: &'a [u8],
    /// Its name there.
    pub name: &'a [u8],
    /// What is to become of what bears that name: [`Way::New`] or
    /// [`Way::Rename`]. A copy is never written over a file in place.
    pub way: Way,
    /// Whether what an earlier copy left is to be dropped.
    pub restart: bool,
}

impl Files {
    /// Copies a file. `progress` is told the bytes copied and those to copy,
    /// before anything is asked of the server and after each piece, and may stop
    /// it. The server copies by itself when it can; otherwise the bytes come here
    /// and go back.
    pub async fn copy(
        &self,
        copy: Copy<'_>,
        mut progress: impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<Uploaded, UploadError> {
        let named = names_a_file(copy.name) && !matches!(copy.name, b"." | b"..");
        if !named || !is_a_place(copy.folder) || !is_a_place(copy.from) {
            return Err(UploadError::Name);
        }
        let found = by(self.deadline(), self.session.stat(copy.from))
            .await?
            .attrs;
        if Kind::of(found.permissions) != Kind::File {
            return Err(UploadError::NotAFile);
        }
        let Some(size) = found.size else {
            let why = "the server does not say the size of the file";
            return Err(FilesError::Unreadable(why.to_owned()).into());
        };
        if progress(0, size).is_break() {
            return Err(UploadError::Stopped);
        }
        let ordinary = (found.permissions.unwrap_or(0o644) & ORDINARY) | OWNER_WRITES;
        let part = part_named(copy.name, size, found.mtime.unwrap_or_default());
        let target = Target {
            path: inside(copy.folder, copy.name),
            part: inside(copy.folder, &part),
        };
        let replaces = match self.borne(&target.path).await? {
            None => false,
            Some(there) => {
                let kind = Kind::of(there.permissions);
                if copy.way != Way::Rename || !self.renames || !replaceable(kind) {
                    let present = self.present(&target, there).await?;
                    return Err(UploadError::Taken(present));
                }
                true
            }
        };
        if self.borne(&target.part).await?.is_some() {
            if !copy.restart {
                return Err(UploadError::Partial);
            }
            by(self.deadline(), self.session.remove(target.part.as_slice())).await?;
        }
        // The rights of the file replaced are those the new one takes, once whole.
        let old = if replaces {
            let found = self.led_to(&target.path).await?;
            found.and_then(|found| found.permissions)
        } else {
            None
        };

        let opening = self
            .session
            .open(copy.from, OpenFlags::READ, FileAttributes::empty());
        let source = by(self.deadline(), opening).await?.handle;
        let new = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        let created = if replaces { OWNER_ONLY } else { ordinary };
        let opening = self
            .session
            .open(target.part.as_slice(), new, rights(created));
        let copied = match by(self.deadline(), opening).await {
            Ok(opened) => {
                let copy_to = opened.handle;
                let done = self
                    .duplicate(source.clone(), copy_to.clone(), size, &mut progress)
                    .await;
                let ready = async {
                    done?;
                    self.holds(copy_to.clone(), size).await?;
                    if replaces {
                        let kept = old.map_or(ordinary, |old| old & ORDINARY);
                        let giving = self.session.fsetstat(copy_to.clone(), rights(kept));
                        by(self.deadline(), giving).await?;
                    }
                    self.flush(copy_to.clone()).await?;
                    by(self.deadline(), self.session.close(copy_to.clone())).await?;
                    Ok::<(), UploadError>(())
                }
                .await;
                if ready.is_err() {
                    let _ = timeout(CLOSING, self.session.close(copy_to)).await;
                    // What is cut short is no copy: it is not kept.
                    let removing = self.session.remove(target.part.as_slice());
                    let _ = timeout(CLOSING, removing).await;
                }
                ready
            }
            Err(error) => Err(FilesError::from(error).into()),
        };
        let _ = timeout(CLOSING, self.session.close(source)).await;
        copied?;

        let renamed = if replaces {
            let renaming = self
                .session
                .posix_rename(target.part.as_slice(), target.path.as_slice());
            by(self.deadline(), renaming).await
        } else {
            // This renaming goes over nothing.
            let renaming = self
                .session
                .rename(target.part.as_slice(), target.path.as_slice());
            by(self.deadline(), renaming).await
        };
        if let Err(error) = renamed {
            let error = FilesError::from(error);
            let removing = self.session.remove(target.part.as_slice());
            let _ = timeout(CLOSING, removing).await;
            if !replaces
                && error != FilesError::Lost
                && let Some(there) = self.borne(&target.path).await?
            {
                let present = self.present(&target, there).await?;
                return Err(UploadError::Taken(present));
            }
            return Err(error.into());
        }
        let modified = self
            .led_to(&target.path)
            .await
            .ok()
            .flatten()
            .and_then(|found| found.mtime);
        Ok(Uploaded {
            path: target.path,
            bytes: size,
            changed: false,
            modified,
        })
    }

    /// Moves the bytes of a file into another, both opened on the server.
    async fn duplicate(
        &self,
        from: SftpHandle,
        to: SftpHandle,
        size: u64,
        progress: &mut impl FnMut(u64, u64) -> ControlFlow<()>,
    ) -> Result<(), UploadError> {
        let mut done = 0;
        while done < size {
            let piece = (size - done).min(if self.copies { PIECE } else { WINDOW });
            if self.copies {
                self.copy_by_the_server(&from, &to, done, piece).await?;
            } else {
                self.copy_through_here(&from, &to, done, piece).await?;
            }
            done += piece;
            if progress(done, size).is_break() && done < size {
                return Err(UploadError::Stopped);
            }
        }
        Ok(())
    }

    /// Has the server copy `length` bytes from `offset`, the same place in both.
    async fn copy_by_the_server(
        &self,
        from: &SftpHandle,
        to: &SftpHandle,
        offset: u64,
        length: u64,
    ) -> Result<(), UploadError> {
        let mut data = Vec::new();
        for (handle, numbers) in [(from, &[offset, length][..]), (to, &[offset][..])] {
            let name = handle.as_bytes();
            data.extend_from_slice(&(name.len() as u32).to_be_bytes());
            data.extend_from_slice(name);
            for number in numbers {
                data.extend_from_slice(&number.to_be_bytes());
            }
        }
        by(self.deadline(), self.session.extended("copy-data", data)).await?;
        Ok(())
    }

    /// Reads `length` bytes from `offset`, then writes them at the same place.
    async fn copy_through_here(
        &self,
        from: &SftpHandle,
        to: &SftpHandle,
        offset: u64,
        length: u64,
    ) -> Result<(), UploadError> {
        let mut reading = FuturesOrdered::new();
        let mut at = 0;
        while at < length {
            let asked = (length - at).min(u64::from(CHUNK));
            reading.push_back(self.read_full(from.clone(), offset + at, asked));
            at += asked;
        }
        let mut writing = FuturesOrdered::new();
        let mut at = offset;
        while let Some(data) = reading.next().await {
            let data = data?;
            let len = data.len() as u64;
            writing.push_back(self.session.write(to.clone(), at, data));
            at += len;
        }
        while let Some(written) = writing.next().await {
            written?;
        }
        Ok(())
    }

    /// Reads `length` bytes from `offset`, however the server cuts them; the file
    /// ending first is no copy.
    async fn read_full(
        &self,
        handle: SftpHandle,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, UploadError> {
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < length {
            let rest = length - bytes.len() as u64;
            let asked = u32::try_from(rest).map_or(CHUNK, |left| left.min(CHUNK));
            let reading = self
                .session
                .read(handle.clone(), offset + bytes.len() as u64, asked);
            match by(self.deadline(), reading).await {
                Ok(data) if !data.data.is_empty() && data.data.len() <= asked as usize => {
                    bytes.extend_from_slice(&data.data);
                }
                Ok(_) => return Err(UploadError::Shorter),
                Err(error) if is_end(&error) => return Err(UploadError::Shorter),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(bytes)
    }
}
