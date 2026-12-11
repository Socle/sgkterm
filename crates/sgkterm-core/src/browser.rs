// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page of the servers, without its drawing: its cards, its folders, the
//! servers it lists, what the keyboard does, and the forms its buttons open.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::SystemTime,
};

use crate::{
    dialog::{Dialog, MENU_IDENTITIES, TagOrigin, TextField},
    discovery::Access,
    i18n::{Language, Text},
    inventory::{
        Alert, AlertColour, Catalog, Duplicate, Entry, FolderId, Group, Inventory, Organisation,
        Query, ServerId, folder_term, searched,
    },
    recent::Destination,
    selection::Selection,
    ssh::{Defaults, SettingOrigin, applied, printable, route},
    workspaces::Workspaces,
};

/// Most servers listed at once: more would slow the drawing down, and nobody
/// reads that far.
const SHOWN: usize = 200;
/// Most destinations connected to lately offered as cards.
const RECENT: usize = 6;
/// The buttons drawn beside the search, at the top.
const TOP: [BrowserAction; 3] = [
    BrowserAction::LocalTerminal,
    BrowserAction::QuickConnect,
    BrowserAction::NewServer,
];
/// What a right click on a server offers, among what can act.
const MENU: [BrowserAction; 9] = [
    BrowserAction::Connect,
    BrowserAction::Beside,
    BrowserAction::Diagnose,
    BrowserAction::OpenAs,
    BrowserAction::EditServer,
    BrowserAction::CopyServer,
    BrowserAction::Move,
    BrowserAction::Tags,
    BrowserAction::Delete,
];

/// What the screen is drawn from.
pub struct BrowserState<'a> {
    /// The discovered servers.
    pub inventory: &'a Inventory,
    /// What the user made of the inventory.
    pub organisation: &'a Organisation,
    /// What a destination leaves unsaid, with the servers of the inventory.
    pub defaults: &'a Defaults,
    /// Whether the directory is being read.
    pub running: bool,
    /// Why the last reading failed.
    pub error: Option<String>,
    /// Whether a valid ticket allows reading.
    pub ticket: bool,
}

/// What part of the inventory is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every server.
    All,
    /// A folder, with what its folders hold.
    Folder(FolderId),
    /// A saved search, by what designates it.
    View(u64),
}

/// What a row of the tree can do about the folders it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// It holds no folder: nothing to show or hide.
    Leaf,
    /// The folders it holds are shown below it.
    Open,
    /// The folders it holds are hidden.
    Closed,
}

/// A row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What it lists.
    pub scope: Scope,
    /// Its name.
    pub label: String,
    /// How many folders hold it.
    pub depth: usize,
    /// How many servers it lists.
    pub count: usize,
    /// Whether the folders it holds are shown.
    pub fold: Fold,
}

/// A listed server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its name.
    pub name: String,
    /// What else is known of it.
    pub detail: String,
    /// Its warning.
    pub alert: Option<Alert>,
    /// Whether it is among those acted on together.
    pub marked: bool,
}

/// A setting of the chosen server, said apart from where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetLine {
    /// What is set.
    pub label: String,
    /// To what.
    pub value: String,
    /// Where it was set.
    pub origin: String,
    /// Whether nothing set it: the usual value applies.
    pub usual: bool,
}

/// A tag of the chosen server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetTag {
    /// What it says.
    pub name: String,
    /// Where it comes from; the nearest to the server when several give it.
    pub origin: TagOrigin,
}

/// What the page says of the chosen server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// Its name.
    pub name: String,
    /// The host name or address connected to.
    pub address: String,
    /// Its warning.
    pub alert: Option<Alert>,
    /// Its tags, those of its folders and its groups, each once.
    pub tags: Vec<SheetTag>,
    /// What applies to it.
    pub settings: Vec<SheetLine>,
    /// What would prevent opening it.
    pub problem: Option<String>,
}

/// What a card of the page stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileKind {
    /// A folder of the top, whose card shows its servers.
    Folder(FolderId),
    /// A destination connected to lately.
    Recent(Destination),
    /// A workspace, by its name.
    Workspace(String),
}

/// A card of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// What it stands for.
    pub kind: TileKind,
    /// Its name.
    pub title: String,
    /// What else is said of it.
    pub detail: String,
    /// The warning colour of a folder, when it has one.
    pub colour: Option<AlertColour>,
}

/// What the buttons of the screen do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAction {
    /// Opens the chosen server, or those marked together.
    Connect,
    /// Opens them beside the current terminal.
    Beside,
    /// Adds a manual server.
    NewServer,
    /// Changes the chosen server.
    EditServer,
    /// Opens the form of a new server, filled with what the chosen one has.
    CopyServer,
    /// Puts servers in another folder.
    Move,
    /// Removes manual servers.
    Delete,
    /// Puts and takes off tags.
    Tags,
    /// Marks every server listed, or none of them.
    SelectAll,
    /// Saves what is searched.
    SaveView,
    /// Removes the view shown.
    DeleteView,
    /// Shows the filing rules.
    Rules,
    /// Adds a filing rule, from the rules.
    AddRule,
    /// Shows the rules giving tags.
    TagRules,
    /// Shows the identities.
    Identities,
    /// Proposes merging duplicates.
    Duplicates,
    /// Imports servers from a file.
    Import,
    /// Makes a folder.
    NewFolder,
    /// Changes the folder shown.
    EditFolder,
    /// Removes the folder shown.
    DeleteFolder,
    /// Reads the directory again.
    Refresh,
    /// Chooses the realm and directory.
    Directory,
    /// Confirms the removal of servers.
    Remove,
    /// Keeps the servers that would be removed.
    Keep,
    /// Follows the connection to the chosen server step by step.
    Diagnose,
    /// Opens the chosen server with an identity other than its default one.
    OpenAs,
    /// Opens every server of a folder or of a tag.
    OpenAll,
    /// Runs a command on every server of a folder or of a tag.
    RunAll,
    /// Opens a terminal of this computer.
    LocalTerminal,
    /// Asks for a destination, with its jump hosts and key file.
    QuickConnect,
    /// Opens the chosen card; no button does that.
    OpenTile,
    /// Leaves the page; no button does that, the Escape key does.
    Close,
}

impl BrowserAction {
    /// Whether it manages the inventory, rather than acting on servers: its
    /// button goes with the folders.
    pub fn manages(self) -> bool {
        matches!(
            self,
            Self::NewFolder
                | Self::EditFolder
                | Self::DeleteFolder
                | Self::SaveView
                | Self::DeleteView
                | Self::Rules
                | Self::AddRule
                | Self::TagRules
                | Self::Identities
                | Self::Duplicates
                | Self::Import
                | Self::Refresh
                | Self::Directory
                | Self::Remove
                | Self::Keep
        )
    }

