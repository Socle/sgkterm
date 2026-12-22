// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of the files of a server, without its drawing: the folder it shows,
//! what it asks the server for, and how it tells the answers.

use std::{
    collections::BTreeSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    i18n::{Language, Text},
    sftp::{Entry, FilesError, Kind, Listing, inside},
    ssh::printable,
    terminal::{ShellAccounts, ShellFolder},
};

/// The folder the server puts the account in, as asked of it.
const HOME: &[u8] = b".";

/// A pane, as far as its files are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pane {
    /// Whether its session is that of a server.
    pub remote: bool,
    /// Whether that session reached its shell.
    pub connected: bool,
    /// Whether it is over.
    pub over: bool,
}

/// What the panel can show of the pane in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// No server: no pane, or a terminal of this computer.
    NoServer,
    /// The connection is not open yet.
    Waiting,
    /// Its files may be asked for; nothing is until the user does.
    Offered,
    /// Its files are shown.
    Browsing,
    /// The session ended.
    Over,
}

/// What the panel shows of `pane`, whose files were asked for or not.
pub fn standing(pane: Option<Pane>, browsing: bool) -> Standing {
    match pane.filter(|pane| pane.remote) {
        None => Standing::NoServer,
        Some(pane) if pane.over => Standing::Over,
        Some(pane) if !pane.connected => Standing::Waiting,
        Some(_) if browsing => Standing::Browsing,
        Some(_) => Standing::Offered,
    }
}

/// A move through the folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Into the folder chosen, or where the chosen link leads.
    Open,
    /// To the folder holding the one shown.
    Up,
    /// To the folder of the account.
    Home,
    /// The same folder, read anew.
    Refresh,
}

/// Something said above the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The words.
    pub text: String,
    /// Whether something went wrong.
    pub problem: bool,
}

/// Something done from the panel with its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    /// Go into the folder chosen.
    Open,
    /// Open the file chosen with a program of this machine, and write it back
    /// to the server each time it is saved.
    Edit,
    /// Fetch the file chosen into a folder of this disk.
    Fetch,
    /// Send files of this disk into the folder shown.
    Send,
    /// Send a folder of this disk, where files and folders cannot be chosen
    /// in one window.
    SendFolder,
    /// Remember the chosen file or folder, to put a copy in a folder.
    Copy,
    /// Put a copy of what was remembered in the folder shown.
    Paste,
    /// Give the chosen entry another name.
    Rename,
    /// Make a folder in the folder shown.
    NewFolder,
    /// Remove the chosen file or folder from the server, once confirmed.
    Remove,
    /// Read the folder anew.
    Refresh,
}

/// The menu for a system whose window takes files or folders, never both: the
/// sending of a folder has its own entry, after that of files.
#[must_use]
pub fn folders_apart(mut menu: Vec<FileEntry>, language: Language) -> Vec<FileEntry> {
    if let Some(send) = menu
        .iter()
        .position(|entry| entry.action == FileAction::Send)
    {
        menu.insert(
            send + 1,
            FileEntry {
                action: FileAction::SendFolder,
                label: language.text(Text::FilesSendFolder).to_owned(),
            },
        );
    }
    menu
}

/// An entry of the menu of a right click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// What it does.
    pub action: FileAction,
    /// Its words.
    pub label: String,
}

/// The button going to the folder of the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalButton {
    /// What it says when pointed at: where it goes, or why it goes nowhere.
    pub tip: String,
    /// The folder it goes to.
    pub folder: Option<Vec<u8>>,
}

/// A line saying under which account the terminal and the files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountLine {
    /// What it says.
    pub text: String,
    /// What it says when pointed at.
    pub tip: String,
    /// Whether the terminal is under another account than the files.
    pub differs: bool,
}

/// The line about the accounts, when the shell named one. The files are always
/// those of the account of the connection.
pub fn account_line(accounts: &ShellAccounts, language: Language) -> Option<AccountLine> {
    let login = printable(accounts.login.as_deref()?);
    let shell = printable(accounts.shell.as_deref().unwrap_or(&login));
    let differs = shell != login;
    Some(AccountLine {
        text: language.files_account(&login, &shell),
        tip: language.files_account_tip(&login, &shell),
        differs,
    })
}

