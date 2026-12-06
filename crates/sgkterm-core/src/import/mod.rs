// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bringing into the inventory the servers of a file the user provides: an SSH
//! configuration or a CSV file. The file is not trusted, and what an import
//! will do is known before it does it.

mod csv;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use crate::{
    files,
    inventory::{
        Catalog, FolderId, Inventory, Jump, NewServer, Organisation, OrganisationError, ServerId,
        ServerSettings,
    },
    ssh::{HostRefusal, SshConfig},
};

/// A larger file is something else.
const LARGEST: u64 = 4 * 1024 * 1024;
/// Most servers one file may name.
const MOST: usize = 20_000;

/// Why nothing of a file can be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The file cannot be read.
    Unreadable(String),
    /// The file is too large.
    TooLarge,
    /// A CSV file is not written in UTF-8.
    NotText,
    /// A CSV file has no `name` column.
    NoNameColumn,
    /// The file names too many servers.
    TooMany,
    /// Nothing can be imported into this folder.
    Folder,
}

/// Why a server of a file is not imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// A line of a CSV file without a name.
    MissingName,
    /// A line of a CSV file with more values than there are columns.
    TooManyFields,
    /// A value the inventory refuses.
    BadValue(OrganisationError),
    /// The same name twice in a folder.
    Twice,
    /// The server is reached through a command, which SGKterm does not run.
    ProxyCommand,
    /// The name serves Git and opens no shell.
    ForGit,
    /// An option of an SSH configuration cannot be read.
    UnreadableOption {
        /// The file.
        file: PathBuf,
        /// The line.
        line: usize,
        /// The option.
        option: String,
    },
}

/// A server refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The line naming it.
    pub line: Option<usize>,
    /// Its name.
    pub name: String,
    /// Why.
    pub reason: Reason,
}

/// Something of a file that is left aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ignored {
    /// A column of a CSV file that is not one of SGKterm.
    Column(String),
    /// A column that may hold secrets, whose values are never kept.
    SecretColumn(String),
    /// An option of an SSH configuration that applies to a server and is not
    /// taken.
    Option {
        /// The server.
        server: String,
        /// The option.
        option: String,
    },
    /// The conditional blocks of an SSH configuration.
    Match,
    /// A jump host the file names and that is not imported.
    MissingJump {
        /// The server crossing it.
        server: String,
        /// The jump host.
        jump: String,
    },
}

/// A server a file names, before it is checked.
#[derive(Debug, Clone)]
struct Candidate {
    line: Option<usize>,
    /// The folders leading to it, under the chosen one.
    folders: Vec<String>,
    /// Its settings hold the jump hosts as written.
    server: NewServer,
}

/// What a file names.
#[derive(Debug, Default)]
struct Found {
    candidates: Vec<Candidate>,
    refused: Vec<Refusal>,
    ignored: Vec<Ignored>,
    files: Vec<PathBuf>,
    linked: bool,
}

/// What an import will do.
#[derive(Debug, Clone)]
pub struct ImportPlan {
    /// The folder the servers go into.
    pub into: FolderId,
    /// Whether the servers stay linked to the SSH configuration of the user,
    /// which is read again at each connection.
    pub linked: bool,
    /// The servers already there, which are left as they are.
    pub existing: Vec<String>,
    /// The servers not imported.
    pub refused: Vec<Refusal>,
    /// What is left aside.
    pub ignored: Vec<Ignored>,
    /// The files of an SSH configuration that were read.
    pub files: Vec<PathBuf>,
    added: Vec<Candidate>,
}

/// The bytes of a file of a reasonable size.
fn content(file: &Path) -> Result<Vec<u8>, ImportError> {
    let unreadable = |error: io::Error| ImportError::Unreadable(error.to_string());
    let opened = fs::File::open(file).map_err(unreadable)?;
    if !opened.metadata().map_err(unreadable)?.is_file() {
        return Err(ImportError::Unreadable("not a file".to_owned()));
    }
    let mut content = Vec::new();
    opened
        .take(LARGEST + 1)
        .read_to_end(&mut content)
        .map_err(unreadable)?;
    if content.len() as u64 > LARGEST {
        return Err(ImportError::TooLarge);
    }
    Ok(content)
}