    /// Whether its button stands beside the search.
    pub fn tops(self) -> bool {
        TOP.contains(&self)
    }

    fn label(self) -> Text {
        match self {
            Self::Connect => Text::Connect,
            Self::Beside => Text::OpenBeside,
            Self::NewServer => Text::NewServer,
            Self::EditServer => Text::EditButton,
            Self::CopyServer => Text::CopyServerButton,
            Self::Move => Text::MoveButton,
            Self::Delete => Text::DeleteButton,
            Self::Tags => Text::TagsButton,
            Self::SelectAll => Text::SelectAll,
            Self::SaveView => Text::SaveView,
            Self::DeleteView => Text::DeleteView,
            Self::Rules => Text::RulesButton,
            Self::AddRule => Text::AddRule,
            Self::TagRules => Text::TagRulesButton,
            Self::Identities => Text::IdentitiesButton,
            Self::Duplicates => Text::Duplicates,
            Self::Import => Text::ExchangeButton,
            Self::NewFolder => Text::NewFolder,
            Self::EditFolder => Text::EditFolder,
            Self::DeleteFolder => Text::DeleteFolder,
            Self::Refresh => Text::Refresh,
            Self::Directory => Text::DirectoryButton,
            Self::Remove => Text::RemoveThem,
            Self::Keep => Text::KeepThem,
            Self::Diagnose => Text::DiagnoseButton,
            Self::OpenAs => Text::OpenAsButton,
            // Said with how many it opens.
            Self::OpenAll => Text::OpenThem,
            // Said with how many it runs on.
            Self::RunAll => Text::GroupRunButton,
            Self::LocalTerminal => Text::LocalChoice,
            Self::QuickConnect => Text::QuickConnect,
            Self::OpenTile => Text::Connect,
            Self::Close => Text::Close,
        }
    }
}

/// A way of opening servers that *Connect with…* lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAsItem {
    /// What the menu says.
    pub label: String,
    /// The identity, by name; empty for the settings as they are.
    pub identity: String,
}

/// A button of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserButton {
    /// Its text.
    pub label: String,
    /// What it does.
    pub action: BrowserAction,
}

/// What has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The search.
    Search,
    /// The cards.
    Tiles,
    /// The folders.
    Tree,
    /// The servers.
    List,
    /// A button, by its rank.
    Button(usize),
}

/// The screen of the inventory.
pub struct Browser {
    /// Its title.
    pub title: String,
    /// Where the discovered servers come from, what waits and what is marked.
    pub status: Vec<String>,
    /// The same without what is marked.
    standing: Vec<String>,
    /// What went wrong.
    pub error: Option<String>,
    /// What is searched.
    pub search: TextField,
    /// The buttons that can act.
    pub buttons: Vec<BrowserButton>,
    language: Language,
    defaults: Defaults,
    /// The folders shown, from the top.
    rows: Vec<Row>,
    /// Every folder, shown or not: the cards are made from them.
    all_rows: Vec<Row>,
    /// The folders whose own folders are hidden.
    collapsed: BTreeSet<FolderId>,
    scope: Scope,
    /// What a search looks into, for each server of the catalog.
    texts: Vec<String>,
    /// The servers of the scope that match, by their rank in the catalog.
    matching: Vec<usize>,
    /// The chosen line, and the servers acted on together.
    selection: Selection<ServerId>,
    zone: Zone,
    /// Whether a removal waits to be confirmed.
    awaiting: bool,
    /// The manual servers that could be merged into discovered ones.
    duplicates: Vec<Duplicate>,
    /// Every card, shown or not.
    tiles: Vec<Tile>,
    /// The chosen card.
    tile: usize,
    /// How many servers stand side by side, as the page is drawn.
    columns: usize,
    /// The folder or tag a right click is on.
    pointed: Option<Group>,
    /// The destinations connected to lately, the latest first.
    recent: Vec<Destination>,
    /// The workspaces, each with how many tabs it opens.
    workspaces: Vec<(String, usize)>,
}

impl Browser {
    /// The screen, showing every server.
    pub fn new(language: Language, state: &BrowserState, now: SystemTime) -> Self {
        let mut browser = Self {
            title: language.text(Text::InventoryTitle).to_owned(),
            status: Vec::new(),
            standing: Vec::new(),
            error: None,
            search: TextField::default(),
            buttons: Vec::new(),
            language,
            defaults: state.defaults.clone(),
            rows: Vec::new(),
            all_rows: Vec::new(),
            collapsed: BTreeSet::new(),
            scope: Scope::All,
            texts: Vec::new(),
            matching: Vec::new(),
            selection: Selection::default(),
            zone: Zone::Search,
            awaiting: false,
            duplicates: Vec::new(),
            tiles: Vec::new(),
            tile: 0,
            columns: 1,
            pointed: None,
            recent: Vec::new(),
            workspaces: Vec::new(),
        };
        browser.show(language, state, now);
        browser
    }

    /// Draws the screen anew, keeping the folder shown, what is searched and the
    /// chosen server.
    pub fn show(&mut self, language: Language, state: &BrowserState, now: SystemTime) {
        let chosen = self.chosen().cloned();
        self.language = language;
        self.defaults = state.defaults.clone();
        self.title = language.text(Text::InventoryTitle).to_owned();
        self.error = state.error.as_deref().map(printable);
        let inventory = state.inventory;
        self.standing =
            vec![language.inventory_status(state.running, state.ticket, inventory, now)];
        // What was never read already says that a ticket is needed.
        if !state.ticket && !state.running && inventory.read_at().is_some() {
            self.standing.push(language.text(Text::ListKept).to_owned());
        }
        let unverified =
            |server: &crate::inventory::InventoryServer| server.access == Access::Unverified;
        if inventory.servers().iter().any(unverified) {
            let why = if inventory.kind().has_rules() {
                Text::RulesUnread
            } else {
                Text::NoRulesPublished
            };
            self.standing.push(language.text(why).to_owned());
        }
        let config = &self.defaults.config;
        self.duplicates = state
            .organisation
            .duplicates(inventory, |link| config.host(link));
        self.awaiting = !inventory.awaiting().is_empty();
        if self.awaiting {
            self.standing
                .push(language.awaiting_removal(inventory.awaiting()));
        }
        let catalog = &self.defaults.catalog;
        self.texts = catalog.entries().iter().map(searched).collect();
        self.all_rows = tree(language, catalog, &self.texts);
        self.collapsed
            .retain(|folder| catalog.folder(*folder).is_some());
        self.show_rows();
        if !self.reveal(self.scope) {
            self.scope = Scope::All;
        }
        self.list();
        if let Some(chosen) = chosen {
            let catalog = &self.defaults.catalog;
            let found = self.matching.iter().take(SHOWN).position(|&rank| {
                catalog
                    .entries()
                    .get(rank)
                    .is_some_and(|entry| entry.id == chosen)
            });
            self.selection.cursor = found.unwrap_or(0);
        }
        self.deal();
        self.offer();
    }