/// The button going where the shell of a pane says it is.
pub fn terminal_button(shell: &ShellFolder, language: Language) -> TerminalButton {
    match shell {
        ShellFolder::Unsaid => TerminalButton {
            tip: language.text(Text::FilesTerminalUnsaid).to_owned(),
            folder: None,
        },
        ShellFolder::Elsewhere(machine) => TerminalButton {
            tip: language.files_terminal_elsewhere(&printable(machine)),
            folder: None,
        },
        ShellFolder::At(folder) => TerminalButton {
            tip: language.files_terminal_folder(&shown(folder)),
            folder: Some(folder.clone()),
        },
    }
}

/// A file as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    /// Its name, safe to show.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// Its size, for a file whose size is known.
    pub size: String,
    /// What else the server knows of it, said when pointed at.
    pub detail: String,
    /// Whether it is the chosen one.
    pub chosen: bool,
    /// Whether it may be entered.
    pub opens: bool,
}

/// The files of a server as browsed and chosen. Each folder asked for must be
/// asked of the server, and what it answers given to [`FileList::told`].
#[derive(Debug, Clone, Default)]
pub struct FileList {
    shown: Option<Listing>,
    /// The folder asked of the server and not told yet.
    awaited: Option<Vec<u8>>,
    /// The folder that could not be read, and why.
    problem: Option<(Vec<u8>, FilesError)>,
    /// The entry the cursor is on.
    selected: usize,
    /// Where a run chosen with the shift key began.
    anchor: usize,
    /// The names chosen besides, when several are: none when only the entry of
    /// the cursor is.
    marked: BTreeSet<Vec<u8>>,
    /// The name the choice goes to once the folder awaited is told.
    sought: Option<Vec<u8>>,
}

/// An entry chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    /// Its name, byte for byte.
    pub name: Vec<u8>,
    /// Its path on the server.
    pub path: Vec<u8>,
    /// What it is.
    pub kind: Kind,
}

impl FileList {
    /// A list awaiting the folder of the account, with what to ask for.
    pub fn new() -> (Self, Vec<u8>) {
        let list = Self {
            awaited: Some(HOME.to_vec()),
            ..Self::default()
        };
        (list, HOME.to_vec())
    }

    /// Takes what the server said of a folder. Only the last one asked for
    /// matters.
    pub fn told(&mut self, folder: &[u8], found: Result<Listing, FilesError>) {
        if self.awaited.as_deref() != Some(folder) {
            return;
        }
        self.awaited = None;
        let sought = self.sought.take();
        match found {
            Ok(listing) => {
                self.selected = sought
                    .and_then(|name| listing.entries.iter().position(|one| one.name == name))
                    .unwrap_or(0);
                self.anchor = self.selected;
                // What was chosen stays where it still is, in the same folder.
                let same = self
                    .shown
                    .as_ref()
                    .is_some_and(|old| old.folder == listing.folder);
                if same {
                    let names: BTreeSet<_> =
                        listing.entries.iter().map(|one| one.name.clone()).collect();
                    self.marked.retain(|name| names.contains(name));
                } else {
                    self.marked.clear();
                }
                self.shown = Some(listing);
            }
            // What is shown stays.
            Err(error) => self.problem = Some((folder.to_vec(), error)),
        }
    }

    /// Moves, and says which folder to ask the server for: none when there is
    /// nowhere to go, or when it is awaited already.
    pub fn go(&mut self, step: Step) -> Option<Vec<u8>> {
        let shown = self.shown.as_ref();
        let (folder, sought) = match step {
            Step::Open => {
                let listing = shown?;
                let entry = listing.entries.get(self.selected)?;
                if !opens(entry.kind) {
                    return None;
                }
                (inside(&listing.folder, &entry.name), None)
            }
            Step::Up => {
                let (above, left) = above(&shown?.folder)?;
                (above, Some(left))
            }
            Step::Home => (HOME.to_vec(), None),
            Step::Refresh => match shown {
                Some(listing) => {
                    let chosen = listing.entries.get(self.selected);
                    (listing.folder.clone(), chosen.map(|one| one.name.clone()))
                }
                None => (HOME.to_vec(), None),
            },
        };
        self.ask(folder, sought)
    }

