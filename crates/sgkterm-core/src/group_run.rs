// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One command run on several servers, the results gathered.
//!
//! The command runs on a channel of its own on each server, without a
//! terminal: what a server writes is kept, bounded, and shown as text. The
//! servers marked sensitive wait for a confirmation that names them.

use crate::{
    i18n::Language,
    ssh::{printable, reads_as_text},
};

/// Servers that run the command together; the others wait their turn.
pub const MOST_PARALLEL: usize = 4;
/// The most servers a command is run on at once.
pub const MOST_AT_ONCE: usize = 50;
/// What is kept of the output of one server, in bytes.
pub const LARGEST_OUTPUT: usize = 64 * 1024;
/// The longest command, in characters.
const LONGEST_COMMAND: usize = 4096;

/// A server the command is run on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// How to open it, as the user writes it.
    pub name: String,
    /// Whether it asks to be confirmed before it takes part.
    pub sensitive: bool,
}

/// Why a command is not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing was written.
    NoCommand,
    /// It is not one line of text.
    BadCommand,
    /// No server was chosen.
    NoServer,
    /// More servers than a command is run on at once.
    TooMany,
}

/// Where a server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Its turn has not come.
    Waiting,
    /// The command runs.
    Running,
    /// The command ended, with this code unless a signal ended it.
    Done {
        /// The exit status.
        code: Option<u32>,
    },
    /// The server could not run it, for this reason.
    Failed(String),
    /// It was never started, the run having been stopped.
    Stopped,
}

/// What the interface shows of a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The server.
    pub name: String,
    /// Where it stands.
    pub status: Status,
    /// That, in words.
    pub said: String,
    /// What it wrote, safe to show.
    pub output: String,
    /// Whether more was written than is kept.
    pub cut: bool,
    /// Whether something went wrong there.
    pub problem: bool,
}

#[derive(Debug, Clone)]
struct Slot {
    member: Member,
    status: Status,
    output: Vec<u8>,
    cut: bool,
    asked: Option<String>,
}

/// A command and the servers it is run on.
#[derive(Debug, Clone)]
pub struct GroupRun {
    command: String,
    slots: Vec<Slot>,
    confirmed: bool,
    stopped: bool,
}

impl GroupRun {
    /// Prepares a command on servers, or says why it cannot be.
    pub fn new(command: &str, members: Vec<Member>) -> Result<Self, Refusal> {
        if command.chars().any(char::is_control) || command.chars().count() > LONGEST_COMMAND {
            return Err(Refusal::BadCommand);
        }
        let command = command.trim();
        if command.is_empty() {
            return Err(Refusal::NoCommand);
        }
        if members.is_empty() {
            return Err(Refusal::NoServer);
        }
        if members.len() > MOST_AT_ONCE {
            return Err(Refusal::TooMany);
        }
        let confirmed = !members.iter().any(|member| member.sensitive);
        Ok(Self {
            command: command.to_owned(),
            slots: members
                .into_iter()
                .map(|member| Slot {
                    member,
                    status: Status::Waiting,
                    output: Vec::new(),
                    cut: false,
                    asked: None,
                })
                .collect(),
            confirmed,
            stopped: false,
        })
    }

    /// The command.
    pub fn command(&self) -> &str {
        &self.command
    }

    /// The servers that ask to be confirmed, while they are not.
    pub fn to_confirm(&self) -> Vec<&str> {
        if self.confirmed {
            return Vec::new();
        }
        self.slots
            .iter()
            .filter(|slot| slot.member.sensitive)
            .map(|slot| slot.member.name.as_str())
            .collect()
    }

    /// The user confirmed the sensitive servers.
    pub fn confirm(&mut self) {
        self.confirmed = true;
    }

    /// The servers to start now, within the number that run together.
    pub fn to_start(&mut self) -> Vec<usize> {
        if !self.confirmed || self.stopped {
            return Vec::new();
        }
        let running = self
            .slots
            .iter()
            .filter(|slot| slot.status == Status::Running)
            .count();
        let room = MOST_PARALLEL.saturating_sub(running);
        let mut started = Vec::new();
        for (rank, slot) in self.slots.iter_mut().enumerate() {
            if started.len() == room {
                break;
            }
            if slot.status == Status::Waiting {
                slot.status = Status::Running;
                started.push(rank);
            }
        }
        started
    }

    /// Keeps what a server wrote, up to the limit.
    pub fn output(&mut self, rank: usize, bytes: &[u8]) {
        let Some(slot) = self.slots.get_mut(rank) else {
            return;
        };
        let room = LARGEST_OUTPUT.saturating_sub(slot.output.len());
        if bytes.len() > room {
            slot.cut = true;
        }
        slot.output
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    /// Keeps a question the server asked, which nobody answers.
    pub fn asked(&mut self, rank: usize, question: String) {
        if let Some(slot) = self.slots.get_mut(rank) {
            slot.asked = Some(question);
        }
    }

    /// A server ended: with its exit status, or why it could not run.
    pub fn ended(&mut self, rank: usize, result: Result<Option<u32>, String>) {
        let Some(slot) = self.slots.get_mut(rank) else {
            return;
        };
        slot.status = match result {
            Ok(code) => Status::Done { code },
            Err(reason) => Status::Failed(reason),
        };
    }

    /// Stops the run: those that wait never start. Tells those that run, which
    /// are to be closed.
    pub fn stop(&mut self) -> Vec<usize> {
        self.stopped = true;
        let mut running = Vec::new();
        for (rank, slot) in self.slots.iter_mut().enumerate() {
            match slot.status {
                Status::Waiting => slot.status = Status::Stopped,
                Status::Running => running.push(rank),
                _ => {}
            }
        }
        running
    }

    /// Whether every server is over.
    pub fn finished(&self) -> bool {
        self.slots
            .iter()
            .all(|slot| !matches!(slot.status, Status::Waiting | Status::Running))
    }

    /// Whether the run was stopped.
    pub fn was_stopped(&self) -> bool {
        self.stopped
    }

    /// What to show of each server.
    pub fn rows(&self, language: Language) -> Vec<Row> {
        self.slots
            .iter()
            .map(|slot| {
                let problem = match &slot.status {
                    Status::Done { code } => *code != Some(0),
                    Status::Failed(_) => true,
                    _ => false,
                };
                Row {
                    name: slot.member.name.clone(),
                    status: slot.status.clone(),
                    said: language.group_status(&slot.status, slot.asked.as_deref()),
                    output: readable(&slot.output),
                    cut: slot.cut,
                    problem,
                }
            })
            .collect()
    }

    /// The results gathered in one text, to keep or to copy.
    pub fn report(&self, language: Language) -> String {
        let mut text = format!("$ {}\n", self.command);
        for row in self.rows(language) {
            text.push_str(&format!("\n=== {} — {}\n", printable(&row.name), row.said));
            text.push_str(&row.output);
            if !row.output.is_empty() && !row.output.ends_with('\n') {
                text.push('\n');
            }
            if row.cut {
                text.push_str(&language.group_cut());
                text.push('\n');
            }
        }
        text
    }
}

/// What a server wrote, as text that obeys nobody: line ends kept, tabs kept,
/// every other control character and every reversal of reading dropped.
fn readable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|&c| (c == '\n' || c == '\t' || !c.is_control()) && reads_as_text(c))
        .collect()
}
