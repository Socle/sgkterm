// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A session: a program, on this computer or on a server, that a terminal talks
//! to.

use crate::{
    sftp::{FilesError, Listing},
    ssh::{Answer, KerberosFailure, Question, SshError},
    summary::Summary,
    terminal::TerminalSize,
    transfers::{Marker, News, Order},
};

mod batch;
mod local;

pub use batch::{BATCH_BYTES, Batch, gather};
pub use local::{LocalShell, SpawnError, spawn_local};

/// Output waiting to be read, in chunks. A program writing faster than its
/// terminal reads waits, so that memory stays bounded.
pub(crate) const QUEUE: usize = 32;

/// The same for a program of this computer, whose output macOS gives 1 KiB at a
/// time: enough pieces for a whole batch to wait.
const LOCAL_QUEUE: usize = BATCH_BYTES / 1024;

/// Something that happened in a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// The program wrote these bytes.
    Output(Vec<u8>),
    /// A connection advanced.
    Progress(Progress),
    /// The summary of the machine was read, on a channel of its own.
    Summary {
        /// What the server said, when it did.
        found: Option<Summary>,
        /// Whether the user asked for it, rather than a setting.
        asked: bool,
    },
    /// Another client is attached to the `tmux` session this one resumes in.
    TmuxShared,
    /// A folder of the server was listed, on a channel of its own.
    Folder {
        /// The folder asked for.
        folder: Vec<u8>,
        /// What it holds, or why that cannot be told.
        found: Result<Listing, FilesError>,
    },
    /// A transfer advanced or ended.
    Transfer {
        /// The transfer asked for.
        id: u64,
        /// What became of it.
        news: News,
    },
    /// A connection waits for the user.
    Question {
        /// What [`Session::answer`] must name.
        id: u64,
        /// The question.
        question: Question,
    },
    /// The session is over; nothing follows.
    Closed(SessionEnd),
}

/// Why a session is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEnd {
    /// The program ended, with its status unless a signal stopped it.
    Exited(Option<u32>),
    /// The connection failed or was lost.
    Failed(SshError),
}

impl SessionEnd {
    /// Whether the tab of the session has nothing left to show. `typed` says
    /// whether the user typed anything in it: a user who leaves a shell expects
    /// its tab to go, whatever status the last command left behind.
    pub fn closes_tab(&self, typed: bool) -> bool {
        match self {
            Self::Exited(Some(status)) => typed || *status == 0,
            Self::Exited(None) | Self::Failed(_) => false,
        }
    }
}

/// A step of a connection to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Reaching a server of the route.
    Connecting {
        /// The server.
        server: String,
    },
    /// Proving who the user is to it.
    Authenticating {
        /// The server.
        server: String,
    },
    /// The shell is open.
    Connected,
    /// The server may use the keys of the agent while the session lasts.
    AgentLent {
        /// The server.
        server: String,
    },
    /// The agent was to be lent, and none answers.
    NoAgentToLend {
        /// The server.
        server: String,
    },
    /// A step of a connection being diagnosed.
    Step(crate::ssh::Step),
    /// A secret could not be kept in the vault.
    SecretNotSaved,
    /// Another session is trying a kept password of the account.
    AwaitingAccount {
        /// The account name.
        account: String,
    },
    /// A tunnel forwards, on this port of this computer or of the server.
    Listening {
        /// The port.
        port: u16,
    },
    /// A tunnel could not reach a destination it was asked for.
    ForwardFailed {
        /// `host:port`.
        destination: String,
    },
    /// The kept password is not sent: one of the same account name was just
    /// refused.
    KeptPasswordHeld {
        /// The account name.
        account: String,
    },
    /// Kerberos did not open a server; other ways may follow.
    KerberosFailed {
        /// The server.
        server: String,
        /// Why.
        failure: KerberosFailure,
    },
}

/// How a session is driven. None of these calls blocks.
pub(crate) trait Control: Send + Sync {
    fn write(&self, bytes: Vec<u8>);
    fn resize(&self, size: TerminalSize);
    /// Only a server is asked what its machine is.
    fn summarize(&self) {}
    /// Only a server is asked for its files.
    fn list_folder(&self, _folder: Vec<u8>) {}
    /// Only a server takes or gives files.
    fn transfer(&self, _order: Order, _mark: Marker) {}
    fn stop_transfer(&self, _id: u64) {}
    /// Only a server resumed in `tmux` has a session to end.
    fn end_tmux_on_close(&self) {}
    /// Only connections ask questions.
    fn answer(&self, _id: u64, _answer: Answer) {}
    fn close(&self);
}

/// A running session. Dropping it closes it.
pub struct Session {
    events: async_channel::Receiver<SessionEvent>,
    control: Box<dyn Control>,
}

impl Session {
    pub(crate) fn new(
        events: async_channel::Receiver<SessionEvent>,
        control: Box<dyn Control>,
    ) -> Self {
        Self { events, control }
    }

    /// Has the `tmux` session of the server ended when this one is closed, if no
    /// other client is attached to it. Without a word of this, closing leaves
    /// it running on the server.
    pub fn end_tmux_on_close(&self) {
        self.control.end_tmux_on_close();
    }

    /// Answers a question of the session.
    pub fn answer(&self, id: u64, answer: Answer) {
        self.control.answer(id, answer);
    }

    /// What happens in the session, in order.
    pub fn events(&self) -> &async_channel::Receiver<SessionEvent> {
        &self.events
    }

    /// Sends bytes to the program.
    pub fn write(&self, bytes: Vec<u8>) {
        self.control.write(bytes);
    }

    /// Tells the program that its terminal changed size.
    pub fn resize(&self, size: TerminalSize) {
        self.control.resize(size);
    }

    /// Asks for the summary of the machine of a server session, which comes as
    /// an event.
    pub fn summarize(&self) {
        self.control.summarize();
    }

    /// Asks what a folder of the server of a server session holds, which comes
    /// as an event; folders are told in the order asked. A relative path starts
    /// from the folder the server puts the account in.
    pub fn list_folder(&self, folder: Vec<u8>) {
        self.control.list_folder(folder);
    }

    /// Asks a server session to carry a transfer, on a file channel other than
    /// that of the folders; what becomes of it comes as events. Transfers are
    /// carried one at a time, in the order asked. `mark` is put on a file
    /// fetched.
    pub fn transfer(&self, order: Order, mark: Marker) {
        self.control.transfer(order, mark);
    }

    /// Stops the transfer of that number when it is carried. Numbers start at 1.
    pub fn stop_transfer(&self, id: u64) {
        self.control.stop_transfer(id);
    }

    /// Asks the program to end.
    pub fn close(&self) {
        self.control.close();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.events.close();
        self.control.close();
    }
}
