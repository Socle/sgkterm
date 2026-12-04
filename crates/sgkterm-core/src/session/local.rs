// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A program of this computer behind a pseudo-terminal.

use std::{
    env,
    ffi::OsString,
    fmt,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::{Control, LOCAL_QUEUE, Session, SessionEnd, SessionEvent};
use crate::{
    bundle,
    shell_marks::{self, Due, Opening},
    terminal::TerminalSize,
};

const CHUNK: usize = 16 * 1024;
/// How long the last output of an ended program is awaited.
const DRAIN: Duration = Duration::from_millis(500);

/// A program to run in a terminal; by default, the login shell of the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalShell {
    program: Option<PathBuf>,
    arguments: Vec<OsString>,
    /// The folder for what makes the shell signal its commands, when asked to.
    signals: Option<PathBuf>,
}

impl LocalShell {
    /// The same, made to signal its commands when it is a shell that can: zsh
    /// by a file of SGKterm in `folder`, read first; bash by a line typed once
    /// it starts.
    pub fn signalling_commands(mut self, folder: impl Into<PathBuf>) -> Self {
        self.signals = Some(folder.into());
        self
    }

    /// A given program with its arguments.
    pub fn command<A: Into<OsString>>(
        program: impl Into<PathBuf>,
        arguments: impl IntoIterator<Item = A>,
    ) -> Self {
        Self {
            program: Some(program.into()),
            arguments: arguments.into_iter().map(Into::into).collect(),
            signals: None,
        }
    }
}

/// Why no program could be started.
#[derive(Debug)]
pub struct SpawnError(String);

impl fmt::Display for SpawnError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SpawnError {}

fn failed(error: impl fmt::Display) -> SpawnError {
    // `{:#}` keeps the chain of causes of the library's errors.
    SpawnError(format!("{error:#}"))
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.columns,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn command(shell: &LocalShell) -> CommandBuilder {
    let mut command = match &shell.program {
        Some(program) => {
            let mut command = CommandBuilder::new(program);
            command.args(&shell.arguments);
            command
        }
        None => CommandBuilder::new_default_prog(),
    };
    // What a bundled application changed for itself is not for the user's
    // programs.
    for (name, value) in bundle::restored(|name| env::var(name).ok()) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        }
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "SGKterm");
    command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // An application started from the desktop may have no locale at all, and
    // programs would then refuse non ASCII text.
    let has_locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .any(|name| command.get_env(name).is_some());
    if !has_locale {
        let utf8 = if cfg!(target_os = "macos") {
            "UTF-8"
        } else {
            "C.UTF-8"
        };
        command.env("LC_CTYPE", utf8);
    }
    command
}

struct Local {
    input: mpsc::Sender<Vec<u8>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    ended: Arc<AtomicBool>,
}

impl Control for Local {
    fn write(&self, bytes: Vec<u8>) {
        // The writer is gone only once the program is.
        let _ = self.input.send(bytes);
    }

    fn resize(&self, size: TerminalSize) {
        let master = self.master.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = master.resize(pty_size(size));
    }

    fn close(&self) {
        // Once reaped, its process number may belong to another program.
        if !self.ended.load(Ordering::SeqCst) {
            let mut killer = self.killer.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = killer.kill();
        }
    }
}

