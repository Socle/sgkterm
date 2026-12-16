// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Part of an inventory and of the snippets, written in one file for someone
//! else or to be kept, and read back. No password nor key is part of it. A file
//! read is not trusted: what runs commands or changes the way to a server is
//! taken only when said.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
};

use super::*;
use crate::snippets::{NewSnippet, Snippets};

const FORMAT: &str = "sgkterm-export";
const BUNDLE_VERSION: i64 = 1;
/// A larger file is something else.
const LARGEST: u64 = 8 * 1024 * 1024;

/// What of an inventory is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The folders whose servers go: the root for those in none.
    pub places: BTreeSet<FolderId>,
    /// The servers added by hand.
    pub manual: bool,
    /// What is said of the servers of the directory.
    pub directory: bool,
    /// The tags of folders and servers.
    pub tags: bool,
    /// The settings of folders and servers.
    pub settings: bool,
    /// Among them, the accounts written in jump hosts and proxies.
    pub accounts: bool,
    /// Among them, commands and variables.
    pub commands: bool,
    /// The filing rules into the folders chosen.
    pub rules: bool,
    /// The tag rules.
    pub tag_rules: bool,
    /// The saved views.
    pub views: bool,
    /// The folders of snippets, empty for those in none.
    pub snippets: BTreeSet<String>,
    /// The tags of snippets.
    pub snippet_tags: bool,
}

impl Selection {
    /// All there is.
    pub fn everything(organisation: &Organisation, snippets: &Snippets) -> Self {
        let places = organisation
            .folders
            .keys()
            .copied()
            .chain([FolderId::ROOT, FolderId::UNSORTED])
            .collect();
        Self {
            places,
            manual: true,
            directory: true,
            tags: true,
            settings: true,
            accounts: true,
            commands: true,
            rules: true,
            tag_rules: true,
            views: true,
            snippets: snippets.all().iter().map(|s| s.folder.clone()).collect(),
            snippet_tags: true,
        }
    }
}

/// What becomes of the servers of a directory a file speaks of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryServers {
    /// What it says goes to those this directory lists too.
    Apply,
    /// And those it does not list are added by hand.
    Add,
    /// Left aside.
    Ignore,
}

/// What of a file is taken, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// The folders of the file whose servers are taken.
    pub places: BTreeSet<FolderId>,
    /// The servers added by hand.
    pub manual: bool,
    /// Tags and settings.
    pub settings: bool,
    /// What runs commands or changes the way to a server.
    pub risky: bool,
    /// The filing rules.
    pub rules: bool,
    /// The tag rules.
    pub tag_rules: bool,
    /// The saved views.
    pub views: bool,
    /// The servers of the directory.
    pub directory: DirectoryServers,
    /// Whether what bears a name already there replaces it.
    pub replace: bool,
    /// The folder the folders of the file go under.
    pub into: FolderId,
    /// The folders of snippets.
    pub snippets: BTreeSet<String>,
    /// The tags of snippets.
    pub snippet_tags: bool,
}

impl Import {
    /// All a file holds, but what is not trusted, keeping what is there.
    pub fn everything(bundle: &Bundle) -> Self {
        let all = Selection::everything(&bundle.organisation, &bundle.snippets);
        Self {
            places: all.places,
            manual: true,
            settings: true,
            risky: false,
            rules: true,
            tag_rules: true,
            views: true,
            directory: DirectoryServers::Apply,
            replace: false,
            into: FolderId::ROOT,
            snippets: all.snippets,
            snippet_tags: true,
        }
    }
}

/// What an import did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Imported {
    /// Servers, rules, views and snippets added.
    pub added: usize,
    /// Those replaced.
    pub changed: usize,
    /// Those left as they were, or that cannot be taken.
    pub left: usize,
}

/// What a file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bundle {
    /// The folders, servers, rules and views.
    pub organisation: Organisation,
    /// The snippets.
    pub snippets: Snippets,
}