    /// Offers cards for the destinations connected to lately and the
    /// workspaces, besides those of the folders.
    pub fn set_shortcuts(&mut self, recent: &[Destination], workspaces: &Workspaces) {
        self.recent = recent.iter().take(RECENT).cloned().collect();
        self.workspaces = workspaces
            .all()
            .iter()
            .map(|workspace| (workspace.name.clone(), workspace.tabs.len()))
            .collect();
        self.deal();
        self.offer();
    }

    /// Makes the cards of what is shown: from every server, the folders of
    /// the top, the destinations and the workspaces; from a folder, those it
    /// holds.
    fn deal(&mut self) {
        let language = self.language;
        let catalog = &self.defaults.catalog;
        let parent = match self.scope {
            Scope::All => Some(FolderId::ROOT),
            Scope::Folder(folder) => Some(folder),
            Scope::View(_) => None,
        };
        let folders = self.all_rows.iter().filter_map(|row| {
            let Scope::Folder(id) = row.scope else {
                return None;
            };
            let folder = catalog.folder(id)?;
            (id != FolderId::UNSORTED && Some(folder.parent) == parent).then(|| Tile {
                kind: TileKind::Folder(id),
                title: printable(&row.label),
                detail: language.server_count(row.count),
                colour: warning(catalog, id),
            })
        });
        let everything = self.scope == Scope::All;
        let recent = self.recent.iter().map(|destination| Tile {
            kind: TileKind::Recent(destination.clone()),
            title: printable(&destination.server),
            detail: printable(&destination.jumps),
            colour: None,
        });
        let workspaces = self.workspaces.iter().map(|(name, tabs)| Tile {
            kind: TileKind::Workspace(name.clone()),
            title: printable(name),
            detail: language.tab_count(*tabs),
            colour: None,
        });
        self.tiles = folders
            .chain(recent.filter(|_| everything))
            .chain(workspaces.filter(|_| everything))
            .collect();
        if self.tile >= self.tiles.len() {
            self.tile = 0;
        }
    }

    /// The cards shown: none while a search narrows the list, which then has
    /// the room.
    pub fn tiles(&self) -> &[Tile] {
        if self.search.text().trim().is_empty() {
            &self.tiles
        } else {
            &[]
        }
    }

    /// The way from every server to what is shown: each step with the rank of
    /// its row and its name.
    pub fn path(&self) -> Vec<(usize, String)> {
        let step = |(rank, row): (usize, &Row)| (rank, printable(&row.label));
        let Some(shown) = self.rows.iter().position(|row| row.scope == self.scope) else {
            return Vec::new();
        };
        let mut path = vec![step((shown, &self.rows[shown]))];
        // The folder holding a row is the last one less deep before it.
        let mut depth = self.rows[shown].depth;
        for rank in (0..shown).rev() {
            let row = &self.rows[rank];
            if row.depth < depth && matches!(row.scope, Scope::Folder(_)) {
                depth = row.depth;
                path.push(step((rank, row)));
            }
        }
        if shown != 0
            && let Some(all) = self.rows.first()
        {
            path.push(step((0, all)));
        }
        path.reverse();
        path
    }

    /// Says how many servers the page draws side by side.
    pub fn set_columns(&mut self, columns: usize) {
        self.columns = columns.max(1);
    }

    /// Moves along a line of servers, and from line to line, round at the ends
    /// of the list.
    pub fn across(&mut self, forward: bool) {
        if self.zone == Zone::List {
            let count = self.shown();
            self.selection.step(forward, count);
            self.offer();
        }
    }

    /// The rank of the chosen card.
    pub fn tile_cursor(&self) -> usize {
        self.tile
    }

    /// The chosen card.
    pub fn chosen_tile(&self) -> Option<&Tile> {
        self.tiles.get(self.tile)
    }

    /// Chooses a card without opening it, as a right click does.
    pub fn choose_tile(&mut self, rank: usize) {
        if rank < self.tiles().len() {
            self.tile = rank;
            self.zone = Zone::Tiles;
        }
    }

    /// Whether the choice is on a server, not on a card above them: only one
    /// thing looks chosen.
    pub fn server_chosen(&self) -> bool {
        self.zone != Zone::Tiles
    }

    /// Chooses a card, and says what is left to do: that of a folder shows its
    /// servers here, another is opened by whoever draws the page.
    pub fn click_tile(&mut self, rank: usize) -> Option<BrowserAction> {
        let kind = self.tiles().get(rank)?.kind.clone();
        self.tile = rank;
        if let TileKind::Folder(folder) = kind {
            // A folder shown by its card is shown in the tree too.
            self.reveal(Scope::Folder(folder));
            let row = self
                .rows
                .iter()
                .position(|row| row.scope == Scope::Folder(folder))?;
            self.select_row(row);
            self.zone = Zone::List;
            return None;
        }
        self.zone = Zone::Tiles;
        Some(BrowserAction::OpenTile)
    }

    /// An account and an address typed in the search, when it lists no server:
    /// they are what to connect to.
    pub fn typed(&self) -> Option<&str> {
        let text = self.search.text().trim();
        let (account, address) = text.split_once('@')?;
        let whole = !account.is_empty() && !address.is_empty();
        (whole && !text.contains(char::is_whitespace) && self.matching.is_empty()).then_some(text)
    }

    /// Chooses the server a right click is on: alone, unless it is among those
    /// marked, which then all stay so.
    pub fn open_menu(&mut self, rank: usize) {
        self.pointed = None;
        let marked = self
            .matching
            .get(rank)
            .and_then(|&entry| self.defaults.catalog.entries().get(entry))
            .is_some_and(|entry| self.selection.marked.contains(&entry.id));
        if marked {
            self.select_line(rank);
        } else {
            self.click_line(rank);
        }
    }

    /// The folder or tag a right click is on, to be shown as such.
    pub fn pointed(&self) -> Option<&Group> {
        self.pointed.as_ref()
    }

    /// Chooses the folder or tag a right click is on.
    pub fn open_group_menu(&mut self, group: Group) {
        self.pointed = Some(group);
    }

    /// Lets go of what a right click was on.
    pub fn close_menu(&mut self) {
        self.pointed = None;
    }

