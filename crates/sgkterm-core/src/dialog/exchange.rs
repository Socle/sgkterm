// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Choosing what of the inventory and of the snippets is written to a file, or
//! taken from one.

use std::collections::{BTreeMap, BTreeSet};

use super::{Dialog, Kind, Role, Toggle, forms::Key};
use crate::{
    i18n::{Language, Text},
    inventory::{Bundle, DirectoryServers, FolderId, Import, Organisation, Selection, ServerId},
    snippets::Snippets,
};

/// Most lines of what a file runs that are listed.
const LISTED: usize = 8;

/// What a button of these dialogs asks of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeStep {
    /// Choose the file to read.
    ChooseFile,
    /// Ask what to write.
    AskExport,
    /// Choose where to write what is ticked.
    Write,
    /// Take what is ticked of the file.
    Take,
}

/// What a box stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    AllPlaces,
    Place(FolderId),
    Manual,
    Directory,
    Tags,
    Settings,
    Accounts,
    Commands,
    Risky,
    Rules,
    TagRules,
    Views,
    AllSnippets,
    Snippet(String),
    SnippetTags,
}

#[derive(Debug, Clone)]
pub(super) struct State {
    /// What each box stands for, in their order.
    items: Vec<Item>,
    /// What is mine: what is exported, or what an import goes into.
    mine: Box<(Organisation, Snippets)>,
    /// What a file holds, when one is read.
    file: Option<Box<Source>>,
}

#[derive(Debug, Clone)]
struct Source {
    bundle: Bundle,
    /// The folders offered to put it in.
    folders: Vec<FolderId>,
    known: BTreeSet<String>,
}

/// What of a file is mine already.
struct Already<'a> {
    servers: BTreeSet<u64>,
    notes: BTreeSet<&'a str>,
    rules: usize,
    tag_rules: usize,
    views: usize,
    snippets: BTreeSet<u64>,
}

/// The folders of an organisation, each after the one holding it, with how deep
/// it is.
fn tree(organisation: &Organisation) -> Vec<(FolderId, usize, String)> {
    let mut folders: Vec<(Vec<String>, FolderId)> = organisation
        .folders()
        .map(|folder| {
            let path = organisation.path(folder.id);
            (path.split('/').map(str::to_lowercase).collect(), folder.id)
        })
        .collect();
    folders.sort();
    folders
        .into_iter()
        .filter_map(|(path, id)| {
            let name = organisation.folder(id)?.name.clone();
            Some((id, path.len() - 1, name))
        })
        .collect()
}