/// Whether two paths lead to the same file.
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The servers of an SSH configuration: that of the user, found in `home`, is
/// linked; another one is copied.
fn configuration(file: &Path, home: &Path) -> Result<Found, ImportError> {
    // Checked first, so that no huge file is parsed.
    content(file)?;
    let config =
        SshConfig::load(file, home).map_err(|error| ImportError::Unreadable(error.to_string()))?;
    let linked = same_file(file, &home.join(".ssh/config"));
    let mut read = Found {
        files: config.files().to_vec(),
        linked,
        ..Found::default()
    };
    if config.has_match_blocks() {
        read.ignored.push(Ignored::Match);
    }
    let hosts = config.imported(home);
    if hosts.len() > MOST {
        return Err(ImportError::TooMany);
    }
    for host in hosts {
        let line = Some(host.line);
        let copied = match host.outcome {
            Ok(copied) => copied,
            Err(refusal) => {
                let reason = match refusal {
                    HostRefusal::ProxyCommand => Reason::ProxyCommand,
                    HostRefusal::ForGit => Reason::ForGit,
                    HostRefusal::Unreadable { file, line, option } => {
                        Reason::UnreadableOption { file, line, option }
                    }
                };
                read.refused.push(Refusal {
                    line,
                    name: host.name,
                    reason,
                });
                continue;
            }
        };
        let server = if linked {
            NewServer {
                name: host.name.clone(),
                link: Some(host.name),
                ..NewServer::default()
            }
        } else {
            read.ignored
                .extend(copied.ignored.into_iter().map(|option| Ignored::Option {
                    server: host.name.clone(),
                    option,
                }));
            let jumps = copied
                .jumps
                .map(|jumps| jumps.into_iter().map(Jump::Written).collect());
            NewServer {
                name: host.name,
                address: copied.address,
                settings: ServerSettings {
                    env: None,
                    user: copied.user,
                    port: copied.port,
                    jumps,
                    key_file: copied.key_file,
                    methods: copied.methods,
                    delegation: copied.delegation,
                    colour: None,
                    sensitive: None,
                    forward_agent: copied.forward_agent,
                    summary: None,
                    script: None,
                    fill_passwords: None,
                    resume: None,
                    record: None,
                    proxy: None,
                    identity: None,
                    ..ServerSettings::default()
                },
                ..NewServer::default()
            }
        };
        read.candidates.push(Candidate {
            line,
            folders: Vec::new(),
            server,
        });
    }
    Ok(read)
}

/// The folder under `into` the names lead to, made where there is none.
fn folder(
    organisation: &mut Organisation,
    into: FolderId,
    names: &[String],
) -> Result<FolderId, OrganisationError> {
    names.iter().try_fold(into, |parent, name| {
        let held = organisation.folders().find(|folder| {
            folder.parent == parent && folder.name.to_lowercase() == name.to_lowercase()
        });
        match held {
            Some(folder) => Ok(folder.id),
            None => organisation.add_folder(parent, name),
        }
    })
}

/// Reads a file and says what importing it into a folder would do.
pub fn plan(
    file: &Path,
    into: FolderId,
    organisation: &Organisation,
    home: &Path,
) -> Result<ImportPlan, ImportError> {
    if into != FolderId::ROOT && organisation.folder(into).is_none() {
        return Err(ImportError::Folder);
    }
    let is_csv = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
    let read = if is_csv {
        csv::read(&content(file)?)?
    } else {
        configuration(file, home)?
    };
    let mut plan = ImportPlan {
        into,
        linked: read.linked,
        existing: Vec::new(),
        refused: read.refused,
        ignored: read.ignored,
        files: read.files,
        added: Vec::new(),
    };
    // Each server is tried on a copy, which says what is refused.
    let mut tried = organisation.clone();
    let before: BTreeSet<(FolderId, String)> = organisation
        .servers()
        .map(|server| (server.folder, server.name.to_lowercase()))
        .collect();
    let mut taken = BTreeSet::new();
    for mut candidate in read.candidates {
        let refusal = |reason| Refusal {
            line: candidate.line,
            name: candidate.server.name.clone(),
            reason,
        };
        let placed = folder(&mut tried, into, &candidate.folders);
        let placed = match placed {
            Ok(placed) => placed,
            Err(error) => {
                plan.refused.push(refusal(Reason::BadValue(error)));
                continue;
            }
        };
        let name = candidate.server.name.trim().to_lowercase();
        if before.contains(&(placed, name.clone())) {
            let path = tried.path(placed);
            let held = organisation
                .servers()
                .find(|server| server.folder == placed && server.name.to_lowercase() == name);
            let held = held.map_or(name, |server| server.name.clone());
            plan.existing.push(if path.is_empty() {
                held
            } else {
                format!("{path}/{held}")
            });
            continue;
        }
        if taken.contains(&(placed, name.clone())) {
            plan.refused.push(refusal(Reason::Twice));
            continue;
        }
        candidate.server.folder = placed;
        if let Err(error) = tried.add_server(candidate.server.clone()) {
            plan.refused.push(Refusal {
                line: candidate.line,
                name: candidate.server.name,
                reason: Reason::BadValue(error),
            });
            continue;
        }
        taken.insert((placed, name));
        plan.added.push(candidate);
    }
    plan.refused.sort_by_key(|refusal| refusal.line);
    if !is_csv && !plan.linked {
        plan.missing_jumps(organisation);
    }
    Ok(plan)
}