    /// What opening all would open: what a right click is on, else the folder
    /// shown when it holds several servers.
    pub fn group(&self) -> Option<Group> {
        if let Some(pointed) = &self.pointed {
            return Some(pointed.clone());
        }
        let Scope::Folder(folder) = self.scope else {
            return None;
        };
        let group = Group::Folder(folder);
        (self.defaults.catalog.members(&group).len() > 1).then_some(group)
    }

    /// The button opening every server of a group.
    fn open_all(&self, group: &Group) -> BrowserButton {
        let count = self.defaults.catalog.members(group).len();
        BrowserButton {
            label: self.language.open_all(count),
            action: BrowserAction::OpenAll,
        }
    }

    /// The button running a command on every server of a group.
    fn run_all(&self, group: &Group) -> BrowserButton {
        let count = self.defaults.catalog.members(group).len();
        BrowserButton {
            label: self.language.run_all(count),
            action: BrowserAction::RunAll,
        }
    }

    /// What a right click offers: on a folder, to open all it holds and what
    /// manages it; on a tag, to open all that carries it; on a server, what
    /// acts on it.
    pub fn menu(&self) -> Vec<BrowserButton> {
        if let Some(group) = &self.pointed {
            let mut entries = Vec::new();
            if !self.defaults.catalog.members(group).is_empty() {
                entries.extend([self.open_all(group), self.run_all(group)]);
            }
            if let Group::Folder(folder) = group {
                // Where discovered servers arrive is neither removed nor holds
                // another folder.
                let actions: &[BrowserAction] = if *folder == FolderId::UNSORTED {
                    &[BrowserAction::EditFolder]
                } else {
                    &[
                        BrowserAction::NewFolder,
                        BrowserAction::EditFolder,
                        BrowserAction::DeleteFolder,
                    ]
                };
                entries.extend(actions.iter().map(|&action| BrowserButton {
                    label: self.language.text(action.label()).to_owned(),
                    action,
                }));
            }
            return entries;
        }
        MENU.iter()
            .filter_map(|&action| {
                self.buttons
                    .iter()
                    .find(|button| button.action == action)
                    .cloned()
            })
            .collect()
    }

    /// Gathers the servers of the scope that answer the search.
    fn list(&mut self) {
        let catalog = &self.defaults.catalog;
        let narrow = Query::new(self.search.text(), catalog);
        let view = match self.scope {
            Scope::View(id) => catalog.views().iter().find(|view| view.id == id),
            Scope::All | Scope::Folder(_) => None,
        };
        let view = view.map(|view| Query::new(&view.query, catalog));
        self.matching = catalog
            .entries()
            .iter()
            .zip(&self.texts)
            .enumerate()
            .filter(|(_, (entry, text))| {
                let held = match self.scope {
                    Scope::Folder(folder) => catalog.is_within(entry.folder, folder),
                    Scope::All => true,
                    Scope::View(_) => view
                        .as_ref()
                        .is_some_and(|view| view.matches_text(entry, text)),
                };
                held && narrow.matches_text(entry, text)
            })
            .map(|(rank, _)| rank)
            .collect();
        self.selection.cursor = 0;
        // Nothing is acted on that is not listed.
        if !self.selection.marked.is_empty() {
            let listed: BTreeSet<&ServerId> = self
                .matching
                .iter()
                .filter_map(|&rank| catalog.entries().get(rank))
                .map(|entry| &entry.id)
                .collect();
            self.selection.marked.retain(|id| listed.contains(id));
        }
    }

    /// Whether the servers can be opened with an identity: one has always a way
    /// to make it, several need one they all have.
    fn share_identity(&self, acted: &[ServerId]) -> bool {
        let catalog = &self.defaults.catalog;
        let mut entries = acted.iter().filter_map(|id| catalog.entry(id));
        let Some(first) = entries.next() else {
            return false;
        };
        let mut common = catalog.identities_for(first);
        let mut several = false;
        for entry in entries {
            several = true;
            let held = catalog.identities_for(entry);
            common.retain(|known| held.contains(known));
        }
        !several || !common.is_empty()
    }

    /// What *Connect with…* lists in a menu: the settings as they are, then the
    /// identities the servers acted on share. `None` when a window serves
    /// better: there is none to choose from yet, or too many for a menu.
    pub fn open_as_menu(&self) -> Option<Vec<OpenAsItem>> {
        let catalog = &self.defaults.catalog;
        let acted = self.acted_on();
        let entries: Vec<&Entry> = acted.iter().filter_map(|id| catalog.entry(id)).collect();
        let choices = Dialog::open_as_choices(self.language, &entries, &self.defaults)?;
        if choices.identities.is_empty() || choices.identities.len() > MENU_IDENTITIES {
            return None;
        }
        let mut items = vec![OpenAsItem {
            label: choices.usual,
            identity: String::new(),
        }];
        items.extend(choices.identities.into_iter().map(|name| OpenAsItem {
            label: crate::ssh::printable(&name),
            identity: name,
        }));
        Some(items)
    }

    /// The servers *Connect with…* opens, as they are designated.
    pub fn open_as_servers(&self) -> Vec<String> {
        let catalog = &self.defaults.catalog;
        self.acted_on()
            .iter()
            .filter_map(|id| catalog.entry(id))
            .map(|entry| catalog.designation(entry))
            .collect()
    }