    /// Moves to the folder given, and says which to ask the server for: none
    /// when it is awaited already.
    pub fn visit(&mut self, folder: Vec<u8>) -> Option<Vec<u8>> {
        let sought = self
            .shown
            .as_ref()
            .filter(|listing| listing.folder == folder)
            .and_then(|listing| listing.entries.get(self.selected))
            .map(|chosen| chosen.name.clone());
        self.ask(folder, sought)
    }

    fn ask(&mut self, folder: Vec<u8>, sought: Option<Vec<u8>>) -> Option<Vec<u8>> {
        if self.awaited.as_ref() == Some(&folder) {
            return None;
        }
        self.problem = None;
        self.sought = sought;
        self.awaited = Some(folder.clone());
        Some(folder)
    }

    /// Whether a folder is awaited.
    pub fn awaiting(&self) -> bool {
        self.awaited.is_some()
    }

    /// The folder shown, safe to show.
    pub fn path(&self) -> Option<String> {
        let listing = self.shown.as_ref()?;
        Some(shown(&listing.folder))
    }

    /// The folder shown, as the server is asked for it.
    pub fn folder(&self) -> Option<&[u8]> {
        let listing = self.shown.as_ref()?;
        Some(&listing.folder)
    }

    /// The path of the chosen file or folder, when it may be fetched. A link is
    /// fetched as a file: if it leads to a folder, the server says so.
    pub fn fetchable(&self) -> Option<Vec<u8>> {
        let listing = self.shown.as_ref()?;
        let entry = listing.entries.get(self.selected)?;
        matches!(entry.kind, Kind::File | Kind::Link | Kind::Folder)
            .then(|| inside(&listing.folder, &entry.name))
    }

    /// The path of the chosen entry and whether it is a folder, when it may be
    /// offered for removal: anything listed, a link and a device included, as
    /// itself.
    pub fn removable(&self) -> Option<(Vec<u8>, bool)> {
        let listing = self.shown.as_ref()?;
        let entry = listing.entries.get(self.selected)?;
        Some((
            inside(&listing.folder, &entry.name),
            entry.kind == Kind::Folder,
        ))
    }

    /// The path of the chosen entry and whether it is a folder, when it may be
    /// copied inside the server. A link is taken for a file: if it leads to a
    /// folder, the server says so.
    pub fn copyable(&self) -> Option<(Vec<u8>, bool)> {
        self.removable()
    }

    /// Whether what is chosen is a folder, to be fetched with what it holds.
    pub fn fetches_a_folder(&self) -> bool {
        self.entries()
            .get(self.selected)
            .is_some_and(|entry| entry.kind == Kind::Folder)
    }

    /// The menu of a right click, `on_file` when it falls on the chosen one, and
    /// `can_paste` when something was copied that may go in the folder shown.
    pub fn menu(&self, on_file: bool, can_paste: bool, language: Language) -> Vec<FileEntry> {
        if self.shown.is_none() {
            return Vec::new();
        }
        let chosen = if on_file {
            self.selection()
        } else {
            Vec::new()
        };
        let mut menu = Vec::new();
        let mut offer = |action, text| {
            menu.push(FileEntry {
                action,
                label: language.text(text).to_owned(),
            });
        };
        if let [one] = &chosen[..]
            && opens(one.kind)
        {
            offer(FileAction::Open, Text::FilesOpen);
        }
        if let [one] = &chosen[..]
            && one.kind == Kind::File
        {
            offer(FileAction::Edit, Text::FilesEdit);
        }
        let fetchable = |one: &Selected| matches!(one.kind, Kind::File | Kind::Link | Kind::Folder);
        if !chosen.is_empty() && chosen.iter().all(fetchable) {
            offer(FileAction::Fetch, Text::FilesFetch);
        }
        offer(FileAction::Send, Text::FilesSend);
        offer(FileAction::NewFolder, Text::FilesNewFolder);
        if !chosen.is_empty() {
            offer(FileAction::Copy, Text::FilesCopy);
        }
        if can_paste {
            offer(FileAction::Paste, Text::FilesPaste);
        }
        if chosen.len() == 1 {
            offer(FileAction::Rename, Text::FilesRename);
        }
        if !chosen.is_empty() {
            offer(FileAction::Remove, Text::FilesDelete);
        }
        offer(FileAction::Refresh, Text::FilesRefresh);
        menu
    }