/// The name a jump host is written with, without account nor port.
fn jump_name(jump: &str) -> &str {
    let address = jump.rsplit_once('@').map_or(jump, |(_, address)| address);
    match address.rsplit_once(':') {
        Some((name, _)) if !name.contains(':') => name,
        _ => address,
    }
}

impl ImportPlan {
    /// The names of the servers that will be added.
    pub fn added(&self) -> Vec<&str> {
        self.added
            .iter()
            .map(|candidate| candidate.server.name.as_str())
            .collect()
    }

    /// Notes the jump hosts that the file names and that nothing will hold.
    fn missing_jumps(&mut self, organisation: &Organisation) {
        let held: BTreeSet<String> = self
            .added
            .iter()
            .map(|candidate| candidate.server.name.to_lowercase())
            .chain(
                organisation
                    .servers()
                    .map(|server| server.name.to_lowercase()),
            )
            .collect();
        let named: BTreeSet<String> = self
            .refused
            .iter()
            .map(|refusal| refusal.name.to_lowercase())
            .collect();
        for candidate in &self.added {
            for jump in candidate.server.settings.jumps.iter().flatten() {
                let Jump::Written(jump) = jump else {
                    continue;
                };
                let name = jump_name(jump).to_lowercase();
                if named.contains(&name) && !held.contains(&name) {
                    self.ignored.push(Ignored::MissingJump {
                        server: candidate.server.name.clone(),
                        jump: jump.clone(),
                    });
                }
            }
        }
    }

    /// Adds the servers, all of them or, when one no longer can be, none.
    pub fn apply(&self, organisation: &mut Organisation) -> Result<(), OrganisationError> {
        let mut changed = organisation.clone();
        let mut ids = Vec::new();
        for candidate in &self.added {
            let mut server = candidate.server.clone();
            server.folder = folder(&mut changed, self.into, &candidate.folders)?;
            ids.push(changed.add_server(server)?);
        }
        // A jump host naming a server of the file is that server, wherever it
        // is written; then come those of the inventory.
        let mut imported: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for (candidate, &id) in self.added.iter().zip(&ids) {
            let name = candidate.server.name.trim().to_lowercase();
            imported.entry(name).or_default().push(id);
        }
        let catalog = Catalog::new(&Inventory::default(), &changed);
        for (candidate, &id) in self.added.iter().zip(&ids) {
            let Some(written) = &candidate.server.settings.jumps else {
                continue;
            };
            let jumps = written
                .iter()
                .map(|jump| {
                    let Jump::Written(text) = jump else {
                        return jump.clone();
                    };
                    resolved(text, &imported, &catalog)
                })
                .collect();
            let mut settings = candidate.server.settings.clone();
            settings.jumps = Some(jumps);
            changed.set_settings(&ServerId::Manual(id), settings)?;
        }
        *organisation = changed;
        Ok(())
    }
}

/// What a written jump host stands for once the servers are there.
fn resolved(text: &str, imported: &BTreeMap<String, Vec<u64>>, catalog: &Catalog) -> Jump {
    let found = catalog.jump(text);
    let of_file = imported.get(&jump_name(text).to_lowercase());
    match (of_file.map(Vec::as_slice), found) {
        (Some([only]), _) => {
            let server = ServerId::Manual(*only);
            let designated = catalog
                .entry(&server)
                .map(|entry| catalog.designation(entry));
            // Its account and port, as written, still apply.
            let rewritten = designated.map(|name| text.replacen(jump_name(text), &name, 1));
            match rewritten.map(|text| catalog.jump(&text)) {
                Some(Ok(jump)) => jump,
                _ => Jump::Written(text.to_owned()),
            }
        }
        (_, Ok(jump)) => jump,
        _ => Jump::Written(text.to_owned()),
    }
}

/// Copies the file of the organisation beside it before an import changes it,
/// readable by its owner only.
pub fn keep_copy(file: &Path) -> io::Result<()> {
    let content = match fs::read(file) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut copy = file.as_os_str().to_owned();
    copy.push(".before-import");
    files::replace(&PathBuf::from(copy), &content)
}