    /// The buttons that can act on what is shown, chosen and marked.
    fn offer(&mut self) {
        use BrowserAction as Action;
        let chosen = self.chosen().is_some();
        let typed = self.typed().is_some();
        let acted = self.acted_on();
        let mut actions = TOP.to_vec();
        if chosen || typed {
            actions.extend([Action::Connect, Action::Beside]);
            if typed || acted.len() == 1 {
                actions.push(Action::Diagnose);
            }
            // Several servers share the identities they all have.
            if self.entry().is_some() && self.share_identity(&acted) {
                actions.push(Action::OpenAs);
            }
        }
        if chosen {
            actions.push(Action::EditServer);
        }
        if chosen && acted.len() == 1 {
            actions.push(Action::CopyServer);
        }
        if !acted.is_empty() {
            actions.extend([Action::Move, Action::Tags]);
        }
        if acted.iter().any(|id| matches!(id, ServerId::Manual(_))) {
            actions.push(Action::Delete);
        }
        if chosen {
            actions.push(Action::SelectAll);
        }
        if !self.search.text().trim().is_empty() {
            actions.push(Action::SaveView);
        }
        if matches!(self.scope, Scope::Folder(_)) && self.group().is_some() {
            actions.push(Action::OpenAll);
        }
        actions.push(Action::NewFolder);
        match self.scope {
            Scope::Folder(FolderId::UNSORTED) => actions.push(Action::EditFolder),
            Scope::Folder(_) => actions.extend([Action::EditFolder, Action::DeleteFolder]),
            Scope::View(_) => actions.push(Action::DeleteView),
            Scope::All => {}
        }
        actions.extend([Action::Rules, Action::TagRules, Action::Identities]);
        if !self.duplicates.is_empty() {
            actions.push(Action::Duplicates);
        }
        actions.extend([Action::Import, Action::Refresh, Action::Directory]);
        if self.awaiting {
            actions.extend([Action::Remove, Action::Keep]);
        }
        // What has the keyboard is a button, not its rank.
        let focused = match self.zone {
            Zone::Button(rank) => self.buttons.get(rank).map(|button| button.action),
            _ => None,
        };
        if let Some(focused) = focused {
            let kept = actions.iter().position(|&action| action == focused);
            self.zone = kept.map_or(Zone::Search, Zone::Button);
        }
        self.buttons = actions
            .into_iter()
            .map(|action| {
                if action == Action::OpenAll
                    && let Some(group) = self.group()
                {
                    return self.open_all(&group);
                }
                let text = if action == Action::SelectAll && self.all_marked() {
                    Text::SelectNone
                } else {
                    action.label()
                };
                let mut label = self.language.text(text).to_owned();
                if action == Action::Duplicates {
                    label = format!("{label} ({})", self.duplicates.len());
                }
                BrowserButton { label, action }
            })
            .collect();
        self.status.clone_from(&self.standing);
        if !self.selection.marked.is_empty() {
            let marked = self.language.marked(self.selection.marked.len());
            self.status.push(marked);
        }
    }

    /// The servers the buttons act on: those marked, else the chosen one.
    pub fn acted_on(&self) -> Vec<ServerId> {
        if self.typed().is_some() {
            return Vec::new();
        }
        if self.selection.marked.is_empty() {
            return self.chosen().cloned().into_iter().collect();
        }
        self.matching
            .iter()
            .filter_map(|&rank| self.defaults.catalog.entries().get(rank))
            .map(|entry| &entry.id)
            .filter(|id| self.selection.marked.contains(id))
            .cloned()
            .collect()
    }

    /// Changes the selection among the listed servers, then offers what can act
    /// on it.
    fn select(
        &mut self,
        change: impl FnOnce(&mut Selection<ServerId>, &dyn Fn(usize) -> Option<ServerId>),
    ) {
        let (matching, catalog) = (&self.matching, &self.defaults.catalog);
        let id = |rank: usize| {
            let entry = catalog.entries().get(*matching.get(rank)?)?;
            Some(entry.id.clone())
        };
        change(&mut self.selection, &id);
        self.offer();
    }

    /// Chooses a line and selects its server alone, as a click does.
    pub fn click_line(&mut self, rank: usize) {
        if rank < self.shown() {
            self.zone = Zone::List;
            self.select(|selection, _| selection.click(rank));
        }
    }

    /// Lets go of the selection once a form acted on it.
    pub fn applied(&mut self, form: &Dialog) {
        if form.acts_on_selection() {
            self.clear_marks();
        }
    }

    /// Marks the chosen server, or unmarks it.
    pub fn mark(&mut self) {
        self.select(|selection, id| selection.toggle(id(selection.cursor)));
    }

    /// Adds a line to the selection or takes it out, as a Command-click does:
    /// the server merely highlighted until then is part of it.
    pub fn mark_line(&mut self, rank: usize) {
        if rank < self.shown() {
            self.zone = Zone::List;
            self.select(|selection, id| selection.command_click(rank, id));
        }
    }

    /// Marks every line from the chosen one to another, which is chosen.
    pub fn mark_to(&mut self, rank: usize) {
        if rank < self.shown() {
            self.zone = Zone::List;
            self.select(|selection, id| selection.extend_to(rank, id));
        }
    }

    /// Marks every server listed, shown or not.
    pub fn mark_all(&mut self) {
        let count = self.matching.len();
        self.select(|selection, id| {
            selection.marked.extend((0..count).filter_map(id));
        });
    }

    /// Unmarks everything, and says whether anything was marked.
    pub fn clear_marks(&mut self) -> bool {
        let any = self.selection.clear();
        self.offer();
        any
    }

    /// Whether every server listed is marked.
    fn all_marked(&self) -> bool {
        !self.matching.is_empty() && self.selection.marked.len() == self.matching.len()
    }

    /// Marks every server listed, or unmarks them when all are marked.
    pub fn select_all(&mut self) {
        if self.all_marked() {
            self.clear_marks();
        } else {
            self.mark_all();
        }
    }

    /// The view that would keep what is listed.
    fn query(&self) -> String {
        let catalog = &self.defaults.catalog;
        let scope = match self.scope {
            Scope::All => None,
            Scope::Folder(FolderId::UNSORTED) => Some(folder_term("unsorted")),
            Scope::Folder(folder) => Some(folder_term(&catalog.path(folder))),
            Scope::View(id) => catalog
                .views()
                .iter()
                .find(|view| view.id == id)
                .map(|view| view.query.clone()),
        };
        let searched = self.search.text().trim();
        match scope {
            Some(scope) => format!("{scope} {searched}"),
            None => searched.to_owned(),
        }
    }

    /// The folders, from the top.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// What is listed.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Lists again what was listed, as when the page is shown anew; nothing
    /// changes if that is gone.
    pub fn restore_scope(&mut self, scope: Scope) {
        if self.reveal(scope) {
            self.scope = scope;
            self.list();
            self.deal();
            self.offer();
        }
    }

    /// Takes back what was typed in the search of the page shown before, and
    /// lists what it finds.
    pub fn restore_search(&mut self, search: &TextField) {
        self.search = search.clone();
        self.searched();
    }

    /// Hides the folders of a folder of the tree. Nothing changes, and false
    /// is said, for a row that holds none or whose folders are already hidden.
    /// What was shown stays so unless it is among them: the folder is shown
    /// instead.
    pub fn collapse_row(&mut self, rank: usize) -> bool {
        self.fold_row(rank, Fold::Open)
    }

    /// Shows the folders of a folder of the tree again.
    pub fn expand_row(&mut self, rank: usize) -> bool {
        self.fold_row(rank, Fold::Closed)
    }

    /// Hides the folders of the folder shown.
    pub fn collapse_shown(&mut self) -> bool {
        self.shown_rank()
            .is_some_and(|rank| self.collapse_row(rank))
    }

    /// Shows the folders of the folder shown.
    pub fn expand_shown(&mut self) -> bool {
        self.shown_rank().is_some_and(|rank| self.expand_row(rank))
    }