impl Dialog {
    /// Asks whether to import or to export.
    pub fn exchange(language: Language) -> Self {
        let mut dialog = Self::new(Kind::Exchange, language.text(Text::ExchangeTitle)).buttons(
            language,
            &[
                (Text::ImportButton, Role::Accept),
                (Text::ExportButton, Role::Export),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog
            .body
            .push(language.text(Text::ExchangeBody).to_owned());
        dialog
    }

    /// Asks what to write.
    pub fn export(language: Language, organisation: &Organisation, snippets: &Snippets) -> Self {
        let mut dialog = Self::new(Kind::Export, language.text(Text::ExportTitle));
        dialog.language = Some(language);
        dialog
            .body
            .push(language.text(Text::ExportNoSecrets).to_owned());
        dialog.exchange = Some(State {
            items: Vec::new(),
            mine: Box::new((organisation.clone(), snippets.clone())),
            file: None,
        });
        dialog.add_places(language, organisation, true, true);
        dialog.add_box(Item::Manual, language.text(Text::ExchangeManual), true, 0);
        dialog.head(language.text(Text::ExchangeWhat));
        dialog.add_box(
            Item::Directory,
            language.text(Text::ExchangeDirectory),
            true,
            0,
        );
        dialog.add_box(Item::Tags, language.text(Text::TagsLabel), true, 0);
        dialog.add_box(
            Item::Settings,
            language.text(Text::ExchangeSettings),
            true,
            0,
        );
        dialog.add_box(
            Item::Accounts,
            language.text(Text::ExchangeAccounts),
            false,
            1,
        );
        dialog.explain(language.text(Text::ExchangeAccountsHint));
        dialog.add_box(
            Item::Commands,
            language.text(Text::ExchangeCommands),
            false,
            1,
        );
        dialog.explain(language.text(Text::ExchangeCommandsHint));
        dialog.add_box(Item::Rules, language.text(Text::RulesButton), true, 0);
        dialog.add_box(Item::TagRules, language.text(Text::TagRulesButton), true, 0);
        dialog.add_box(Item::Views, language.text(Text::ExchangeViews), false, 0);
        dialog.explain(language.text(Text::ExchangeViewsHint));
        dialog.add_snippets(language, snippets);
        dialog.set_buttons(
            language,
            &[
                (Text::ExportButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.recount();
        dialog
    }

    /// Asks what to take from a file. `known` are the names, in lower case, of
    /// the servers of the directory.
    pub fn import_choice(
        language: Language,
        name: &str,
        bundle: Bundle,
        into: FolderId,
        known: BTreeSet<String>,
        organisation: &Organisation,
        snippets: &Snippets,
    ) -> Self {
        let mut dialog = Self::new(Kind::Import, &language.import_from(name));
        dialog.language = Some(language);
        let risks = bundle.risks(language.text(Text::Unsorted));
        if !risks.is_empty() {
            dialog
                .body
                .push(language.text(Text::ExchangeRisks).to_owned());
            dialog.body.extend(
                risks
                    .iter()
                    .take(LISTED)
                    .map(|line| crate::ssh::printable(line)),
            );
            if risks.len() > LISTED {
                dialog.body.push(format!("… +{}", risks.len() - LISTED));
            }
        }
        let mut folders = vec![FolderId::ROOT];
        let mut names = vec![language.text(Text::TopFolder).to_owned()];
        for (id, ..) in tree(organisation) {
            folders.push(id);
            names.push(organisation.path(id));
        }
        let chosen = folders.iter().position(|&id| id == into).unwrap_or(0);
        dialog = dialog
            .choosing(
                language.text(Text::ExchangeInto),
                Key::Folder,
                names,
                chosen,
            )
            .choosing(
                language.text(Text::ExchangeDirectory),
                Key::DirectoryServers,
                [Text::ExchangeApply, Text::ExchangeAdd, Text::ExchangeIgnore]
                    .map(|text| language.text(text).to_owned())
                    .into(),
                0,
            )
            .choosing(
                language.text(Text::ExchangeExisting),
                Key::Existing,
                [Text::ExchangeKeep, Text::ExchangeReplace]
                    .map(|text| language.text(text).to_owned())
                    .into(),
                0,
            );
        dialog.exchange = Some(State {
            items: Vec::new(),
            mine: Box::new((organisation.clone(), snippets.clone())),
            file: None,
        });
        let held = &bundle.organisation;
        let used = |place: FolderId| {
            held.servers().any(|server| server.folder == place)
                || held.notes().any(|note| note.folder == place)
        };
        dialog.add_places(
            language,
            held,
            used(FolderId::ROOT),
            used(FolderId::UNSORTED),
        );
        dialog.add_box(Item::Manual, language.text(Text::ExchangeManual), true, 0);
        dialog.head(language.text(Text::ExchangeWhat));
        dialog.add_box(
            Item::Settings,
            language.text(Text::ExchangeTagsSettings),
            true,
            0,
        );
        if !risks.is_empty() {
            dialog.add_box(Item::Risky, language.text(Text::ExchangeRisky), false, 1);
        }
        dialog.add_box(Item::Rules, language.text(Text::RulesButton), true, 0);
        dialog.add_box(Item::TagRules, language.text(Text::TagRulesButton), true, 0);
        dialog.add_box(Item::Views, language.text(Text::ExchangeViews), true, 0);
        dialog.add_snippets(language, &bundle.snippets);
        if let Some(state) = &mut dialog.exchange {
            state.file = Some(Box::new(Source {
                bundle,
                folders,
                known,
            }));
        }
        dialog.set_buttons(
            language,
            &[
                (Text::ImportConfirm, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        // Return alone must not import.
        dialog.focus = dialog.choices.len() + dialog.toggles.len() + 1;
        dialog.recount();
        dialog
    }

    fn add_box(&mut self, item: Item, label: &str, on: bool, indent: usize) {
        self.toggles.push(Toggle {
            label: label.to_owned(),
            on,
            indent,
            heading: None,
            detail: None,
            hint: None,
        });
        if let Some(state) = &mut self.exchange {
            state.items.push(item);
        }
    }

    /// Puts an explanation under the box just added.
    fn explain(&mut self, hint: &str) {
        if let Some(toggle) = self.toggles.last_mut() {
            toggle.hint = Some(hint.to_owned());
        }
    }

    /// Puts a heading above the box just added.
    fn head(&mut self, heading: &str) {
        if let Some(toggle) = self.toggles.last_mut() {
            toggle.heading = Some(heading.to_owned());
        }
    }

    fn add_places(
        &mut self,
        language: Language,
        organisation: &Organisation,
        top: bool,
        unsorted: bool,
    ) {
        self.add_box(Item::AllPlaces, language.text(Text::ExchangeAll), true, 0);
        self.head(language.text(Text::ExchangeFolders));
        for (id, depth, name) in tree(organisation) {
            self.add_box(Item::Place(id), &name, true, depth + 1);
        }
        if top {
            let label = language.text(Text::ExchangeNoFolder);
            self.add_box(Item::Place(FolderId::ROOT), label, true, 1);
        }
        if unsorted {
            let label = language.text(Text::Unsorted);
            self.add_box(Item::Place(FolderId::UNSORTED), label, true, 1);
        }
    }

    fn add_snippets(&mut self, language: Language, snippets: &Snippets) {
        let mut folders = BTreeSet::new();
        for snippet in snippets.all() {
            // Those leading to a folder are shown too.
            let mut path = snippet.folder.as_str();
            folders.insert(path.to_owned());
            while let Some((above, _)) = path.rsplit_once('/') {
                folders.insert(above.to_owned());
                path = above;
            }
        }
        if folders.is_empty() {
            return;
        }
        self.add_box(Item::AllSnippets, language.text(Text::ExchangeAll), true, 0);
        self.head(language.text(Text::SnippetsTitle));
        for path in folders {
            let (label, depth) = match path.rsplit_once('/') {
                _ if path.is_empty() => (language.text(Text::ExchangeNoFolder), 0),
                Some((_, name)) => (name, path.matches('/').count()),
                None => (path.as_str(), 0),
            };
            let label = label.to_owned();
            self.add_box(Item::Snippet(path), &label, true, depth + 1);
        }
        let label = language.text(Text::ExchangeSnippetTags);
        self.add_box(Item::SnippetTags, label, true, 0);
    }

    /// Once a box is ticked or unticked, those under it follow.
    pub(super) fn exchange_ticked(&mut self, rank: usize) {
        let Some(state) = &self.exchange else {
            return;
        };
        let Some(item) = state.items.get(rank) else {
            return;
        };
        let on = self.ticked(rank);
        let depth = self.toggles.get(rank).map_or(0, |toggle| toggle.indent);
        let under: Vec<usize> = match item {
            Item::AllPlaces | Item::AllSnippets => {
                let places = *item == Item::AllPlaces;
                (0..state.items.len())
                    .filter(|&at| match state.items[at] {
                        Item::Place(_) => places,
                        Item::Snippet(_) => !places,
                        _ => false,
                    })
                    .collect()
            }
            // The boxes deeper that follow are those of what it holds.
            Item::Place(_) | Item::Snippet(_) => (rank + 1..state.items.len())
                .take_while(|&at| {
                    matches!(state.items[at], Item::Place(_) | Item::Snippet(_))
                        && self.toggles[at].indent > depth
                })
                .collect(),
            _ => Vec::new(),
        };
        for at in under {
            self.toggles[at].on = on;
        }
        self.recount();
    }

    /// Says anew what an import would do.
    pub(super) fn recount(&mut self) {
        let Some(language) = self.language else {
            return;
        };
        for (rank, detail) in self.details(language).into_iter().enumerate() {
            if let Some(toggle) = self.toggles.get_mut(rank) {
                toggle.detail = detail;
            }
        }
        let (Some((import, source)), Some(state)) = (self.import_chosen(), &self.exchange) else {
            return;
        };
        let (mut organisation, mut snippets) = (*state.mine).clone();
        self.preview = Some(
            match source
                .bundle
                .merge(&import, &source.known, &mut organisation, &mut snippets)
            {
                Ok(done) => language.imported_counts(done.added, done.changed, done.left),
                Err(error) => language.organisation_error(&error),
            },
        );
    }

    /// How much each box stands for and, of a file, how much of it is mine
    /// already.
    fn details(&self, language: Language) -> Vec<Option<String>> {
        let Some(state) = &self.exchange else {
            return Vec::new();
        };
        let (mine, my_snippets) = &*state.mine;
        let source = state.file.as_deref();
        let (held, snippets) = match source {
            Some(source) => (&source.bundle.organisation, &source.bundle.snippets),
            None => (mine, my_snippets),
        };
        let already = source.map(|source| self.already(source, mine, my_snippets));
        let counted = |all: usize, there: usize| {
            (all > 0).then(|| match there {
                0 => all.to_string(),
                _ => language.already_there(all, there),
            })
        };
        let there = |count: fn(&Already) -> usize| already.as_ref().map_or(0, count);
        let (places, _) = self.places();
        state
            .items
            .iter()
            .map(|item| match item {
                Item::Place(place) => {
                    let within = |mut folder: FolderId| loop {
                        if folder == *place {
                            break true;
                        }
                        match held.folder(folder) {
                            // The root is a place of its own, holding no other.
                            Some(found) if found.parent != FolderId::ROOT => folder = found.parent,
                            _ => break false,
                        }
                    };
                    let manual: Vec<_> = held.servers().filter(|s| within(s.folder)).collect();
                    let noted: Vec<_> = held.notes().filter(|n| within(n.folder)).collect();
                    let all = manual.len() + noted.len();
                    let known = already.as_ref().map_or(0, |already| {
                        manual
                            .iter()
                            .filter(|s| already.servers.contains(&s.id))
                            .count()
                            + noted
                                .iter()
                                .filter(|n| already.notes.contains(n.name.as_str()))
                                .count()
                    });
                    Some(counted(all, known).unwrap_or_else(|| "0".to_owned()))
                }
                Item::Manual => counted(held.servers().count(), there(|a| a.servers.len())),
                Item::Directory => counted(held.notes().count(), there(|a| a.notes.len())),
                Item::Rules if source.is_none() => {
                    let all = held.rules().len();
                    let kept = held
                        .rules()
                        .iter()
                        .filter(|rule| places.contains(&rule.folder))
                        .count();
                    (all > 0).then(|| language.of_all(kept, all))
                }
                Item::Rules => counted(held.rules().len(), there(|a| a.rules)),
                Item::TagRules => counted(held.tag_rules().len(), there(|a| a.tag_rules)),
                Item::Views => counted(held.views().count(), there(|a| a.views)),
                Item::Snippet(folder) => {
                    let below = format!("{folder}/");
                    let listed = snippets.all().iter().filter(|s| {
                        s.folder == *folder || (!folder.is_empty() && s.folder.starts_with(&below))
                    });
                    let known = already.as_ref().map_or(0, |already| {
                        listed
                            .clone()
                            .filter(|s| already.snippets.contains(&s.id))
                            .count()
                    });
                    counted(listed.count(), known)
                }
                _ => None,
            })
            .collect()
    }

    /// What of a file is mine already, with the folder chosen to put it in.
    fn already<'a>(
        &self,
        source: &'a Source,
        mine: &Organisation,
        my_snippets: &Snippets,
    ) -> Already<'a> {
        let held = &source.bundle.organisation;
        let chosen = self.chosen(Key::Folder).unwrap_or(0);
        let into = source.folders.get(chosen).copied().unwrap_or_default();
        let under = mine.path(into);
        // Where each folder of the file would go among mine, if it is there.
        let mut targets: BTreeMap<FolderId, FolderId> =
            BTreeMap::from([(FolderId::UNSORTED, FolderId::UNSORTED)]);
        let folders = held.folders().map(|folder| folder.id);
        for folder in folders.chain([FolderId::ROOT]) {
            let path = [under.clone(), held.path(folder)]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("/");
            if let Some(found) = mine.find_folder(&path) {
                targets.insert(folder, found);
            }
        }
        let low = str::to_lowercase;
        let servers: BTreeSet<(FolderId, String)> = mine
            .servers()
            .map(|server| (server.folder, low(&server.name)))
            .collect();
        let views: BTreeSet<String> = mine.views().map(|view| low(&view.name)).collect();
        let snippets: BTreeSet<(String, String)> = my_snippets
            .all()
            .iter()
            .map(|s| (low(&s.folder), low(&s.name)))
            .collect();
        Already {
            servers: held
                .servers()
                .filter(|server| {
                    targets
                        .get(&server.folder)
                        .is_some_and(|&folder| servers.contains(&(folder, low(&server.name))))
                })
                .map(|server| server.id)
                .collect(),
            // A server of the directory is here once listed or noted.
            notes: held
                .notes()
                .filter(|note| {
                    source.known.contains(&low(&note.name)) || mine.note(&note.name).is_some()
                })
                .map(|note| note.name.as_str())
                .collect(),
            rules: held
                .rules()
                .iter()
                .filter(|rule| {
                    targets.get(&rule.folder).is_some_and(|&folder| {
                        mine.rules()
                            .iter()
                            .any(|own| own.folder == folder && own.criterion == rule.criterion)
                    })
                })
                .count(),
            tag_rules: held
                .tag_rules()
                .iter()
                .filter(|rule| {
                    mine.tag_rules()
                        .iter()
                        .any(|own| own.tags == rule.tags && own.criterion == rule.criterion)
                })
                .count(),
            views: held
                .views()
                .filter(|view| views.contains(&low(&view.name)))
                .count(),
            snippets: source
                .bundle
                .snippets
                .all()
                .iter()
                .filter(|s| snippets.contains(&(low(&s.folder), low(&s.name))))
                .map(|s| s.id)
                .collect(),
        }
    }

    fn on(&self, wanted: &Item) -> bool {
        self.exchange.as_ref().is_some_and(|state| {
            state
                .items
                .iter()
                .position(|item| item == wanted)
                .is_some_and(|rank| self.ticked(rank))
        })
    }

    fn places(&self) -> (BTreeSet<FolderId>, BTreeSet<String>) {
        let mut places = BTreeSet::new();
        let mut snippets = BTreeSet::new();
        let items = self.exchange.iter().flat_map(|state| &state.items);
        for (rank, item) in items.enumerate() {
            match item {
                Item::Place(folder) if self.ticked(rank) => {
                    places.insert(*folder);
                }
                Item::Snippet(folder) if self.ticked(rank) => {
                    snippets.insert(folder.clone());
                }
                _ => {}
            }
        }
        (places, snippets)
    }

    /// What a button asks, in these dialogs.
    pub fn exchange_step(&self, role: Role) -> Option<ExchangeStep> {
        match (self.kind, role) {
            (Kind::Exchange, Role::Accept) => Some(ExchangeStep::ChooseFile),
            (Kind::Exchange, Role::Export) => Some(ExchangeStep::AskExport),
            (Kind::Export, Role::Accept) => Some(ExchangeStep::Write),
            (Kind::Import, Role::Accept) => Some(ExchangeStep::Take),
            _ => None,
        }
    }

    /// What is to be written.
    pub fn selection(&self) -> Selection {
        let (places, snippets) = self.places();
        Selection {
            places,
            snippets,
            manual: self.on(&Item::Manual),
            directory: self.on(&Item::Directory),
            tags: self.on(&Item::Tags),
            settings: self.on(&Item::Settings),
            accounts: self.on(&Item::Accounts),
            commands: self.on(&Item::Commands),
            rules: self.on(&Item::Rules),
            tag_rules: self.on(&Item::TagRules),
            views: self.on(&Item::Views),
            snippet_tags: self.on(&Item::SnippetTags),
        }
    }

    fn import_chosen(&self) -> Option<(Import, &Source)> {
        let source = self.exchange.as_ref()?.file.as_deref()?;
        let (places, snippets) = self.places();
        let chosen = |key| self.chosen(key).unwrap_or(0);
        let import = Import {
            places,
            snippets,
            manual: self.on(&Item::Manual),
            settings: self.on(&Item::Settings),
            risky: self.on(&Item::Settings) && self.on(&Item::Risky),
            rules: self.on(&Item::Rules),
            tag_rules: self.on(&Item::TagRules),
            views: self.on(&Item::Views),
            snippet_tags: self.on(&Item::SnippetTags),
            directory: match chosen(Key::DirectoryServers) {
                0 => DirectoryServers::Apply,
                1 => DirectoryServers::Add,
                _ => DirectoryServers::Ignore,
            },
            replace: chosen(Key::Existing) == 1,
            into: source
                .folders
                .get(chosen(Key::Folder))
                .copied()
                .unwrap_or_default(),
        };
        Some((import, source))
    }

    /// The file read and what is to be taken from it.
    pub fn import_asked(&self) -> Option<(Bundle, Import, BTreeSet<String>)> {
        let (import, source) = self.import_chosen()?;
        Some((source.bundle.clone(), import, source.known.clone()))
    }
}

/// The names, in lower case, of the servers of the directory among `servers`.
pub fn directory_names<'a>(servers: impl Iterator<Item = &'a ServerId>) -> BTreeSet<String> {
    servers
        .filter_map(|id| match id {
            ServerId::Discovered(name) => Some(name.to_lowercase()),
            ServerId::Manual(_) => None,
        })
        .collect()
}