impl Bundle {
    /// The part chosen of an inventory and of the snippets. The folders leading
    /// to a folder chosen go with it, without their servers.
    pub fn of(organisation: &Organisation, snippets: &Snippets, chosen: &Selection) -> Self {
        let mut held = organisation.clone();
        held.refused.clear();
        held.fill_everywhere = false;
        held.sudo.clear();
        let gone: Vec<u64> = held
            .servers
            .values()
            .filter(|server| !chosen.manual || !chosen.places.contains(&server.folder))
            .map(|server| server.id)
            .collect();
        for id in gone {
            // Where it was a jump host, its address is written instead.
            let _ = held.remove_server(id);
        }
        held.notes
            .retain(|_, note| chosen.directory && chosen.places.contains(&note.folder));
        let mut kept = BTreeSet::new();
        for &place in &chosen.places {
            let mut at = place;
            while let Some(folder) = held.folders.get(&at) {
                kept.insert(at);
                at = folder.parent;
            }
        }
        held.folders.retain(|id, _| kept.contains(id));
        held.rules
            .retain(|rule| chosen.rules && chosen.places.contains(&rule.folder));
        if !chosen.tag_rules {
            held.tag_rules.clear();
        }
        if !chosen.views {
            held.views.clear();
        }
        if !chosen.places.contains(&FolderId::UNSORTED) {
            held.unsorted = ServerSettings::default();
            held.unsorted_tags.clear();
        }
        if !chosen.tags {
            held.unsorted_tags.clear();
            held.folders.values_mut().for_each(|f| f.tags.clear());
            held.servers.values_mut().for_each(|s| s.tags.clear());
            held.notes.values_mut().for_each(|n| n.tags.clear());
        }
        // Identities are one's own: neither they nor the names of those a place
        // opens with by default go into a file given to someone else.
        held.identities.clear();
        held.folders
            .values_mut()
            .for_each(|folder| folder.identities.clear());
        held.servers
            .values_mut()
            .for_each(|server| server.identities.clear());
        held.notes
            .values_mut()
            .for_each(|note| note.identities.clear());
        held.each_settings(|settings| {
            settings.identity = None;
            if !chosen.settings {
                *settings = ServerSettings::default();
                return;
            }
            if !chosen.accounts {
                without_accounts(settings);
            }
            if !chosen.commands {
                settings.script = None;
                settings.env = None;
            }
        });
        let mut written = Snippets::default();
        for snippet in snippets.all() {
            if chosen.snippets.contains(&snippet.folder) {
                // It was accepted once, and no two have one name.
                let _ = written.add(NewSnippet {
                    name: snippet.name.clone(),
                    folder: snippet.folder.clone(),
                    tags: if chosen.snippet_tags {
                        snippet.tags.clone()
                    } else {
                        Vec::new()
                    },
                    text: snippet.text.clone(),
                });
            }
        }
        Self {
            organisation: held,
            snippets: written,
        }
    }

    /// Reads a file; `None` when it is not one of these, or cannot be one.
    pub fn load(file: &Path) -> Result<Option<Self>, LoadError> {
        let unreadable = |error: io::Error| LoadError::Unreadable(error.to_string());
        let mut content = Vec::new();
        fs::File::open(file)
            .map_err(unreadable)?
            .take(LARGEST + 1)
            .read_to_end(&mut content)
            .map_err(unreadable)?;
        match String::from_utf8(content) {
            Ok(content) if content.len() as u64 <= LARGEST => Self::parse(&content),
            _ => Ok(None),
        }
    }