    /// The rank of the row of what is shown.
    fn shown_rank(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.scope == self.scope)
    }

    /// Hides or shows the folders of a folder of the tree, whichever it is
    /// not doing.
    pub fn toggle_row(&mut self, rank: usize) -> bool {
        match self.rows.get(rank).map(|row| row.fold) {
            Some(Fold::Open) => self.collapse_row(rank),
            Some(Fold::Closed) => self.expand_row(rank),
            Some(Fold::Leaf) | None => false,
        }
    }

    /// Changes a row that is `from` into the other state; whether it was.
    fn fold_row(&mut self, rank: usize, from: Fold) -> bool {
        let Some(Row {
            scope: Scope::Folder(folder),
            fold,
            ..
        }) = self.rows.get(rank)
        else {
            return false;
        };
        if *fold != from {
            return false;
        }
        let folder = *folder;
        if from == Fold::Open {
            self.collapsed.insert(folder);
        } else {
            self.collapsed.remove(&folder);
        }
        self.show_rows();
        // What a folder hid is not shown any more: its folder is.
        if !self.rows.iter().any(|row| row.scope == self.scope) {
            self.scope = Scope::Folder(folder);
            self.list();
            self.deal();
            self.offer();
        }
        true
    }

    /// Makes the rows shown from all of them, leaving out the folders of
    /// those collapsed.
    fn show_rows(&mut self) {
        let mut hidden_below: Option<usize> = None;
        let mut rows = Vec::with_capacity(self.all_rows.len());
        for row in &self.all_rows {
            if hidden_below.is_some_and(|depth| row.depth > depth)
                && matches!(row.scope, Scope::Folder(_))
            {
                continue;
            }
            hidden_below = None;
            let mut row = row.clone();
            if let Scope::Folder(folder) = row.scope
                && row.fold != Fold::Leaf
                && self.collapsed.contains(&folder)
            {
                row.fold = Fold::Closed;
                hidden_below = Some(row.depth);
            }
            rows.push(row);
        }
        self.rows = rows;
    }

    /// Shows the row of a scope, opening the folders that hide it; whether
    /// there is such a row.
    fn reveal(&mut self, scope: Scope) -> bool {
        if !self.all_rows.iter().any(|row| row.scope == scope) {
            return false;
        }
        if let Scope::Folder(mut folder) = scope {
            let catalog = &self.defaults.catalog;
            let mut opened = false;
            while let Some(found) = catalog.folder(folder) {
                folder = found.parent;
                opened |= self.collapsed.remove(&folder);
            }
            if opened {
                self.show_rows();
            }
        }
        true
    }

    /// Lists a row of the tree.
    pub fn select_row(&mut self, rank: usize) {
        self.pointed = None;
        if let Some(row) = self.rows.get(rank) {
            self.scope = row.scope;
            self.zone = Zone::Tree;
            self.list();
            self.deal();
            self.offer();
        }
    }

    /// The servers listed.
    pub fn listed(&self) -> Vec<Line> {
        let catalog = &self.defaults.catalog;
        self.matching
            .iter()
            .take(SHOWN)
            .filter_map(|&rank| catalog.entries().get(rank))
            .map(|entry| self.line(entry))
            .collect()
    }

    fn line(&self, entry: &Entry) -> Line {
        let catalog = &self.defaults.catalog;
        let mut known: Vec<String> = Vec::new();
        // The folder shown need not be repeated.
        if self.scope != Scope::Folder(entry.folder) {
            known.push(catalog.path(entry.folder));
        }
        if entry.access == Some(Access::Unverified) {
            known.push(self.language.text(Text::Unverified).to_owned());
        }
        known.extend(tags(entry).into_iter().map(|tag| tag.name));
        known.retain(|text| !text.is_empty());
        Line {
            name: printable(&entry.name),
            detail: printable(&known.join(" · ")),
            alert: catalog.alert(entry),
            marked: self.selection.marked.contains(&entry.id),
        }
    }

    /// Says how many servers are not listed, when there are too many.
    pub fn more(&self, language: Language) -> Option<String> {
        let more = self.matching.len().saturating_sub(SHOWN);
        (more > 0).then(|| language.more_servers(more))
    }

    /// The rank of the chosen line.
    pub fn cursor(&self) -> Option<usize> {
        (!self.matching.is_empty()).then_some(self.selection.cursor)
    }

    fn entry(&self) -> Option<&Entry> {
        let rank = *self.matching.get(self.selection.cursor)?;
        self.defaults.catalog.entries().get(rank)
    }

    /// The chosen server.
    pub fn chosen(&self) -> Option<&ServerId> {
        self.entry().map(|entry| &entry.id)
    }

    /// How the chosen server is written as a destination.
    pub fn chosen_destination(&self) -> Option<String> {
        self.entry()
            .map(|entry| self.defaults.catalog.designation(entry))
    }

    /// What to connect to: the servers marked, in the order listed, or else
    /// the chosen one.
    pub fn destinations(&self) -> Vec<String> {
        if let Some(typed) = self.typed() {
            return vec![typed.to_owned()];
        }
        let catalog = &self.defaults.catalog;
        self.acted_on()
            .iter()
            .filter_map(|id| catalog.entry(id))
            .map(|entry| catalog.designation(entry))
            .collect()
    }

    /// How many lines are shown.
    fn shown(&self) -> usize {
        self.matching.len().min(SHOWN)
    }

    /// Chooses a line, leaving what is marked.
    pub fn select_line(&mut self, rank: usize) {
        if rank < self.shown() {
            self.selection.cursor = rank;
            self.zone = Zone::List;
            self.offer();
        }
    }

    /// What applies to the chosen server, setting by setting.
    pub fn sheet(&self) -> Option<Sheet> {
        if !self.server_chosen() {
            return None;
        }
        let entry = self.entry()?;
        let language = self.language;
        let catalog = &self.defaults.catalog;
        let applied = applied(entry, &self.defaults);
        let line = |label, value: &str, origin| SheetLine {
            label: language.text(label).to_owned(),
            value: printable(value),
            origin: language.origin(origin, catalog),
            usual: matches!(origin, SettingOrigin::Application),
        };
        let settings = vec![
            line(Text::AccountLabel, &applied.user.value, applied.user.origin),
            line(
                Text::PortLabel,
                &applied.port.value.to_string(),
                applied.port.origin,
            ),
            line(
                Text::JumpHostsLabel,
                &language.jumps(&applied.jumps.value),
                applied.jumps.origin,
            ),
            line(
                Text::KeyFileLabel,
                &language.key_files(applied.key_file.value.as_deref()),
                applied.key_file.origin,
            ),
            line(
                Text::SignInOrder,
                &language.methods(&applied.methods.value),
                applied.methods.origin,
            ),
            line(
                Text::DelegationLabel,
                language.delegation(applied.delegation.value),
                applied.delegation.origin,
            ),
            line(
                Text::ColourLabel,
                language.colour(applied.colour.value),
                applied.colour.origin,
            ),
            line(
                Text::AgentForwardingLabel,
                language.yes_or_no(applied.forward_agent.value),
                applied.forward_agent.origin,
            ),
            line(
                Text::AgentDetail,
                applied
                    .agent
                    .value
                    .as_deref()
                    .unwrap_or(&language.key_files(None)),
                applied.agent.origin,
            ),
            line(
                Text::SensitiveLabel,
                language.yes_or_no(applied.sensitive.value),
                applied.sensitive.origin,
            ),
            line(
                Text::SummaryLabel,
                language.yes_or_no(applied.summary.value),
                applied.summary.origin,
            ),
        ];
        // What would prevent opening it is said before it is tried.
        let destination = catalog.designation(entry);
        let problem = route(&destination, "", "", &self.defaults)
            .err()
            .map(|error| printable(&language.route_error(&error)));
        Some(Sheet {
            name: printable(&entry.name),
            address: printable(&applied.host),
            alert: catalog.alert(entry),
            tags: tags(entry),
            settings,
            problem,
        })
    }

    /// The same as lines of text.
    pub fn details(&self) -> Vec<String> {
        let Some(sheet) = self.sheet() else {
            return Vec::new();
        };
        let title = if sheet.address == sheet.name {
            sheet.address
        } else {
            format!("{} — {}", sheet.name, sheet.address)
        };
        let mut lines = vec![title];
        lines.extend(sheet.settings.iter().map(|line| {
            self.language
                .sheet_line(&line.label, &line.value, &line.origin)
        }));
        lines.extend(sheet.problem);
        lines
    }

    /// What has the keyboard.
    pub fn zone(&self) -> Zone {
        self.zone
    }

    /// Gives the keyboard to a part of the screen.
    pub fn focus(&mut self, zone: Zone) {
        let absent = match zone {
            Zone::Button(rank) => rank >= self.buttons.len(),
            Zone::Tiles => self.tiles().is_empty(),
            Zone::Search | Zone::Tree | Zone::List => false,
        };
        if !absent {
            self.zone = zone;
        }
    }

    /// The parts of the page as the keyboard goes through them: the search,
    /// what is beside it, the cards, the servers and what acts on them, then the
    /// folders and what manages them.
    fn order(&self) -> Vec<Zone> {
        let buttons = |wanted: fn(BrowserAction) -> bool| {
            self.buttons
                .iter()
                .enumerate()
                .filter(move |(_, button)| wanted(button.action))
                .map(|(rank, _)| Zone::Button(rank))
        };
        let mut order = vec![Zone::Search];
        order.extend(buttons(BrowserAction::tops));
        if !self.tiles().is_empty() {
            order.push(Zone::Tiles);
        }
        order.push(Zone::List);
        order.extend(buttons(|action| !action.tops() && !action.manages()));
        order.push(Zone::Tree);
        order.extend(buttons(BrowserAction::manages));
        order
    }

    /// Moves the keyboard that many parts forward.
    fn travel(&mut self, parts: fn(usize) -> usize) {
        let order = self.order();
        let at = order.iter().position(|&zone| zone == self.zone);
        let to = (at.unwrap_or(0) + parts(order.len())) % order.len();
        self.zone = order[to];
    }

    /// Moves the keyboard forward, round to the search.
    pub fn next(&mut self) {
        self.travel(|_| 1);
    }

    /// Moves the keyboard back, round to the last button.
    pub fn previous(&mut self) {
        self.travel(|count| count - 1);
    }

    /// Goes to the line or folder above.
    pub fn up(&mut self) {
        self.step(false);
    }

    /// Goes to the line or folder below.
    pub fn down(&mut self) {
        self.step(true);
    }

    fn step(&mut self, forward: bool) {
        let walk = |rank: usize, count: usize| {
            let step = if forward { 1 } else { count - 1 };
            (rank + step) % count
        };
        match self.zone {
            Zone::Tree => {
                let current = self.rows.iter().position(|row| row.scope == self.scope);
                let count = self.rows.len();
                if count > 0 {
                    self.select_row(walk(current.unwrap_or(0), count));
                }
            }
            Zone::Search | Zone::List => {
                let count = self.shown();
                if self.columns == 1 {
                    self.selection.step(forward, count);
                } else if count > 0 {
                    // A line up or down; the last one may be short.
                    let at = self.selection.cursor;
                    self.selection.cursor = if forward {
                        (at + self.columns).min(count - 1)
                    } else {
                        at.checked_sub(self.columns).unwrap_or(at)
                    };
                }
                self.offer();
            }
            Zone::Tiles => {
                let count = self.tiles().len();
                if count > 0 {
                    self.tile = walk(self.tile.min(count - 1), count);
                }
            }
            Zone::Button(_) => {}
        }
    }

    /// The search, when it has the keyboard; [`searched`](Self::searched) is to
    /// be called once it is edited.
    pub fn search_mut(&mut self) -> Option<&mut TextField> {
        (self.zone == Zone::Search).then_some(&mut self.search)
    }

    /// Lists what the search now asks for.
    pub fn searched(&mut self) {
        self.list();
        self.offer();
    }

    /// What the Return key chooses, if it does more than move the keyboard.
    pub fn submit(&mut self) -> Option<BrowserAction> {
        match self.zone {
            Zone::Search | Zone::List => (self.chosen().is_some() || self.typed().is_some())
                .then_some(BrowserAction::Connect),
            Zone::Tiles => self.click_tile(self.tile),
            Zone::Tree => {
                self.zone = Zone::List;
                None
            }
            Zone::Button(rank) => self.buttons.get(rank).map(|button| button.action),
        }
    }

    /// The folder servers are imported into: the one shown, when it is of the
    /// user, the top otherwise.
    pub fn destination(&self) -> FolderId {
        match self.scope {
            Scope::Folder(folder) if folder != FolderId::UNSORTED => folder,
            _ => FolderId::ROOT,
        }
    }

    /// The form a button opens; `None` for what needs none.
    pub fn form(
        &self,
        action: BrowserAction,
        language: Language,
        defaults: &Defaults,
    ) -> Option<Dialog> {
        use BrowserAction as Action;
        // A folder a right click is on is acted on, wherever one is.
        let scope = match self.pointed {
            Some(Group::Folder(folder)) => Scope::Folder(folder),
            _ => self.scope,
        };
        let shown = match scope {
            Scope::Folder(folder) => folder,
            Scope::All | Scope::View(_) => FolderId::ROOT,
        };
        // Nothing but discovered servers arrives in the folder to file into.
        let holding = if shown == FolderId::UNSORTED {
            FolderId::ROOT
        } else {
            shown
        };
        let catalog = &defaults.catalog;
        match action {
            Action::NewServer => Dialog::server_form(language, None, holding, defaults),
            Action::EditServer => {
                Dialog::server_form(language, Some(self.chosen()?), holding, defaults)
            }
            Action::CopyServer => {
                Dialog::server_copy_form(language, self.chosen()?, holding, defaults)
            }
            Action::Move => Dialog::move_form(language, self.acted_on(), catalog),
            Action::Delete => Dialog::delete_servers_form(language, &self.acted_on(), catalog),
            Action::Tags => Dialog::tags_form(language, self.acted_on(), catalog),
            Action::SaveView => Some(Dialog::save_view_form(language, self.query())),
            Action::DeleteView => match self.scope {
                Scope::View(id) => Dialog::delete_view_form(language, id, catalog),
                Scope::All | Scope::Folder(_) => None,
            },
            Action::NewFolder => Dialog::folder_form(language, None, holding, defaults),
            Action::Rules => Some(Dialog::rules_form(language, catalog)),
            Action::AddRule => Dialog::rule_form(language, catalog, None),
            Action::TagRules => Some(Dialog::tag_rules_form(language, catalog)),
            Action::Identities => Some(Dialog::identities_form(language, catalog)),
            Action::OpenAs => {
                let acted = self.acted_on();
                let entries: Vec<&Entry> =
                    acted.iter().filter_map(|id| catalog.entry(id)).collect();
                Dialog::open_as_form(language, &entries, defaults)
            }
            Action::Duplicates => Dialog::merge_form(language, self.duplicates.first()?, defaults),
            Action::EditFolder if matches!(scope, Scope::Folder(_)) => {
                Dialog::folder_form(language, Some(shown), holding, defaults)
            }
            Action::DeleteFolder => Dialog::delete_folder_form(language, shown, catalog),
            Action::EditFolder
            | Action::Connect
            | Action::Beside
            | Action::SelectAll
            | Action::Import
            | Action::Refresh
            | Action::Directory
            | Action::Remove
            | Action::Keep
            | Action::Diagnose
            | Action::OpenAll
            | Action::RunAll
            | Action::LocalTerminal
            | Action::QuickConnect
            | Action::OpenTile
            | Action::Close => None,
        }
    }
}