/// Passes the output on while the shell is made to signal its commands, then
/// as long as there is some.
fn open_signals(
    heard: &mpsc::Receiver<Vec<u8>>,
    typing: mpsc::Sender<Vec<u8>>,
    events: &async_channel::Sender<SessionEvent>,
) {
    let show = |bytes: Vec<u8>| {
        bytes.is_empty() || events.send_blocking(SessionEvent::Output(bytes)).is_ok()
    };
    let mut opening = Opening::new(Instant::now());
    // Dropped once done, which lets the user's typing through.
    let mut typing = Some(typing);
    loop {
        let shown = match opening.deadline() {
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                match heard.recv_timeout(left) {
                    Ok(bytes) => opening.output(bytes, Instant::now()),
                    Err(mpsc::RecvTimeoutError::Timeout) => match opening.due(Instant::now()) {
                        Due::Type => {
                            if let Some(typing) = &typing {
                                let line = format!("{}\r", shell_marks::LINE);
                                let _ = typing.send(line.into_bytes());
                            }
                            Vec::new()
                        }
                        Due::Show(held) => held,
                        Due::Nothing => Vec::new(),
                    },
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            None => match heard.recv() {
                Ok(bytes) => bytes,
                Err(_) => return,
            },
        };
        if opening.done() {
            typing = None;
        }
        if !show(shown) {
            return;
        }
    }
}

/// Starts a program in a new pseudo-terminal.
pub fn spawn_local(shell: &LocalShell, size: TerminalSize) -> Result<Session, SpawnError> {
    let pair = native_pty_system()
        .openpty(pty_size(size))
        .map_err(failed)?;
    let program = match &shell.program {
        Some(program) => Some(program.to_string_lossy().into_owned()),
        None => env::var("SHELL").ok(),
    };
    let wanted = shell.signals.as_deref().zip(program);
    let wanted = wanted.filter(|(_, program)| shell_marks::understood(program));
    let mut command = command(shell);
    let mut understood = wanted.is_some();
    if let Some((folder, program)) = wanted
        && program.trim().ends_with("zsh")
    {
        // Nothing is typed into zsh. Should the file not be written, it starts
        // as usual and signals nothing.
        understood = false;
        if shell_marks::write_zsh_start(folder).is_ok() {
            if let Some(theirs) = env::var_os("ZDOTDIR") {
                command.env(shell_marks::ZSH_THEIRS, theirs);
            }
            command.env("ZDOTDIR", folder);
        }
    }
    let mut child = pair.slave.spawn_command(command).map_err(failed)?;
    // Without this end open, the reader sees the end of the program.
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(failed)?;
    let mut writer = pair.master.take_writer().map_err(failed)?;

    let (events, received) = async_channel::bounded(LOCAL_QUEUE);
    let (input, typed) = mpsc::channel::<Vec<u8>>();
    // What is typed first, ahead of the user; closed once the opening is over.
    let (opening, opened) = mpsc::channel::<Vec<u8>>();
    let (drained, all_read) = mpsc::channel::<()>();
    let ended = Arc::new(AtomicBool::new(false));
    let closed = Arc::new(AtomicBool::new(false));
    let killer = child.clone_killer();

    // Where the output goes: through the opening of the signals, or directly.
    let (heard, hearing) = mpsc::channel::<Vec<u8>>();
    if understood {
        thread::Builder::new()
            .name("pty-open".to_owned())
            .spawn({
                let events = events.clone();
                let drained = drained.clone();
                move || {
                    open_signals(&hearing, opening, &events);
                    let _ = drained.send(());
                }
            })
            .map_err(failed)?;
    } else {
        drop(opening);
    }

    thread::Builder::new()
        .name("pty-read".to_owned())
        .spawn({
            let events = events.clone();
            let closed = Arc::clone(&closed);
            move || {
                let mut buffer = vec![0; CHUNK];
                // Reading fails once every program has left the terminal.
                while let Ok(length @ 1..) = reader.read(&mut buffer) {
                    let bytes = buffer[..length].to_vec();
                    if closed.load(Ordering::SeqCst) {
                        break;
                    }
                    let sent = if understood {
                        heard.send(bytes).is_ok()
                    } else {
                        events.send_blocking(SessionEvent::Output(bytes)).is_ok()
                    };
                    if !sent {
                        break;
                    }
                }
                if !understood {
                    let _ = drained.send(());
                }
            }
        })
        .map_err(failed)?;

    thread::Builder::new()
        .name("pty-write".to_owned())
        .spawn(move || {
            for bytes in opened {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    return;
                }
            }
            for bytes in typed {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        })
        .map_err(failed)?;

    thread::Builder::new()
        .name("pty-wait".to_owned())
        .spawn({
            let ended = Arc::clone(&ended);
            move || {
                let status = child.wait();
                ended.store(true, Ordering::SeqCst);
                // A program left in the background may hold the terminal open.
                let _ = all_read.recv_timeout(DRAIN);
                closed.store(true, Ordering::SeqCst);
                let status = status
                    .ok()
                    .filter(|status| status.signal().is_none())
                    .map(|status| status.exit_code());
                let _ = events.send_blocking(SessionEvent::Closed(SessionEnd::Exited(status)));
            }
        })
        .map_err(failed)?;

    Ok(Session::new(
        received,
        Box::new(Local {
            input,
            master: Mutex::new(pair.master),
            killer: Mutex::new(killer),
            ended,
        }),
    ))
}
