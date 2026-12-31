// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an agent asked and the user has yet to answer, and what became of it.
//! Nothing here acts: each answer is a gesture of the user.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// How long a request waits for its answer.
pub const LIFE: Duration = Duration::from_secs(300);
/// The requests remembered.
const KEPT: usize = 200;

/// What is asked. A pane is known by its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// One command, or a plan of several run one at a time.
    Commands {
        /// The pane.
        pane: u32,
        /// Its commands.
        commands: Vec<String>,
    },
    /// To stop what runs in panes, as Ctrl+C does.
    Interrupt {
        /// The panes.
        panes: Vec<u32>,
    },
    /// One command for several panes at once.
    Group {
        /// The panes.
        panes: Vec<u32>,
        /// The command.
        command: String,
    },
    /// To read a file of the server of a pane.
    Read {
        /// The pane.
        pane: u32,
        /// The file.
        path: String,
    },
    /// A new content for such a file.
    File {
        /// The pane.
        pane: u32,
        /// The file.
        path: String,
        /// What it would become.
        content: String,
    },
    /// To open a server, which the user picks.
    Open {
        /// The servers, tags or folders, as the agent names them.
        servers: Vec<String>,
    },
}

impl What {
    /// The panes it is about.
    pub fn panes(&self) -> &[u32] {
        match self {
            Self::Commands { pane, .. } | Self::Read { pane, .. } | Self::File { pane, .. } => {
                std::slice::from_ref(pane)
            }
            Self::Group { panes, .. } | Self::Interrupt { panes } => panes,
            Self::Open { .. } => &[],
        }
    }

    /// Whether it does nothing but leave the shell: `exit` alone, which runs
    /// without a click even where the user trusted nothing.
    pub fn leaves(&self) -> bool {
        let command = match self {
            Self::Commands { commands, .. } => match commands.as_slice() {
                [command] => command,
                _ => return false,
            },
            Self::Group { command, .. } => command,
            _ => return false,
        };
        command.trim() == "exit"
    }
}

/// Where a request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Waiting for the user.
    Pending,
    /// The command was put at the prompt.
    Inserted,
    /// It was sent.
    Executed,
    /// What was asked was given or done.
    Accepted,
    /// The user would not.
    Refused,
    /// The user would, and it could not be done.
    Failed,
    /// Nobody answered in time.
    Expired,
    /// A later request took its place.
    Replaced,
}

/// A request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Its number.
    pub id: u64,
    /// What is asked.
    pub what: What,
    /// Why the agent asks, as it says.
    pub reason: String,
    /// Where it stands.
    pub state: State,
    /// The commands of a plan already answered.
    pub done: usize,
    /// Whether it took the place of one still waiting.
    pub replaces: bool,
    /// Whether it ran without a click, the user having said so for its panes.
    pub unattended: bool,
    since: Instant,
}

impl Proposal {
    /// Whether it just took the place of another, when a click may still have
    /// been aimed at that one.
    pub fn settling(&self, now: Instant) -> bool {
        self.replaces && now.saturating_duration_since(self.since) < SETTLE
    }

    /// The command waiting for an answer.
    pub fn next_command(&self) -> Option<&str> {
        match &self.what {
            What::Commands { commands, .. } => commands.get(self.done).map(String::as_str),
            What::Group { command, .. } => Some(command),
            _ => None,
        }
    }
}

/// How long after a replacement clicks are not taken.
const SETTLE: Duration = Duration::from_secs(1);

/// The requests of agents.
#[derive(Debug, Default)]
pub struct Proposals {
    all: VecDeque<Proposal>,
    last: u64,
}

impl Proposals {
    /// Takes a request. One waits on a pane and one to open servers: the
    /// latest takes the place of the former.
    pub fn add(&mut self, what: What, reason: String, now: Instant) -> u64 {
        self.expire(now);
        let mut replaces = false;
        for other in &mut self.all {
            let same = other
                .what
                .panes()
                .iter()
                .any(|pane| what.panes().contains(pane))
                || (matches!(what, What::Open { .. }) && matches!(other.what, What::Open { .. }));
            if other.state == State::Pending && same {
                other.state = State::Replaced;
                replaces = true;
            }
        }
        self.last += 1;
        if self.all.len() == KEPT {
            self.all.pop_front();
        }
        self.all.push_back(Proposal {
            id: self.last,
            what,
            reason,
            state: State::Pending,
            done: 0,
            replaces,
            unattended: false,
            since: now,
        });
        self.last
    }

    /// The request of a number.
    pub fn get(&self, id: u64) -> Option<&Proposal> {
        self.all.iter().find(|proposal| proposal.id == id)
    }

    /// The request waiting on a pane.
    pub fn pending(&self, pane: u32) -> Option<&Proposal> {
        self.all.iter().find(|proposal| {
            proposal.state == State::Pending && proposal.what.panes().contains(&pane)
        })
    }

    /// The request to open a server waiting.
    pub fn pending_open(&self) -> Option<&Proposal> {
        self.all.iter().find(|proposal| {
            proposal.state == State::Pending && matches!(proposal.what, What::Open { .. })
        })
    }

    /// Records that a request is run without a click.
    pub fn mark_unattended(&mut self, id: u64) {
        if let Some(found) = self.all.iter_mut().find(|proposal| proposal.id == id) {
            found.unattended = true;
        }
    }

    /// Ends a request.
    pub fn settle(&mut self, id: u64, state: State) {
        if let Some(found) = self.all.iter_mut().find(|proposal| proposal.id == id)
            && found.state == State::Pending
        {
            found.state = state;
        }
    }

    /// Answers one command of a plan; the next one waits, unless the plan is
    /// over or was not run.
    pub fn step(&mut self, id: u64, state: State) {
        let now = Instant::now();
        let Some(found) = self.all.iter_mut().find(|proposal| proposal.id == id) else {
            return;
        };
        let more = matches!(
            &found.what,
            What::Commands { commands, .. } if found.done + 1 < commands.len()
        );
        found.done += 1;
        if more && matches!(state, State::Executed | State::Inserted) {
            found.since = now;
        } else {
            found.state = state;
        }
    }

    /// Ends the requests nobody answered in time.
    pub fn expire(&mut self, now: Instant) {
        for proposal in &mut self.all {
            if proposal.state == State::Pending && now.duration_since(proposal.since) > LIFE {
                proposal.state = State::Expired;
            }
        }
    }

    /// Ends what waits on a pane no longer shared.
    pub fn withdraw(&mut self, pane: u32) {
        for proposal in &mut self.all {
            if proposal.state == State::Pending && proposal.what.panes().contains(&pane) {
                proposal.state = State::Expired;
            }
        }
    }

    /// The requests remembered.
    pub fn kept(&self) -> usize {
        self.all.len()
    }

    /// The requests remembered, the oldest first.
    pub fn all(&self) -> impl Iterator<Item = &Proposal> {
        self.all.iter()
    }
}
