// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Prototype: the panes shared with a client of the Model Context Protocol, and
//! the local socket it reads them by. Only in the edition made to be tried, and
//! only once a pane is shared.

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
};

use gpui::{App, Entity, Global, WeakEntity};
use sgkterm_core::{
    edition::Edition,
    mcp::{MAX_BYTES, Panes, answer},
};

use crate::{preferences, terminal_view::TerminalView};

const CLIENTS: usize = 4;

/// A line of a client, and where its reply goes.
type Request = (String, mpsc::Sender<Option<String>>);

#[derive(Default)]
struct Agents {
    panes: Vec<(u32, WeakEntity<TerminalView>)>,
    last: u32,
    listening: bool,
}

impl Global for Agents {}

/// Whether panes can be shared at all.
pub fn offered() -> bool {
    preferences::EDITION == Edition::Trial
}

pub fn is_shared(view: &Entity<TerminalView>, cx: &App) -> bool {
    let view = view.downgrade();
    cx.try_global::<Agents>()
        .is_some_and(|agents| agents.panes.iter().any(|(_, pane)| *pane == view))
}

/// Shares a pane, or stops sharing it.
pub fn toggle(view: &Entity<TerminalView>, cx: &mut App) {
    let shared = is_shared(view, cx);
    let view = view.downgrade();
    let agents = cx.default_global::<Agents>();
    agents.panes.retain(|(_, pane)| pane.upgrade().is_some());
    if shared {
        agents.panes.retain(|(_, pane)| *pane != view);
    } else {
        agents.last += 1;
        agents.panes.push((agents.last, view));
        if !agents.listening {
            let listening = listen(cx).is_ok();
            cx.default_global::<Agents>().listening = listening;
        }
    }
}

struct Views<'a>(&'a App);

impl Views<'_> {
    fn panes(&self) -> impl Iterator<Item = (u32, Entity<TerminalView>)> {
        self.0
            .try_global::<Agents>()
            .into_iter()
            .flat_map(|agents| &agents.panes)
            .filter_map(|(number, view)| Some((*number, view.upgrade()?)))
    }
}

impl Panes for Views<'_> {
    fn shared(&self) -> Vec<(u32, String)> {
        self.panes()
            .map(|(number, view)| (number, view.read(self.0).title().to_owned()))
            .collect()
    }

    fn read(&self, pane: u32, lines: usize) -> Option<String> {
        let (_, view) = self.panes().find(|(number, _)| *number == pane)?;
        Some(view.read(self.0).terminal.last_lines(lines))
    }
}

/// Opens the socket, in a folder only its user enters.
fn listen(cx: &mut App) -> io::Result<()> {
    let folder = preferences::folder()
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
        .join("mcp");
    fs::create_dir_all(&folder)?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    let socket = folder.join("sock");
    let listener = bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;

    let (requests, received) = async_channel::bounded::<Request>(CLIENTS);
    thread::spawn(move || {
        let clients = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming().flatten() {
            if clients.fetch_add(1, Ordering::SeqCst) >= CLIENTS {
                clients.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let (requests, clients) = (requests.clone(), clients.clone());
            thread::spawn(move || {
                let _ = serve(stream, &requests);
                clients.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    // The panes belong to the interface: they are read there.
    cx.spawn(async move |cx| {
        while let Ok((line, reply)) = received.recv().await {
            let answered = cx.update(|cx| answer(&line, &Views(cx)));
            let _ = reply.send(answered);
        }
    })
    .detach();
    Ok(())
}

/// Takes the place of a socket left by a run that ended, never of one in use.
fn bind(socket: &Path) -> io::Result<UnixListener> {
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AddrInUse));
    }
    let _ = fs::remove_file(socket);
    UnixListener::bind(socket)
}

fn serve(stream: UnixStream, requests: &async_channel::Sender<Request>) -> io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        // One byte past the bound tells that the line is too long.
        let limit = MAX_BYTES as u64 + 2;
        if (&mut reader).take(limit).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let whole = line.last() == Some(&b'\n');
        let text = String::from_utf8_lossy(&line).trim_end().to_owned();
        let (reply, answered) = mpsc::channel();
        if requests.send_blocking((text, reply)).is_err() {
            return Ok(());
        }
        if let Ok(Some(answered)) = answered.recv() {
            writer.write_all(answered.as_bytes())?;
            writer.write_all(b"\n")?;
        }
        if !whole {
            return Ok(());
        }
    }
}