    /// Reads `folder` anew, which changed, when it is the one shown and the
    /// user asked for no other meanwhile.
    pub fn changed(&mut self, folder: &[u8]) -> Option<Vec<u8>> {
        if self.awaiting() || self.folder() != Some(folder) {
            return None;
        }
        self.visit(folder.to_vec())
    }

    /// Whether a folder holds the one shown.
    pub fn has_above(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|listing| above(&listing.folder).is_some())
    }

    fn entries(&self) -> &[Entry] {
        self.shown
            .as_ref()
            .map_or(&[], |listing| listing.entries.as_slice())
    }

    /// How many files are listed.
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Whether no file is listed.
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    /// The rank of the chosen file.
    pub fn selected(&self) -> Option<usize> {
        (!self.is_empty()).then_some(self.selected)
    }

    /// Puts the choice on the file of that rank, or on the last one, and on it
    /// alone.
    pub fn choose(&mut self, rank: usize) {
        self.selected = rank.min(self.len().saturating_sub(1));
        self.anchor = self.selected;
        self.marked.clear();
    }

    /// Whether the entry of that rank is among those chosen.
    pub fn is_chosen(&self, rank: usize) -> bool {
        match self.entries().get(rank) {
            Some(entry) if self.marked.is_empty() => {
                rank == self.selected && !entry.name.is_empty()
            }
            Some(entry) => self.marked.contains(&entry.name),
            None => false,
        }
    }

    /// Adds the entry of that rank to those chosen, or takes it off.
    pub fn toggle(&mut self, rank: usize) {
        let rank = rank.min(self.len().saturating_sub(1));
        let Some(name) = self.entries().get(rank).map(|entry| entry.name.clone()) else {
            return;
        };
        if self.marked.is_empty()
            && let Some(cursor) = self.entries().get(self.selected)
        {
            let cursor = cursor.name.clone();
            self.marked.insert(cursor);
        }
        if !self.marked.remove(&name) {
            self.marked.insert(name);
        }
        self.selected = rank;
        self.anchor = rank;
    }

    /// Chooses the run of entries from where the choice began to that rank.
    pub fn extend_to(&mut self, rank: usize) {
        let rank = rank.min(self.len().saturating_sub(1));
        let (from, to) = (self.anchor.min(rank), self.anchor.max(rank));
        let names: BTreeSet<_> = self
            .entries()
            .get(from..=to)
            .unwrap_or_default()
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        self.marked = names;
        self.selected = rank;
    }

    /// Extends the run by that many entries, up or down.
    pub fn extend_by(&mut self, delta: i32) {
        let last = self.len().saturating_sub(1) as i64;
        let to = (self.selected as i64 + i64::from(delta)).clamp(0, last);
        self.extend_to(usize::try_from(to).unwrap_or(0));
    }

    /// Chooses every entry.
    pub fn select_all(&mut self) {
        self.marked = self
            .entries()
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
    }

    /// The entries chosen, in the order of the list.
    pub fn selection(&self) -> Vec<Selected> {
        let Some(listing) = &self.shown else {
            return Vec::new();
        };
        listing
            .entries
            .iter()
            .enumerate()
            .filter(|&(rank, _)| self.is_chosen(rank))
            .map(|(_, entry)| Selected {
                name: entry.name.clone(),
                path: inside(&listing.folder, &entry.name),
                kind: entry.kind,
            })
            .collect()
    }

    /// How many entries are chosen.
    pub fn selection_count(&self) -> usize {
        self.selection().len()
    }

    /// The name of the entry to rename, when exactly one is chosen.
    pub fn rename_target(&self) -> Option<Vec<u8>> {
        let mut chosen = self.selection();
        (chosen.len() == 1).then(|| chosen.remove(0).name)
    }

    /// Puts the choice on the following file.
    pub fn next(&mut self) {
        self.choose(self.selected + 1);
    }

    /// Puts the choice on the preceding file.
    pub fn previous(&mut self) {
        self.choose(self.selected.saturating_sub(1));
    }

    /// The file of that rank, as listed at `now`.
    pub fn row(&self, rank: usize, language: Language, now: SystemTime) -> Option<FileRow> {
        let entry = self.entries().get(rank)?;
        let size = match entry.kind {
            Kind::File => entry.size.map(|size| language.file_size(size)),
            Kind::Folder | Kind::Link | Kind::Other => None,
        };
        let mut detail = vec![language.file_kind(entry.kind).to_owned()];
        detail.extend(entry.permissions.map(permissions));
        detail.extend(entry.modified.map(|written| {
            let written = UNIX_EPOCH + Duration::from_secs(written.into());
            language.file_changed(now.duration_since(written).unwrap_or_default())
        }));
        let name = entry.shown();
        Some(FileRow {
            // A name of nothing but what is not shown is still a file.
            name: if name.is_empty() {
                "\u{fffd}".to_owned()
            } else {
                name
            },
            kind: entry.kind,
            size: size.unwrap_or_default(),
            detail: detail.join(" · "),
            chosen: self.is_chosen(rank),
            opens: opens(entry.kind),
        })
    }

    /// What is said above the files.
    pub fn notices(&self, language: Language) -> Vec<Notice> {
        let mut notices = Vec::new();
        let mut say = |text: String, problem| notices.push(Notice { text, problem });
        if let Some((folder, error)) = &self.problem {
            let folder = (folder != HOME).then(|| shown(folder));
            say(language.files_problem(folder.as_deref(), error), true);
        }
        if self.awaiting() {
            say(language.text(Text::FilesReading).to_owned(), false);
        } else if let Some(listing) = &self.shown {
            if listing.entries.is_empty() && !listing.cut && listing.refused == 0 {
                say(language.text(Text::FilesEmpty).to_owned(), false);
            }
            if listing.cut {
                say(language.text(Text::FilesCut).to_owned(), true);
            }
            if listing.refused > 0 {
                say(language.files_left_out(listing.refused), true);
            }
        }
        notices
    }
}