    /// Writes the file, readable by its owner only.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        files::replace(file, self.write()?.as_bytes())
    }

    /// The file.
    pub fn write(&self) -> io::Result<String> {
        let table = |text: String| {
            toml::from_str::<toml::Table>(&text)
                .map(toml::Value::Table)
                .map_err(io::Error::other)
        };
        let mut file = toml::Table::new();
        file.insert("format".to_owned(), FORMAT.into());
        file.insert("version".to_owned(), BUNDLE_VERSION.into());
        file.insert(
            "organisation".to_owned(),
            table(self.organisation.written()?)?,
        );
        file.insert("snippets".to_owned(), table(self.snippets.written()?)?);
        toml::to_string(&file).map_err(io::Error::other)
    }

    /// Reads a file; `None` when it is not one of these.
    pub fn parse(content: &str) -> Result<Option<Self>, LoadError> {
        let Ok(mut file) = toml::from_str::<toml::Table>(content) else {
            return Ok(None);
        };
        if file.get("format").and_then(toml::Value::as_str) != Some(FORMAT) {
            return Ok(None);
        }
        match file.get("version").and_then(toml::Value::as_integer) {
            Some(BUNDLE_VERSION) => {}
            Some(version) if version > BUNDLE_VERSION => return Err(LoadError::Newer),
            _ => return Err(LoadError::Damaged("unknown version".to_owned())),
        }
        let mut part = |name: &str| {
            let table = file
                .remove(name)
                .ok_or_else(|| LoadError::Damaged(format!("no {name}")))?;
            toml::to_string(&table).map_err(|error| LoadError::Damaged(error.to_string()))
        };
        Ok(Some(Self {
            organisation: Organisation::parse(&part("organisation")?)?,
            snippets: Snippets::parse(&part("snippets")?)?,
        }))
    }

    /// What of the file runs commands or changes the way to a server, one line
    /// for each, naming where it is set; `unsorted` names the folder of those
    /// waiting to be sorted.
    pub fn risks(&self, unsorted: &str) -> Vec<String> {
        let held = &self.organisation;
        let folders = held
            .folders
            .values()
            .map(|f| (held.path(f.id), &f.settings));
        let servers = held.servers.values().map(|s| (s.name.clone(), &s.settings));
        let notes = held.notes.values().map(|n| (n.name.clone(), &n.settings));
        std::iter::once((unsorted.to_owned(), &held.unsorted))
            .chain(folders)
            .chain(servers)
            .chain(notes)
            .flat_map(|(place, settings)| {
                risky(settings)
                    .into_iter()
                    .map(move |said| format!("{place}: {said}"))
            })
            .collect()
    }

    /// Adds what is chosen of the file to an inventory and to the snippets;
    /// nothing changes unless all can. `known` are the names, in lower case, of
    /// the servers the directory lists.
    pub fn merge(
        &self,
        import: &Import,
        known: &BTreeSet<String>,
        organisation: &mut Organisation,
        snippets: &mut Snippets,
    ) -> Result<Imported, OrganisationError> {
        let mut held = organisation.clone();
        let mut kept = snippets.clone();
        let mut done = Imported::default();
        self.merge_organisation(import, known, &mut held, &mut done)?;
        self.merge_snippets(import, &mut kept, &mut done);
        held.check()?;
        *organisation = held;
        *snippets = kept;
        Ok(done)
    }

    fn merge_organisation(
        &self,
        import: &Import,
        known: &BTreeSet<String>,
        held: &mut Organisation,
        done: &mut Imported,
    ) -> Result<(), OrganisationError> {
        let chosen = Selection {
            places: import.places.clone(),
            manual: import.manual,
            directory: import.directory != DirectoryServers::Ignore,
            tags: import.settings,
            settings: import.settings,
            rules: import.rules,
            tag_rules: import.tag_rules,
            views: import.views,
            ..Selection::everything(&self.organisation, &self.snippets)
        };
        let file = Self::of(&self.organisation, &Snippets::default(), &chosen).organisation;

        // Folders, from the top: one of the same name is the same.
        let mut folders = BTreeMap::from([
            (FolderId::ROOT, import.into),
            (FolderId::UNSORTED, FolderId::UNSORTED),
        ]);
        let mut made = BTreeSet::new();
        let mut waiting: Vec<&Folder> = file.folders.values().collect();
        while !waiting.is_empty() {
            let before = waiting.len();
            let mut later = Vec::new();
            for folder in waiting {
                let Some(&parent) = folders.get(&folder.parent) else {
                    later.push(folder);
                    continue;
                };
                let there = held
                    .folders
                    .values()
                    .find(|other| other.parent == parent && same(&other.name, &folder.name))
                    .map(|other| other.id);
                let id = match there {
                    Some(id) => id,
                    None => {
                        let id = held.add_folder(parent, &folder.name)?;
                        made.insert(id);
                        id
                    }
                };
                folders.insert(folder.id, id);
            }
            if later.len() == before {
                return Err(OrganisationError::FolderCycle);
            }
            waiting = later;
        }
        let place = |folder: FolderId| folders.get(&folder).copied().unwrap_or(import.into);

        // Servers first, so that the jump hosts naming them can be followed.
        let mut ids = BTreeMap::new();
        let mut settled = Vec::new();
        for server in file.servers.values() {
            let folder = match server.folder {
                FolderId::ROOT => import.into,
                other => place(other),
            };
            let there = held
                .servers
                .values()
                .find(|other| other.folder == folder && same(&other.name, &server.name))
                .map(|other| other.id);
            let id = match there {
                Some(id) => {
                    ids.insert(server.id, id);
                    if !import.replace {
                        done.left += 1;
                        continue;
                    }
                    id
                }
                None => {
                    let id = held.take_id();
                    ids.insert(server.id, id);
                    id
                }
            };
            settled.push((id, folder, server, there.is_some()));
        }
        let follow = |settings: &ServerSettings| {
            let mut settings = settings.clone();
            for jump in settings.jumps.iter_mut().flatten() {
                if let Jump::Server {
                    server: ServerId::Manual(id),
                    ..
                } = jump
                {
                    // Every one left out was written as an address.
                    *id = ids.get(id).copied().unwrap_or(*id);
                }
            }
            if !import.risky {
                without_risks(&mut settings);
            }
            settings
        };
        for (id, folder, server, replaced) in settled {
            let mut next = ManualServer {
                id,
                folder,
                settings: follow(&server.settings),
                ..server.clone()
            };
            if let Some(mine) = held.servers.get(&id) {
                if !import.risky {
                    keep_risks(&mut next.settings, &mine.settings);
                }
                if !import.settings {
                    next.tags.clone_from(&mine.tags);
                    next.settings.clone_from(&mine.settings);
                }
                if *mine == next {
                    done.left += 1;
                    continue;
                }
            }
            held.servers.insert(id, next);
            if replaced {
                done.changed += 1;
            } else {
                done.added += 1;
            }
        }
        if import.settings {
            let unsorted = (&file.unsorted, &file.unsorted_tags, FolderId::UNSORTED);
            let said = file
                .folders
                .values()
                .map(|folder| (&folder.settings, &folder.tags, place(folder.id)));
            // Those waiting to be sorted have settings only where chosen.
            let waiting = import.places.contains(&FolderId::UNSORTED)
                && (!file.unsorted.is_default() || !file.unsorted_tags.is_empty());
            for (settings, tags, id) in waiting.then_some(unsorted).into_iter().chain(said) {
                let (mine, mine_tags) = match held.folders.get(&id) {
                    Some(folder) => (&folder.settings, &folder.tags),
                    None => (&held.unsorted, &held.unsorted_tags),
                };
                let untouched = mine.is_default() && mine_tags.is_empty();
                let new = made.contains(&id);
                let mut next = follow(settings);
                if !import.risky {
                    keep_risks(&mut next, mine);
                }
                if (*mine == next && mine_tags == tags) || !(new || import.replace || untouched) {
                    continue;
                }
                held.set_folder_settings(id, next)?;
                held.set_folder_tags(id, tags)?;
                // A folder just made comes with what it holds.
                if !new {
                    done.changed += 1;
                }
            }
        }

        for note in file.notes.values() {
            let name = note.name.to_lowercase();
            let folder = place(note.folder);
            if known.contains(&name) {
                // What is said of it here: nothing until it is noted.
                let (at, tags, own) = held.notes.get(&name).map_or_else(
                    || (FolderId::UNSORTED, Vec::new(), ServerSettings::default()),
                    |mine| (mine.folder, mine.tags.clone(), mine.settings.clone()),
                );
                let there = at != FolderId::UNSORTED || !tags.is_empty() || !own.is_default();
                let (next_tags, next_own) = if import.settings {
                    let mut settings = follow(&note.settings);
                    if !import.risky {
                        keep_risks(&mut settings, &own);
                    }
                    (note.tags.clone(), settings)
                } else {
                    (tags.clone(), own.clone())
                };
                let same = (at, &tags, &own) == (folder, &next_tags, &next_own);
                if same || (there && !import.replace) {
                    done.left += 1;
                    continue;
                }
                let mine = held.noted(&note.name);
                mine.folder = folder;
                mine.tags = next_tags;
                mine.settings = next_own;
                if there {
                    done.changed += 1;
                } else {
                    done.added += 1;
                }
            } else if import.directory == DirectoryServers::Add {
                if held
                    .servers
                    .values()
                    .any(|other| other.folder == folder && same(&other.name, &note.name))
                {
                    done.left += 1;
                    continue;
                }
                let (Ok(name), Ok(address)) = (server_name(&note.name), address(&note.name)) else {
                    done.left += 1;
                    continue;
                };
                let id = held.take_id();
                held.servers.insert(
                    id,
                    ManualServer {
                        id,
                        name,
                        address,
                        link: None,
                        folder,
                        tags: note.tags.clone(),
                        settings: follow(&note.settings),
                        identities: Vec::new(),
                    },
                );
                done.added += 1;
            } else {
                done.left += 1;
            }
        }

        for rule in &file.rules {
            let folder = place(rule.folder);
            if held
                .rules
                .iter()
                .any(|mine| mine.folder == folder && mine.criterion == rule.criterion)
            {
                done.left += 1;
            } else {
                held.add_rule(rule.criterion.clone(), folder)?;
                done.added += 1;
            }
        }
        for rule in &file.tag_rules {
            if held
                .tag_rules
                .iter()
                .any(|mine| mine.tags == rule.tags && mine.criterion == rule.criterion)
            {
                done.left += 1;
            } else {
                let id = held.take_id();
                held.tag_rules.push(TagRule { id, ..rule.clone() });
                done.added += 1;
            }
        }
        for view in file.views.values() {
            let there = held
                .views
                .values()
                .find(|mine| same(&mine.name, &view.name))
                .map(|mine| (mine.id, mine.query == view.query));
            match there {
                Some((_, true)) => done.left += 1,
                Some(_) if !import.replace => done.left += 1,
                _ => {
                    held.save_view(&view.name, &view.query)?;
                    if there.is_some() {
                        done.changed += 1;
                    } else {
                        done.added += 1;
                    }
                }
            }
        }
        Ok(())
    }

    fn merge_snippets(&self, import: &Import, kept: &mut Snippets, done: &mut Imported) {
        for snippet in self.snippets.all() {
            if !import.snippets.contains(&snippet.folder) {
                continue;
            }
            let there = kept
                .all()
                .iter()
                .find(|mine| same(&mine.folder, &snippet.folder) && same(&mine.name, &snippet.name))
                .cloned();
            let tags = match (&there, import.snippet_tags) {
                (_, true) => snippet.tags.clone(),
                (Some(mine), false) => mine.tags.clone(),
                (None, false) => Vec::new(),
            };
            let new = NewSnippet {
                name: snippet.name.clone(),
                folder: snippet.folder.clone(),
                tags,
                text: snippet.text.clone(),
            };
            match there {
                Some(mine)
                    if !import.replace || (mine.text == new.text && mine.tags == new.tags) =>
                {
                    done.left += 1;
                }
                Some(mine) => match kept.update(mine.id, new) {
                    Ok(()) => done.changed += 1,
                    Err(_) => done.left += 1,
                },
                None => match kept.add(new) {
                    Ok(_) => done.added += 1,
                    Err(_) => done.left += 1,
                },
            }
        }
    }
}