/// The warning colour of a folder: its own, or that of the nearest one holding
/// it that sets one.
fn warning(catalog: &Catalog, mut folder: FolderId) -> Option<AlertColour> {
    while let Some(found) = catalog.folder(folder) {
        if let Some(colour) = found.settings.colour {
            return Some(colour).filter(|&colour| colour != AlertColour::Off);
        }
        folder = found.parent;
    }
    None
}

/// The tags of a server, those of its folders, of the rules and its groups:
/// one given twice is said once, as the first of these gives it.
fn tags(entry: &Entry) -> Vec<SheetTag> {
    let mut seen = BTreeSet::new();
    [
        (TagOrigin::Server, &entry.tags),
        (TagOrigin::Folder, &entry.inherited),
        (TagOrigin::Rule, &entry.ruled),
        (TagOrigin::Group, &entry.groups),
    ]
    .into_iter()
    .flat_map(|(origin, tags)| tags.iter().map(move |tag| (origin, tag)))
    .filter(|(_, tag)| seen.insert(tag.to_lowercase()))
    .map(|(origin, tag)| SheetTag {
        name: printable(tag),
        origin,
    })
    .collect()
}

/// The rows of the tree: every server, those to file, the folders of the user,
/// each followed by what it holds, then the views.
fn tree(language: Language, catalog: &Catalog, texts: &[String]) -> Vec<Row> {
    let mut counts: BTreeMap<FolderId, usize> = BTreeMap::new();
    for entry in catalog.entries() {
        let mut folder = entry.folder;
        *counts.entry(folder).or_default() += 1;
        while let Some(found) = catalog.folder(folder) {
            folder = found.parent;
            if folder != FolderId::ROOT {
                *counts.entry(folder).or_default() += 1;
            }
        }
    }
    let mut below: BTreeMap<FolderId, Vec<(String, FolderId)>> = BTreeMap::new();
    for folder in catalog.folders() {
        let held = below.entry(folder.parent).or_default();
        held.push((folder.name.clone(), folder.id));
    }
    let count = |folder| counts.get(&folder).copied().unwrap_or(0);
    let mut rows = vec![
        Row {
            scope: Scope::All,
            label: language.text(Text::AllServers).to_owned(),
            depth: 0,
            count: catalog.entries().len(),
            fold: Fold::Leaf,
        },
        Row {
            scope: Scope::Folder(FolderId::UNSORTED),
            label: language.text(Text::Unsorted).to_owned(),
            depth: 0,
            count: count(FolderId::UNSORTED),
            fold: Fold::Leaf,
        },
    ];
    // What waits to be shown, the next one last.
    let mut waiting = Vec::new();
    let mut under = |parent, depth, waiting: &mut Vec<(String, FolderId, usize)>| {
        let mut held = below.remove(&parent).unwrap_or_default();
        held.sort_by_cached_key(|(name, _)| name.to_lowercase());
        waiting.extend(held.into_iter().rev().map(|(name, id)| (name, id, depth)));
    };
    under(FolderId::ROOT, 0, &mut waiting);
    while let Some((label, id, depth)) = waiting.pop() {
        rows.push(Row {
            scope: Scope::Folder(id),
            label,
            depth,
            count: count(id),
            fold: Fold::Leaf,
        });
        under(id, depth + 1, &mut waiting);
    }
    // A folder holds folders when the row after it is deeper.
    for rank in 0..rows.len().saturating_sub(1) {
        if matches!(rows[rank].scope, Scope::Folder(_)) && rows[rank + 1].depth > rows[rank].depth {
            rows[rank].fold = Fold::Open;
        }
    }
    for view in catalog.views() {
        let query = Query::new(&view.query, catalog);
        let entries = catalog.entries().iter().zip(texts);
        rows.push(Row {
            scope: Scope::View(view.id),
            label: view.name.clone(),
            depth: 0,
            count: entries
                .filter(|(entry, text)| query.matches_text(entry, text))
                .count(),
            fold: Fold::Leaf,
        });
    }
    rows
}