/// Whether an entry may be entered: a link may lead to a folder, which only the
/// server knows.
fn opens(kind: Kind) -> bool {
    matches!(kind, Kind::Folder | Kind::Link)
}

/// A path made safe to show. One starting at the folder of the account is
/// written as a shell writes it.
fn shown(path: &[u8]) -> String {
    let written = printable(&String::from_utf8_lossy(path));
    match written.strip_prefix('.') {
        Some(under) if under.is_empty() || under.starts_with('/') => format!("~{under}"),
        _ => written,
    }
}

/// The folder holding the one at `path`, and the name of the latter in it.
fn above(path: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let end = path.iter().rposition(|&byte| byte != b'/')? + 1;
    let slash = path[..end].iter().rposition(|&byte| byte == b'/')?;
    let parent = if slash == 0 {
        &path[..1]
    } else {
        &path[..slash]
    };
    Some((parent.to_vec(), path[slash + 1..end].to_vec()))
}

/// Who may do what with a file, as `ls` writes it.
fn permissions(mode: u32) -> String {
    let mut written = String::with_capacity(9);
    // For the owner, the group and the others: the bits, then what the special
    // one of each writes over the third letter.
    for (shift, special, letter) in [(6, 0o4000, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')] {
        let bits = mode >> shift;
        written.push(if bits & 4 == 0 { '-' } else { 'r' });
        written.push(if bits & 2 == 0 { '-' } else { 'w' });
        written.push(match (mode & special != 0, bits & 1 != 0) {
            (false, false) => '-',
            (false, true) => 'x',
            (true, false) => letter.to_ascii_uppercase(),
            (true, true) => letter,
        });
    }
    written
}