impl Organisation {
    /// Visits the settings of every folder and server.
    fn each_settings(&mut self, mut visit: impl FnMut(&mut ServerSettings)) {
        std::iter::once(&mut self.unsorted)
            .chain(self.folders.values_mut().map(|f| &mut f.settings))
            .chain(self.servers.values_mut().map(|s| &mut s.settings))
            .chain(self.notes.values_mut().map(|n| &mut n.settings))
            .for_each(&mut visit);
    }
}

/// `account@rest` without the account.
fn without_account(written: &str) -> String {
    let (scheme, rest) = match written.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), written),
    };
    let host = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
    format!("{scheme}{host}")
}

fn without_accounts(settings: &mut ServerSettings) {
    settings.user = None;
    settings.key_file = None;
    settings.proxy = settings.proxy.as_deref().map(without_account);
    for jump in settings.jumps.iter_mut().flatten() {
        match jump {
            Jump::Written(written) => *written = without_account(written),
            Jump::Server { user, .. } => *user = None,
        }
    }
}

/// Takes away what runs commands, writes files or changes the way to a server.
fn without_risks(settings: &mut ServerSettings) {
    keep_risks(settings, &ServerSettings::default());
}

/// Puts in `settings`, for those, what `mine` says.
fn keep_risks(settings: &mut ServerSettings, mine: &ServerSettings) {
    settings.script.clone_from(&mine.script);
    settings.env.clone_from(&mine.env);
    settings.proxy.clone_from(&mine.proxy);
    settings.jumps.clone_from(&mine.jumps);
    settings.key_file.clone_from(&mine.key_file);
    settings.agent.clone_from(&mine.agent);
    settings.forward_agent = mine.forward_agent;
    settings.delegation = mine.delegation;
    settings.fill_passwords = mine.fill_passwords;
    settings.record = mine.record;
}

/// What of these settings is not trusted, as written in the file.
fn risky(settings: &ServerSettings) -> Vec<String> {
    let mut only = settings.clone();
    only.user = None;
    only.port = None;
    only.methods = None;
    only.colour = None;
    only.sensitive = None;
    only.summary = None;
    only.resume = None;
    if only.is_default() {
        return Vec::new();
    }
    toml::to_string(&only)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}
