// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dialogs of the application, without their drawing: their fields, buttons
//! and focus.

use std::{collections::BTreeSet, io, path::Path, time::SystemTime};

use crate::{
    edition::Edition,
    i18n::{Language, Text},
    inventory::DirectorySettings,
    openings::MANY,
    panel::vault_row,
    recent::Destination,
    ssh::{Answer, Question, Secret, printable},
    text_area::TextArea,
    theme::{LEAST_OPACITY, Rgb, Theme},
    themes::{ThemeError, parse_hex},
    ticket::{TicketPreferences, TicketStatus},
    vault::{SecretId, VaultError, VaultState},
};

mod exchange;
mod field;
pub use exchange::{ExchangeStep, directory_names};
mod forms;
mod kerberos;
mod lists;
mod pages;
mod settings;
mod snippets;
mod table;
mod tags;
mod tunnels;

pub use field::TextField;
pub use forms::MENU_IDENTITIES;
pub use kerberos::Written;
pub use lists::RowList;
pub use pages::Page;
pub use table::{Table, TableRow};
pub use tags::{Chip, Kept, TagInput, TagOrigin};

/// Most suggestions shown at once: more would slow the drawing down, and nobody
/// reads that far.
/// The place of the opacity among the fields of a theme form: after the name and
/// the four colours, before the palette.
const OPACITY_FIELD: usize = 5;
const SHOWN: usize = 100;
/// Fewest characters of a master password.
const SHORTEST: usize = 8;
/// Lines shown of a text about to be sent.
const FIRST_LINES: usize = 5;

/// A labelled field of a dialog.
#[derive(Debug, Clone)]
pub struct Field {
    /// What to type.
    pub label: String,
    /// The text typed.
    pub input: TextField,
    /// What is said under it.
    pub hint: Option<String>,
    /// Whether a folder of this computer may be chosen for it.
    pub picks_folder: bool,
    /// Whether a file of this computer may be chosen for it.
    pub picks_file: bool,
    /// Whether it holds a colour, shown beside it and chosen from a palette.
    pub swatch: bool,
    /// What a form reads it as.
    key: Option<forms::Key>,
    /// What holds while it is left empty.
    pub inherited: Option<Inheritance>,
}

/// What a setting left alone is worth, and where that comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inheritance {
    /// The value.
    pub value: String,
    /// Where it comes from.
    pub from: String,
    /// What else there is to know.
    pub note: Option<String>,
}

impl Field {
    fn plain(label: String) -> Self {
        Self {
            label,
            input: TextField::default(),
            hint: None,
            picks_folder: false,
            picks_file: false,
            swatch: false,
            inherited: None,
            key: None,
        }
    }
}

/// A labelled choice among a few options.
#[derive(Debug, Clone)]
pub struct Choice {
    /// What is chosen.
    pub label: String,
    /// The options, in the order they are walked.
    pub options: Vec<String>,
    /// Rank of the chosen option.
    pub chosen: usize,
    /// The options ticked, in a choice taking several of them.
    several: Option<Several>,
    /// What is said under it.
    pub hint: Option<String>,
    /// What a form reads it as.
    key: forms::Key,
    /// What holds while it is left to inherit.
    pub inherited: Option<Inheritance>,
    /// Whether its list is searched: what is typed keeps the options holding it.
    pub searchable: bool,
}

/// What a choice taking several of its options holds.
#[derive(Debug, Clone)]
struct Several {
    ticked: BTreeSet<usize>,
    /// Said while none is.
    none: String,
    /// What is shown: the options ticked.
    said: String,
}

impl Several {
    /// Says anew what is ticked among the options.
    fn say(&mut self, options: &[String]) {
        let ticked = self.ticked.iter().filter_map(|&rank| options.get(rank));
        let said: Vec<&str> = ticked.map(String::as_str).collect();
        self.said = if said.is_empty() {
            self.none.clone()
        } else {
            said.join(", ")
        };
    }
}

impl Choice {
    /// The text of the chosen option, or of all those ticked.
    pub fn chosen_text(&self) -> &str {
        match &self.several {
            None => self.options.get(self.chosen).map_or("", String::as_str),
            Some(several) => &several.said,
        }
    }

    /// Takes several options together from now on, those given being ticked.
    fn take_several(&mut self, none: &str, ticked: BTreeSet<usize>) {
        self.chosen = ticked.first().copied().unwrap_or(0);
        let mut several = Several {
            ticked,
            none: none.to_owned(),
            said: String::new(),
        };
        several.say(&self.options);
        self.several = Some(several);
    }

    /// Takes other options, keeping ticked those that are still there by name.
    fn renew(&mut self, options: Vec<String>, chosen: usize) {
        let named: Vec<String> = (0..self.options.len())
            .filter(|&rank| self.ticked(rank))
            .filter_map(|rank| self.options.get(rank).cloned())
            .collect();
        self.options = options;
        self.chosen = chosen;
        if let Some(several) = &mut self.several {
            several.ticked = named
                .iter()
                .filter_map(|name| self.options.iter().position(|option| option == name))
                .collect();
            several.say(&self.options);
        }
    }

    /// Whether several of its options may be taken together.
    pub fn takes_several(&self) -> bool {
        self.several.is_some()
    }

    /// Whether an option is taken.
    pub fn ticked(&self, option: usize) -> bool {
        match &self.several {
            None => option == self.chosen,
            Some(several) => several.ticked.contains(&option),
        }
    }
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Opens the vault, to see what it keeps.
    OpenVault,
    /// Goes on with what was typed, or trusts.
    Accept,
    /// Opens each server in a tab of its own.
    Apart,
    /// Does without.
    Skip,
    /// Writes a file rather than reading one.
    Export,
    /// Gives up.
    Cancel,
    /// Opens or creates the vault.
    Vault,
    /// Opens the vault with the computer itself.
    Device,
    /// Says that the master password is lost.
    Forgotten,
    /// Renews the ticket.
    Renew,
    /// Stops keeping the ticket.
    Stop,
    /// Keeps what was chosen for the ticket, without asking for one.
    SaveTicketChoices,
    /// Reads the directory again.
    Refresh,
    /// Chooses the realm and directory.
    Directory,
    /// Confirms the removal of servers.
    Remove,
    /// Keeps the servers that would be removed.
    Keep,
    /// Opens the list of the identities, to make or change them.
    ManageIdentities,
    /// Makes the identity selected the default one of what the list was opened from.
    UseAsDefault,
    /// Adds a filing rule.
    AddRule,
    /// Tries a filing rule earlier.
    RaiseRule,
    /// Changes a filing rule.
    EditRule,
    /// Removes filing rules.
    RemoveRule,
    /// Tries filing rules later.
    LowerRule,
    /// Files what waits.
    FileNow,
    /// Files the servers again as chosen rules say, wherever they are.
    Reapply,
    /// Does not merge two servers, now or later.
    KeepApart,
    /// Goes on beside the current terminal.
    Beside,
    /// Follows the connection step by step.
    Diagnose,
    /// Shows the licences of what the application carries.
    Licences,
    /// Shows the words highlighted in terminals.
    Highlights,
    /// Shows the Kerberos configuration.
    KerberosSetup,
    /// Shows the certificates of the realm.
    Certificates,
    /// Writes the beginning of a `FreeIPA` configuration.
    TemplateIpa,
    /// Writes the beginning of an Active Directory configuration.
    TemplateAd,
    /// Copies what stands for a certificate in the text.
    CopyMarker,
    /// Copies the fingerprint of a certificate.
    CopyFingerprint,
    /// Downloads a certificate from a server.
    Download,
    /// Reads certificates in the directory.
    ReadDirectory,
}

/// What a name is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameFor {
    /// Something of a server is to bear it.
    Rename,
    /// A new folder of a server is to bear it.
    NewFolder,
}

/// A button of a dialog.
#[derive(Debug, Clone)]
pub struct Button {
    /// Its text.
    pub label: String,
    /// What it does.
    pub role: Role,
    /// Whether it is shown but cannot be chosen.
    pub disabled: bool,
}

/// A box to tick.
#[derive(Debug, Clone)]
pub struct Toggle {
    /// What ticking it does.
    pub label: String,
    /// Whether it is ticked.
    pub on: bool,
    /// How deep it is under the boxes before it.
    pub indent: usize,
    /// What is said above it.
    pub heading: Option<String>,
    /// How much it stands for, said at its end.
    pub detail: Option<String>,
    /// What is said under it.
    pub hint: Option<String>,
}

/// The list of options of a choice, while it is open.
#[derive(Debug, Clone)]
struct List {
    /// The choice it is the list of.
    rank: usize,
    /// The option highlighted.
    option: usize,
    /// What was typed to reach an option, in lower case.
    typed: String,
}

/// What has the focus in a dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The names of the pages.
    Pages,
    /// A field, by its rank.
    Field(usize),
    /// The tags.
    Tags,
    /// The text of several lines.
    Area,
    /// The listed rows.
    Table,
    /// A choice, by its rank.
    Choice(usize),
    /// A box, by its rank.
    Toggle(usize),
    /// What adds a line to a list.
    AddRow(RowList),
    /// A button, by its rank.
    Button(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Whether to import or export.
    Exchange,
    /// What to export.
    Export,
    /// What to import.
    Import,
    QuickConnect,
    CloseTab,
    EndTmux,
    EditWay,
    OpenGroup,
    AllowAgents,
    TrustAgent,
    About,
    CopyData,
    SyncSensitive,
    SyncPaste,
    CutTransfers,
    WorkspaceName,
    ThemeForm,
    FileName,
    GroupCommand,
    GroupConfirm,
    Synchronise,
    SyncState,
    SyncArrived,
    SyncConflicts,
    SyncReport,
    SettingsPage(crate::settings_page::Category),
    Highlights,
    HighlightForm,
    Kerberos,
    Certificates,
    CertificateForm,
    KerberosReceived,
    SnippetForm,
    SnippetVariables,
    SnippetConfirm,
    TunnelForm,
    ExposeTunnel,
    HostKey,
    Secret,
    Interactive,
    CreateVault,
    UnlockVault,
    ForgottenVault,
    ChangePassword,
    PasswordChanged,
    NewKey,
    AddPassword,
    ChangeKept,
    SudoLost,
    TrustDevice,
    DistrustDevice,
    Ticket,
    DirectorySettings,
    Form,
}

/// What the form of the synchronisation holds.
pub struct SyncForm {
    /// The shared folder.
    pub folder: String,
    /// The passphrase.
    pub passphrase: Secret,
    /// The passphrase again.
    pub confirm: Secret,
    /// Whether the vault travels.
    pub vault: bool,
    /// Whether to go on without asking.
    pub automatic: bool,
    /// Whether what the folder holds is to be replaced.
    pub replace: bool,
}

/// What a ticket dialog asks for.
#[derive(Debug, Clone)]
pub struct TicketForm {
    /// What to keep for the next times.
    pub preferences: TicketPreferences,
    /// The password typed, if any.
    pub password: Option<Secret>,
    /// The one-time code typed, if any.
    pub code: Option<Secret>,
    /// Whether the password kept is to be erased.
    pub forget: bool,
}

/// What the dialog of a new password gives to keep.
#[derive(Debug)]
pub struct KeptPassword {
    /// What identifies it.
    pub id: SecretId,
    /// The password.
    pub secret: Secret,
    /// Where it is offered, for a password of `sudo`.
    pub scope: crate::inventory::SudoScope,
}

/// A dialog.
#[derive(Debug, Clone)]
pub struct Dialog {
    /// Whether the logo of the application stands above its title.
    pub logo: bool,
    kind: Kind,
    /// Its language, kept by the forms that grow after they are made.
    language: Option<Language>,
    /// Its title.
    pub title: String,
    /// Lines explaining it.
    pub body: Vec<String>,
    /// What went wrong with the previous attempt.
    pub error: Option<String>,
    /// What must not go unseen, shown apart under the title: a warning, not a
    /// failure.
    pub notice: Option<String>,
    /// Whether what is behind is to be seen through, as a change shows there
    /// while it is made.
    pub see_through: bool,
    /// Whether a sample of a terminal, in the colours typed, stands above.
    pub sample: bool,
    /// The theme a theme form started from: its bar is kept while the colours
    /// it follows from are.
    theme_base: Option<Theme>,
    /// Whether the answer of the realm is awaited.
    awaiting: bool,
    /// The fields, from the top.
    pub fields: Vec<Field>,
    /// The choices under the fields, from the top.
    pub choices: Vec<Choice>,
    /// Rows to be selected, above everything else.
    pub table: Option<Table>,
    /// The tags, between the fields and the choices.
    pub tags: Option<TagInput>,
    /// How a form that stays open looked when last written, to offer to save
    /// only what differs from it.
    saved: Option<String>,
    /// What a form says it will do, as it is filled.
    pub preview: Option<String>,
    /// A text of several lines, after the tags.
    pub area: Option<TextArea>,
    /// What that text is, said above it.
    pub area_label: Option<String>,
    /// What a dialog of snippets works on.
    snippet: Option<snippets::State>,
    /// The saved tunnel a form changes.
    edited_tunnel: Option<u64>,
    /// What applying a form did beyond what it asked.
    outcome: forms::Outcome,
    /// The boxes under the fields and choices, from the top.
    pub toggles: Vec<Toggle>,
    /// The buttons, from the left.
    pub buttons: Vec<Button>,
    /// Rank of the focus among the fields, the choices, the boxes, then the
    /// buttons.
    focus: usize,
    /// Names offered for the first field.
    names: Vec<String>,
    /// The page shown, in a form that has several.
    page: Option<Page>,
    /// Where an identity made from the list is defined, unless chosen otherwise.
    identities_seen: Option<forms::Seen>,
    /// The identities made from the form of a server not saved yet.
    pending: Vec<forms::Pending>,
    /// The vault, in a question about a secret.
    vault: Option<VaultState>,
    /// The page of what the last attempt refused.
    refused: std::cell::Cell<Option<Page>>,
    /// What a form changes.
    form: Option<forms::Form>,
    /// What the folders above give each list asked one entry a line.
    above: [Option<Inheritance>; 2],
    /// Where a password kept by this form belongs.
    kept_place: Option<String>,
    /// What is being chosen to export or import.
    exchange: Option<exchange::State>,
    /// The kept passwords to erase once the form is saved.
    erasing: Vec<SecretId>,
    /// What the vault holds, while it is open.
    kept: Option<Vec<SecretId>>,
    /// Whether the vault is closed, what is kept being only as noted.
    vault_closed: bool,
    /// Whether a password is kept for the account of a ticket dialog.
    ticket_kept: bool,
    /// Whether that password is to be erased.
    forgetting_ticket: bool,
    /// What a form says is inherited, for each folder that can be chosen.
    inheritance: Vec<forms::Hints>,
    /// The list of options open, if one is.
    list: Option<List>,
    /// Destinations connected to lately, offered before those names.
    recent: Vec<Destination>,
    /// Rank, among the suggestions, of the highlighted one.
    suggested: Option<usize>,
}

impl Dialog {
    fn new(kind: Kind, title: &str) -> Self {
        Self {
            kind,
            logo: false,
            title: title.to_owned(),
            body: Vec::new(),
            error: None,
            notice: None,
            see_through: false,
            sample: false,
            theme_base: None,
            awaiting: false,
            fields: Vec::new(),
            choices: Vec::new(),
            table: None,
            tags: None,
            preview: None,
            area: None,
            area_label: None,
            snippet: None,
            edited_tunnel: None,
            outcome: forms::Outcome::default(),
            saved: None,
            language: None,
            toggles: Vec::new(),
            buttons: Vec::new(),
            focus: 0,
            names: Vec::new(),
            page: None,
            vault: None,
            refused: std::cell::Cell::new(None),
            identities_seen: None,
            pending: Vec::new(),
            form: None,
            above: [None, None],
            kept_place: None,
            exchange: None,
            erasing: Vec::new(),
            kept: None,
            vault_closed: true,
            ticket_kept: false,
            forgetting_ticket: false,
            inheritance: Vec::new(),
            list: None,
            recent: Vec::new(),
            suggested: None,
        }
    }

    /// Offers names of servers while the destination is typed.
    pub fn suggesting(mut self, names: Vec<String>) -> Self {
        self.names = names;
        self
    }

    /// The account typed before the destination, and what is typed of it.
    fn destination(&self) -> (&str, &str) {
        split_account(self.fields.first().map_or("", |field| field.input.text()))
    }

    /// Offers the destinations connected to lately, the latest first.
    pub fn recalling(mut self, recent: Vec<Destination>) -> Self {
        self.recent = recent;
        self
    }

    /// The recent destinations, then the names, matching the destination being
    /// typed; none once it is one of them. An account typed does not narrow the
    /// names, but leaves out the destinations of another account.
    pub fn suggestions(&self) -> Vec<&str> {
        if self.kind != Kind::QuickConnect || self.target() != Target::Field(0) {
            return Vec::new();
        }
        let whole = self.fields.first().map_or("", |field| field.input.text());
        let (account, server) = self.destination();
        if self.names.iter().any(|name| name == server)
            || self.recent.iter().any(|recent| recent.server == whole)
        {
            return Vec::new();
        }
        let (whole, lowered) = (whole.to_lowercase(), server.to_lowercase());
        let recent = self.recent.iter().map(|recent| recent.server.as_str());
        let matching = recent.clone().filter(|destination| {
            if account.is_empty() {
                return destination.to_lowercase().contains(&whole);
            }
            let (its_account, its_server) = split_account(destination);
            (its_account.is_empty() || its_account == account)
                && its_server.to_lowercase().contains(&lowered)
        });
        let names = self
            .names
            .iter()
            .map(String::as_str)
            .filter(|name| name.to_lowercase().contains(&lowered))
            .filter(|name| recent.clone().all(|destination| destination != *name));
        matching.chain(names).take(SHOWN).collect()
    }

    /// The highlighted suggestion, by its rank.
    pub fn suggested(&self) -> Option<usize> {
        self.suggested
    }

    /// The realm and the directory the servers are discovered from, where the
    /// user may name others; `read` is the realm last read.
    pub fn directory_settings(
        language: Language,
        settings: &DirectorySettings,
        read: Option<&str>,
    ) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::DirectorySettings, language.text(Text::DirectoryTitle))
            .field(label(Text::RealmField), false)
            .field(label(Text::DirectoryField), false)
            .asking_kind(language, settings)
            .buttons(
                language,
                &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog
            .body
            .push(language.text(Text::DirectoryExplanation).to_owned());
        dialog
            .body
            .extend(read.map(|realm| language.read_from(realm)));
        let filled = [&settings.realm, &settings.server];
        for (field, text) in dialog.fields.iter_mut().zip(filled) {
            if let Some(text) = text {
                field.input.preset(text);
            }
        }
        dialog
    }

    /// What the directory dialog holds.
    pub fn directory_form(&self) -> DirectorySettings {
        let typed = |rank: usize| {
            let text = self.fields.get(rank).map_or("", |f| f.input.text().trim());
            Some(text.to_owned()).filter(|text| !text.is_empty())
        };
        let (kind, windows) = self.chosen_kind();
        DirectorySettings {
            realm: typed(0),
            server: typed(1),
            kind,
            windows,
        }
    }

    /// Highlights the following suggestion.
    pub fn suggest_next(&mut self) {
        if self.target() == Target::Table {
            self.walk_rows(true);
            return;
        }
        if self.target() == Target::Tags {
            self.walk_tags(true);
            return;
        }
        let count = self.suggestions().len();
        let current = self.suggested();
        self.suggested = (count > 0).then(|| current.map_or(0, |rank| (rank + 1) % count));
    }

    /// Highlights the preceding suggestion.
    pub fn suggest_previous(&mut self) {
        if self.target() == Target::Table {
            self.walk_rows(false);
            return;
        }
        if self.target() == Target::Tags {
            self.walk_tags(false);
            return;
        }
        let count = self.suggestions().len();
        let current = self.suggested();
        self.suggested =
            (count > 0).then(|| current.map_or(count - 1, |rank| (rank + count - 1) % count));
    }

    /// Whether a suggestion is a recent destination, which can be forgotten.
    pub fn is_recent(&self, rank: usize) -> bool {
        self.suggestions()
            .get(rank)
            .is_some_and(|name| self.recalls(name))
    }

    /// Whether a name is that of a recent destination.
    pub fn recalls(&self, name: &str) -> bool {
        self.recent.iter().any(|recent| recent.server == name)
    }

    /// Stops offering a recent destination, once `remove` has dropped it from
    /// where it is kept; the dialog says when it could not.
    pub fn forget_suggestion(
        &mut self,
        rank: usize,
        language: Language,
        remove: impl FnOnce(&str) -> io::Result<()>,
    ) {
        if !self.is_recent(rank) {
            return;
        }
        let Some(server) = self.suggestions().get(rank).map(|name| (*name).to_owned()) else {
            return;
        };
        self.suggested = None;
        if remove(&server).is_ok() {
            self.recent.retain(|recent| recent.server != server);
            self.error = None;
        } else {
            self.error = Some(language.text(Text::RecentNotRemoved).to_owned());
        }
    }

    /// Writes a suggestion as the destination, keeping the account typed. A
    /// recent destination brings back its jump hosts and key file.
    pub fn take_suggestion(&mut self, rank: usize) {
        let Some(name) = self.suggestions().get(rank).copied() else {
            return;
        };
        let destination = if name.contains('@') {
            name.to_owned()
        } else {
            format!("{}{name}", self.destination().0)
        };
        let recent = self.recent.iter().find(|recent| recent.server == name);
        let route = recent.map(|recent| [recent.jumps.clone(), recent.key.clone()]);
        self.write_field(0, &destination);
        for (rank, text) in route.iter().flatten().enumerate() {
            self.write_field(rank + 1, text);
        }
        self.suggested = None;
    }

    /// Writes a field anew.
    fn write_field(&mut self, rank: usize, text: &str) {
        if let Some(field) = self.fields.get_mut(rank) {
            field.input.preset(text);
        }
    }

    fn field(mut self, label: String, masked: bool) -> Self {
        let mut field = Field::plain(label);
        field.input.masked = masked;
        self.fields.push(field);
        self
    }

    /// Lets the file of the last field be chosen.
    fn picking_file(mut self) -> Self {
        if let Some(field) = self.fields.last_mut() {
            field.picks_file = true;
        }
        self
    }

    fn buttons(mut self, language: Language, buttons: &[(Text, Role)]) -> Self {
        self.set_buttons(language, buttons);
        self
    }

    fn set_buttons(&mut self, language: Language, buttons: &[(Text, Role)]) {
        self.buttons = buttons
            .iter()
            .map(|(text, role)| Button {
                label: language.text(*text).to_owned(),
                role: *role,
                disabled: false,
            })
            .collect();
    }

    /// Asks where to connect: the server, the jump hosts and a key file.
    pub fn quick_connect(language: Language) -> Self {
        let label = |text| language.text(text).to_owned();
        Self::new(Kind::QuickConnect, language.text(Text::QuickConnectTitle))
            .field(label(Text::ServerField), false)
            .field(label(Text::JumpHostsField), false)
            .field(label(Text::KeyFileField), false)
            .picking_file()
            .buttons(
                language,
                &[
                    (Text::Connect, Role::Accept),
                    (Text::OpenBeside, Role::Beside),
                    (Text::DiagnoseButton, Role::Diagnose),
                    (Text::Cancel, Role::Cancel),
                ],
            )
    }

    /// Asks for the name to keep the tab shown under, or the new name of a
    /// workspace.
    pub fn workspace_name(language: Language, current: Option<&str>) -> Self {
        let title = match current {
            Some(_) => Text::RenameWorkspaceTitle,
            None => Text::SaveWorkspaceTitle,
        };
        let mut dialog = Self::new(Kind::WorkspaceName, language.text(title))
            .field(language.text(Text::WorkspaceNameField).to_owned(), false)
            .buttons(
                language,
                &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        match current {
            Some(name) => dialog.write_field(0, name),
            None => dialog
                .body
                .push(language.text(Text::WorkspaceReplaces).to_owned()),
        }
        dialog
    }

    /// The form of a theme: its name and its colours, each as `#rrggbb`.
    /// `shipped` themes stay as they are: the form makes a new one.
    pub fn theme_form(language: Language, name: &str, theme: &Theme, shipped: bool) -> Self {
        let title = if shipped {
            Text::CustomiseThemeTitle
        } else {
            Text::EditThemeTitle
        };
        let hex = |colour: Rgb| format!("#{:02x}{:02x}{:02x}", colour.r, colour.g, colour.b);
        let mut dialog = Self::new(Kind::ThemeForm, language.text(title))
            .field(language.text(Text::WorkspaceNameField).to_owned(), false);
        let colours = [
            (Text::ForegroundColour, theme.foreground),
            (Text::BackgroundColour, theme.background),
            (Text::CursorColour, theme.cursor),
            (Text::SelectionColour, theme.selection),
        ];
        let said = [
            Text::ForegroundHint,
            Text::BackgroundHint,
            Text::CursorHint,
            Text::SelectionHint,
        ];
        for ((label, colour), hint) in colours.into_iter().zip(said) {
            dialog = dialog.field(language.text(label).to_owned(), false);
            dialog.write_field(dialog.fields.len() - 1, &hex(colour));
            dialog = dialog.with_field_hint(language.text(hint).to_owned());
        }
        // How much of the background is shown, after the colours of the terminal.
        dialog = dialog.field(language.text(Text::OpacityField).to_owned(), false);
        dialog.write_field(dialog.fields.len() - 1, &theme.opacity.to_string());
        dialog = dialog.with_field_hint(language.text(Text::OpacityHint).to_owned());
        for (index, colour) in theme.ansi.iter().enumerate() {
            dialog = dialog.field(language.palette_colour(index), false);
            dialog.write_field(dialog.fields.len() - 1, &hex(*colour));
            dialog = dialog.with_field_hint(language.palette_use(index));
        }
        dialog.sample = true;
        dialog.theme_base = Some(*theme);
        dialog.write_field(0, name);
        // The colours show theirs; the opacity, a number, has none.
        for (rank, field) in dialog.fields.iter_mut().enumerate().skip(1) {
            field.swatch = rank != OPACITY_FIELD;
        }
        // What is changed shows behind the form while it is made.
        dialog.see_through = true;
        if shipped {
            dialog.notice = Some(language.text(Text::ShippedThemeStays).to_owned());
        }
        dialog.buttons(
            language,
            &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
        )
    }

    /// Whether a field of this form is the opacity of a theme.
    pub fn is_opacity_field(&self, rank: usize) -> bool {
        self.kind == Kind::ThemeForm && rank == OPACITY_FIELD
    }

    /// Takes what a form holds for written.
    pub fn kept(&mut self) {
        self.saved = Some(self.state());
    }

    /// Whether a form that stays open holds something not written yet.
    pub fn unwritten(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| *saved != self.state())
    }

    /// Whether a button can be chosen: not one shown inert, nor the saving of a
    /// form that stays open and has nothing to write.
    pub fn offers(&self, button: &Button) -> bool {
        let nothing_to_save =
            button.role == Role::Accept && self.saved.is_some() && !self.unwritten();
        !button.disabled && !nothing_to_save
    }

    /// What the user could have changed: the fields, the boxes, the choices, the
    /// tags and the text. The same twice says nothing was touched.
    pub fn state(&self) -> String {
        let mut state = String::new();
        let mut put = |part: &str| {
            state.push_str(part);
            state.push('\u{1f}');
        };
        for field in &self.fields {
            put(field.input.text());
        }
        for toggle in &self.toggles {
            put(if toggle.on { "1" } else { "0" });
        }
        for choice in &self.choices {
            put(&choice.chosen.to_string());
            for rank in 0..choice.options.len() {
                put(if choice.ticked(rank) { "1" } else { "0" });
            }
        }
        if let Some(tags) = &self.tags {
            for chip in &tags.chips {
                put(&chip.name);
            }
        }
        if let Some(area) = &self.area {
            put(area.text());
        }
        state
    }

    /// Whether a click beside the dialog may close it: a form that has a Cancel
    /// button, and no answer under way. Others stay, as a message does, or
    /// would do what their Cancel button says, which may be to quit.
    pub fn can_be_dismissed(&self) -> bool {
        let form = matches!(
            self.kind,
            Kind::Form
                | Kind::SettingsPage(_)
                | Kind::DirectorySettings
                | Kind::HighlightForm
                | Kind::ThemeForm
                | Kind::WorkspaceName
                | Kind::FileName
                | Kind::SnippetForm
                | Kind::TunnelForm
                | Kind::CertificateForm
                | Kind::QuickConnect
                | Kind::NewKey
        );
        form && !self.awaiting
            && self
                .buttons
                .iter()
                .any(|button| button.role == Role::Cancel && !button.disabled)
    }

    /// The name and the colours a theme form holds, or the colour that is none.
    pub fn theme_values(&self, _language: Language) -> Result<(String, Theme), ThemeError> {
        let typed = |rank: usize| self.fields.get(rank).map_or("", |f| f.input.text());
        let colour = |rank: usize| {
            parse_hex(typed(rank)).ok_or_else(|| {
                ThemeError::BadColour(
                    self.fields
                        .get(rank)
                        .map(|f| f.label.clone())
                        .unwrap_or_default(),
                )
            })
        };
        let mut ansi = [Rgb::default(); 16];
        for (index, entry) in ansi.iter_mut().enumerate() {
            *entry = colour(OPACITY_FIELD + 1 + index)?;
        }
        // A whole percentage, the sign being the user's own habit.
        let opacity = typed(OPACITY_FIELD)
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|opacity| (LEAST_OPACITY..=100).contains(opacity))
            .ok_or(ThemeError::BadOpacity)?;
        let mut theme = Theme::derived(
            colour(2)?,
            colour(1)?,
            ansi,
            Some(colour(3)?),
            Some(colour(4)?),
        );
        theme.opacity = opacity;
        // The bar follows the background and the text: as they were, it stays as
        // it was, even if it was not made that way.
        if let Some(base) = self.theme_base.filter(|base| {
            base.background == theme.background && base.foreground == theme.foreground
        }) {
            theme.chrome = base.chrome;
        }
        Ok((typed(0).trim().to_owned(), theme))
    }

    /// Asks for the name of a new folder of a server, or the new name of
    /// something of it.
    pub fn file_name(language: Language, purpose: NameFor, current: &str) -> Self {
        let (title, button) = match purpose {
            NameFor::Rename => (Text::RenameFileTitle, Text::RenameButton),
            NameFor::NewFolder => (Text::NewFolderTitle, Text::CreateButton),
        };
        let mut dialog = Self::new(Kind::FileName, language.text(title))
            .field(language.text(Text::WorkspaceNameField).to_owned(), false)
            .buttons(
                language,
                &[(button, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.write_field(0, current);
        // What is typed replaces the name, as when it is renamed anywhere.
        if let Some(field) = dialog.field_mut() {
            field.select_all();
        }
        dialog
    }

    /// Asks the command to run on `servers` servers.
    pub fn group_command(language: Language, servers: usize) -> Self {
        let title = language.group_command_title(servers);
        Self::new(Kind::GroupCommand, &title)
            .field(language.text(Text::GroupCommandField).to_owned(), false)
            .buttons(
                language,
                &[
                    (Text::GroupRunButton, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            )
    }

    /// Asks before a command runs on sensitive servers, naming them and the
    /// command. A stray Return runs nothing.
    pub fn confirm_group_run(language: Language, command: &str, names: &[&str]) -> Self {
        let mut dialog = Self::new(Kind::GroupConfirm, language.text(Text::GroupConfirmTitle))
            .buttons(
                language,
                &[
                    (Text::GroupRunButton, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.body.push(printable(command));
        dialog
            .body
            .extend(names.iter().take(FIRST_LINES).map(|name| printable(name)));
        if names.len() > FIRST_LINES {
            dialog.body.push("…".to_owned());
        }
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks for the folder shared between computers and the passphrase that
    /// seals what goes there. The second passphrase only matters the first
    /// time.
    pub fn synchronise(language: Language, folder: &str, vault: bool) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::Synchronise, language.text(Text::SyncTitle))
            .field(label(Text::SyncFolderField), false)
            .field(label(Text::SyncPassphraseField), true)
            .field(label(Text::SyncConfirmField), true)
            .buttons(
                language,
                &[
                    (Text::SyncButton, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.fields[0].input.preset(folder);
        dialog.fields[0].picks_folder = true;
        dialog.fields[0].hint = Some(label(Text::SyncFolderHint));
        dialog.body.push(label(Text::SyncExplanation));
        dialog.toggles = vec![
            Toggle {
                indent: 0,
                heading: None,
                detail: None,
                hint: None,
                label: label(Text::SyncVaultToggle),
                on: vault,
            },
            Toggle {
                indent: 0,
                heading: None,
                detail: None,
                hint: None,
                label: label(Text::SyncAutomaticToggle),
                on: false,
            },
        ];
        dialog.language = Some(language);
        dialog
    }

    /// The same form, to change a synchronisation that goes on by itself: its
    /// folder, or its passphrase by replacing what the folder holds.
    pub fn changing(mut self) -> Self {
        let Some(language) = self.language else {
            return self;
        };
        if let Some(automatic) = self.toggles.get_mut(1) {
            automatic.on = true;
        }
        self.toggles.push(Toggle {
            indent: 0,
            heading: None,
            detail: None,
            hint: None,
            label: language.text(Text::SyncReplaceToggle).to_owned(),
            on: false,
        });
        self
    }

    /// Says that the synchronisation goes on by itself, and where: nothing is
    /// typed again by mistake.
    pub fn sync_state(language: Language, folder: &str, vault: bool) -> Self {
        let mut dialog = Self::new(Kind::SyncState, language.text(Text::SyncTitle)).buttons(
            language,
            &[
                (Text::SyncNow, Role::Accept),
                (Text::SyncChange, Role::Apart),
                (Text::SyncTurnOff, Role::Stop),
                (Text::Close, Role::Cancel),
            ],
        );
        let vault = if vault {
            Text::SyncVaultIn
        } else {
            Text::SyncVaultOut
        };
        dialog.body = vec![
            language.text(Text::SyncOn).to_owned(),
            printable(&format!(
                "{} : {folder}",
                language.text(Text::SyncFolderField)
            )),
            language.text(vault).to_owned(),
        ];
        dialog
    }

    /// Says that another computer changed files, taken at the next start.
    pub fn sync_arrived(language: Language, names: &[&str]) -> Self {
        let mut dialog = Self::new(Kind::SyncArrived, language.text(Text::SyncTitle)).buttons(
            language,
            &[
                (Text::SyncRestart, Role::Accept),
                (Text::SyncLater, Role::Cancel),
            ],
        );
        dialog.body = vec![language.text(Text::SyncArrivedExplanation).to_owned()];
        dialog.body.extend(names.iter().map(|name| printable(name)));
        dialog
    }

    /// Puts the folder chosen for the field of that rank in it, and goes on to
    /// what follows.
    pub fn folder_chosen(&mut self, rank: usize, folder: &str) {
        let Some(field) = self.fields.get_mut(rank) else {
            return;
        };
        if !field.picks_folder && !field.picks_file {
            return;
        }
        field.input.preset(folder);
        self.focus(Target::Field(rank + 1));
    }

    /// What the form of the synchronisation holds, the passphrases taken out of
    /// it.
    pub fn sync_form(&mut self) -> SyncForm {
        SyncForm {
            folder: self
                .fields
                .first()
                .map_or_else(String::new, |field| field.input.text().trim().to_owned()),
            passphrase: self.secret(1),
            confirm: self.secret(2),
            vault: self.ticked(0),
            automatic: self.ticked(1),
            replace: self.ticked(2),
        }
    }

    /// Asks what to do with files changed here and in the folder at once. A
    /// stray Return decides nothing.
    pub fn sync_conflicts(language: Language, names: &[&str]) -> Self {
        let mut dialog = Self::new(Kind::SyncConflicts, language.text(Text::SyncConflictTitle))
            .buttons(
                language,
                &[
                    (Text::SyncKeepMine, Role::Accept),
                    (Text::SyncTakeTheirs, Role::Skip),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog
            .body
            .push(language.text(Text::SyncConflictExplanation).to_owned());
        dialog
            .body
            .extend(names.iter().take(FIRST_LINES).map(|name| printable(name)));
        dialog.focus(Target::Button(2));
        dialog
    }

    /// Tells what a synchronisation did. Files received are used after a
    /// restart, which is offered.
    pub fn sync_report(language: Language, lines: &[&str], restart: bool) -> Self {
        let buttons = if restart {
            vec![
                (Text::SyncRestart, Role::Accept),
                (Text::SyncLater, Role::Cancel),
            ]
        } else {
            vec![(Text::Close, Role::Cancel)]
        };
        let mut dialog = Self::new(Kind::SyncReport, language.text(Text::SyncReportTitle))
            .buttons(language, &buttons);
        dialog.body.extend(lines.iter().map(|line| printable(line)));
        if restart {
            dialog
                .body
                .push(language.text(Text::SyncRestartExplained).to_owned());
        }
        dialog
    }

    /// The name typed for a file or a folder.
    pub fn typed_name(&self) -> &str {
        self.workspace_form()
    }

    /// The name typed for a workspace.
    pub fn workspace_form(&self) -> &str {
        self.fields.first().map_or("", |field| field.input.text())
    }

    /// Asks which of these sensitive servers take part in a synchronized
    /// input, none ticked beforehand.
    pub fn sync_sensitive(language: Language, servers: &[String]) -> Self {
        let mut dialog = Self::new(Kind::SyncSensitive, language.text(Text::SensitiveTitle))
            .buttons(
                language,
                &[
                    (Text::StartSync, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog
            .body
            .push(language.text(Text::SensitiveExplanation).to_owned());
        dialog.toggles = servers
            .iter()
            .map(|server| Toggle {
                indent: 0,
                heading: None,
                detail: None,
                hint: None,
                label: printable(server),
                on: false,
            })
            .collect();
        // A stray Return confirms nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks before a text of several lines goes to several panes, showing its
    /// first lines and naming the sensitive servers receiving it.
    pub fn sync_paste(language: Language, text: &str, panes: usize, sensitive: &[String]) -> Self {
        let mut dialog = Self::new(Kind::SyncPaste, language.text(Text::SyncPasteTitle)).buttons(
            language,
            &[
                (Text::SendButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        let lines = crate::sync::split_lines(text);
        dialog.body.push(language.sync_paste(lines.len(), panes));
        if !sensitive.is_empty() {
            let names = printable(&sensitive.join(", "));
            dialog.body.push(language.sensitive_among(&names));
        }
        dialog
            .body
            .extend(lines.iter().take(FIRST_LINES).map(|line| printable(line)));
        if lines.len() > FIRST_LINES {
            dialog.body.push("…".to_owned());
        }
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks before a paste of several lines goes to a program that would run
    /// them as they arrive.
    pub fn paste(language: Language, text: &str) -> Self {
        let mut dialog = Self::new(Kind::SyncPaste, language.text(Text::PasteTitle)).buttons(
            language,
            &[(Text::Paste, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        let lines = crate::sync::split_lines(text);
        dialog.body.push(language.paste_lines(lines.len()));
        dialog
            .body
            .extend(lines.iter().take(FIRST_LINES).map(|line| printable(line)));
        if lines.len() > FIRST_LINES {
            dialog.body.push("…".to_owned());
        }
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks before closing a tab whose sessions are still running.
    pub fn close_tab(language: Language, sessions: usize) -> Self {
        let mut dialog = Self::new(Kind::CloseTab, language.text(Text::CloseTabTitle)).buttons(
            language,
            &[(Text::CloseTab, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        dialog.body.push(language.running_sessions(sessions));
        // A stray Return closes nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks what to do with the `tmux` session of the servers being left:
    /// ended on the server, or kept to resume later. Keeping is the default.
    pub fn end_tmux(language: Language, sessions: usize) -> Self {
        let mut dialog = Self::new(Kind::EndTmux, language.text(Text::EndTmuxTitle)).buttons(
            language,
            &[
                (Text::EndTmuxEnd, Role::Accept),
                (Text::EndTmuxKeep, Role::Apart),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body.push(language.tmux_left(sessions));
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks before closing terminals whose files are being transferred.
    pub fn cut_transfers(language: Language) -> Self {
        let title = language.text(Text::CutTransfersTitle);
        let mut dialog = Self::new(Kind::CutTransfers, title).buttons(
            language,
            &[
                (Text::CutTransfersButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog
            .body
            .push(language.text(Text::CutTransfersBody).to_owned());
        // A stray Return cuts nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks before the application ends while files are being transferred.
    pub fn quit_transfers(language: Language) -> Self {
        let title = language.text(Text::QuitTransfersTitle);
        let mut dialog = Self::new(Kind::CutTransfers, title).buttons(
            language,
            &[(Text::Quit, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        dialog
            .body
            .push(language.text(Text::CutTransfersBody).to_owned());
        // A stray Return quits nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks how a file edited is to be written back, the first time it is
    /// saved: by renaming, which replaces the file, or over it, which keeps
    /// what it is.
    pub fn edit_way(language: Language, name: &str) -> Self {
        let title = language.text(Text::EditWayTitle);
        let mut dialog = Self::new(Kind::EditWay, title).buttons(
            language,
            &[
                (Text::EditByRename, Role::Accept),
                (Text::EditInPlace, Role::Apart),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body.push(printable(name));
        dialog
            .body
            .push(language.text(Text::EditWayBody).to_owned());
        dialog.body.extend(language.transfer_costs(true, true));
        // A stray Return writes nothing.
        dialog.focus(Target::Button(2));
        dialog
    }

    /// Asks how several servers open at once: in the panes of `tabs` tabs, or
    /// each in its own. `name` is that of their folder or tag, when they have
    /// one in common.
    pub fn open_group(language: Language, name: Option<&str>, servers: usize, tabs: usize) -> Self {
        let title = language.open_group_title(name, servers);
        let mut dialog = Self::new(Kind::OpenGroup, &title).buttons(
            language,
            &[
                (Text::InPanes, Role::Accept),
                (Text::TabEach, Role::Apart),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body.push(language.open_group_body(servers, tabs));
        // A stray Return does not open many of them.
        let usual = if servers > MANY { 2 } else { 0 };
        dialog.focus(Target::Button(usual));
        dialog
    }

    /// What sharing with an agent means, before it is allowed the first time.
    pub fn allow_agents(language: Language) -> Self {
        let mut dialog = Self::new(Kind::AllowAgents, language.text(Text::AllowAgentsTitle))
            .buttons(
                language,
                &[
                    (Text::AllowAgents, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.body = [
            Text::AllowAgentsReads,
            Text::AllowAgentsActs,
            Text::AllowAgentsProvider,
        ]
        .map(|text| language.text(text).to_owned())
        .into();
        // Allowing is a choice, not a stray Return.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// What letting an agent run without a click means, each time.
    pub fn trust_agent(language: Language, panes: &[u32]) -> Self {
        let mut dialog = Self::new(Kind::TrustAgent, language.text(Text::RunUnaskedTitle)).buttons(
            language,
            &[
                (Text::AllowAgents, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body = vec![
            language.runs_unasked_what(panes),
            language.text(Text::RunUnaskedHarm).to_owned(),
            language.text(Text::RunUnaskedStill).to_owned(),
        ];
        dialog.focus(Target::Button(1));
        dialog
    }

    /// What the application is: its name, its version, and a button showing the
    /// licences of what it carries, when it carries them.
    pub fn about(language: Language, version: &str, edition: Edition, licences: bool) -> Self {
        let mut buttons = vec![(Text::Close, Role::Cancel)];
        if licences {
            buttons.insert(0, (Text::Licences, Role::Licences));
        }
        let mut dialog = Self::new(Kind::About, &language.about_title(edition.name()))
            .buttons(language, &buttons);
        dialog.logo = true;
        dialog.body.push(language.version(version));
        if edition == Edition::Trial {
            dialog
                .body
                .push(language.text(Text::TrialExplained).to_owned());
        }
        dialog.focus(Target::Button(buttons.len() - 1));
        dialog
    }

    /// Says that another instance uses the same files.
    pub fn already_open(language: Language, edition: Edition) -> Self {
        let mut dialog =
            Self::new(Kind::About, edition.name()).buttons(language, &[(Text::Quit, Role::Cancel)]);
        dialog.body.push(language.already_open(edition.name()));
        dialog
    }

    /// Offers a build made to be tried to start from the files of SGKterm.
    pub fn copy_data(language: Language, from: &str) -> Self {
        let mut dialog = Self::new(Kind::CopyData, &language.copy_data_title(from)).buttons(
            language,
            &[
                (Text::CopyThem, Role::Accept),
                (Text::StartEmpty, Role::Cancel),
            ],
        );
        dialog.body.push(language.copy_data_explained(from));
        // A stray Return copies nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// Asks for the master password of a vault to be created, twice.
    pub fn create_vault(language: Language) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::CreateVault, language.text(Text::CreateVaultTitle))
            .field(label(Text::MasterPassword), true)
            .field(label(Text::ConfirmPassword), true)
            .buttons(
                language,
                &[(Text::Create, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.body.push(label(Text::VaultExplanation));
        dialog
    }

    /// Asks for the master password of the vault.
    pub fn unlock_vault(language: Language) -> Self {
        Self::new(Kind::UnlockVault, language.text(Text::UnlockVaultTitle))
            .field(language.text(Text::MasterPassword).to_owned(), true)
            .buttons(
                language,
                &[
                    (Text::Unlock, Role::Accept),
                    (Text::ForgottenPassword, Role::Forgotten),
                    (Text::Cancel, Role::Cancel),
                ],
            )
    }

    /// The warning before an empty vault takes the place of one whose master
    /// password is lost; `replaces` says that a former one is already kept.
    pub fn forgotten_vault(language: Language, replaces: bool) -> Self {
        let label = |text| language.text(text).to_owned();
        let title = language.text(Text::ForgottenVaultTitle);
        let mut dialog = Self::new(Kind::ForgottenVault, title).buttons(
            language,
            &[(Text::Continue, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        dialog.body = vec![
            label(Text::ForgottenVaultExplanation),
            label(Text::FormerVaultKept),
        ];
        if replaces {
            dialog.body.push(label(Text::FormerVaultReplaced));
        }
        // A stray Return replaces nothing.
        dialog.focus(Target::Button(1));
        dialog
    }

    /// The master password of the vault taking the place of another.
    pub fn replace_vault(language: Language) -> Self {
        Self {
            title: language.text(Text::ReplaceVaultTitle).to_owned(),
            ..Self::create_vault(language)
        }
    }

    /// The current master password, then the new one twice; `trusted` says that
    /// Touch ID opens the vault, which this ends.
    pub fn change_password(language: Language, trusted: bool) -> Self {
        let label = |text| language.text(text).to_owned();
        let title = language.text(Text::ChangePasswordTitle);
        let mut dialog = Self::new(Kind::ChangePassword, title)
            .field(label(Text::CurrentPassword), true)
            .field(label(Text::NewPassword), true)
            .field(label(Text::NewPasswordAgain), true)
            .buttons(
                language,
                &[(Text::Change, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        if trusted {
            dialog.body.push(label(Text::ChangeEndsTouchId));
        }
        dialog
    }

    /// Says that the master password was changed; `trusted` as above.
    pub fn password_changed(language: Language, trusted: bool) -> Self {
        let title = language.text(Text::PasswordChanged);
        let mut dialog = Self::new(Kind::PasswordChanged, title)
            .buttons(language, &[(Text::Close, Role::Cancel)]);
        if trusted {
            let ended = language.text(Text::TouchIdEnded).to_owned();
            dialog.body.push(ended);
        }
        dialog
    }

    /// Offers Touch ID beside the master password, when it can open the vault.
    pub fn with_touch_id(mut self, offered: bool) -> Self {
        if offered {
            let button = Button {
                label: "Touch ID".to_owned(),
                role: Role::Device,
                disabled: false,
            };
            self.buttons.insert(1.min(self.buttons.len()), button);
        }
        self
    }

    /// Asks whether Touch ID may open the vault, saying what to watch for.
    pub fn trust_touch_id(language: Language) -> Self {
        let mut dialog = Self::new(Kind::TrustDevice, language.text(Text::TouchIdTitle)).buttons(
            language,
            &[
                (Text::EnableTouchId, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body = vec![
            language.text(Text::TouchIdExplanation).to_owned(),
            language.text(Text::TouchIdAdvice).to_owned(),
        ];
        // Return alone must not weaken the vault.
        dialog.focus = 1;
        dialog
    }

    /// Asks for the master password, to stop Touch ID opening the vault.
    pub fn disable_touch_id(language: Language) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::DistrustDevice, language.text(Text::DisableTouchId))
            .field(label(Text::MasterPassword), true)
            .buttons(
                language,
                &[
                    (Text::DisableTouchId, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.body.push(label(Text::TouchIdRemoval));
        dialog
    }

    /// Describes a key to create.
    pub fn new_key(language: Language) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::NewKey, language.text(Text::NewKeyTitle))
            .field(label(Text::KeyName), false)
            .field(label(Text::KeyComment), false)
            .field(label(Text::PassphraseOptional), true)
            .field(label(Text::ConfirmPassphrase), true)
            .buttons(
                language,
                &[(Text::Create, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        if let Some(name) = dialog.fields.first_mut() {
            name.input.preset("id_ed25519");
        }
        dialog
    }

    /// Asks what to do with the password of `sudo` kept for `account`, offered
    /// on tags and servers that no longer exist. Without the vault open, it
    /// cannot be deleted.
    pub fn sudo_lost_targets(language: Language, account: &str, can_delete: bool) -> Self {
        let mut buttons = vec![(Text::DisableSudoButton, Role::Accept)];
        if can_delete {
            buttons.push((Text::DeletePasswordButton, Role::Remove));
        }
        buttons.push((Text::Later, Role::Cancel));
        let mut dialog = Self::new(Kind::SudoLost, language.text(Text::SudoLostTitle))
            .buttons(language, &buttons);
        dialog.body.push(language.sudo_lost(account));
        dialog
    }

    /// Another value for a password the vault keeps.
    pub fn change_kept_password(language: Language, id: &SecretId) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::ChangeKept, language.text(Text::ChangeKeptTitle))
            .field(label(Text::PasswordField), true)
            .field(label(Text::KeptPasswordAgain), true)
            .buttons(
                language,
                &[(Text::Change, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        // Which folder or server is not known here: the account says enough.
        let row = vault_row(id, &|_| Some(String::new()));
        let kind = row
            .group
            .map(|group| language.text(group.text()).to_owned());
        let said: Vec<String> = [Some(row.title), Some(row.detail), kind]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        dialog.body.push(said.join(" · "));
        dialog
    }

    /// What [`Self::change_kept_password`] was given.
    pub fn new_kept_value(&mut self, language: Language) -> Option<Secret> {
        self.typed_password(language, 0)
    }

    /// A password typed twice, from the field of rank `first`. Its length is
    /// not ours to judge: a server chose its own rules.
    fn typed_password(&mut self, language: Language, first: usize) -> Option<Secret> {
        let problem = if !self.agree(first, first + 1) {
            Some(Text::Mismatch)
        } else if self
            .fields
            .get(first)
            .is_none_or(|field| field.input.text().is_empty())
        {
            Some(Text::PasswordWanted)
        } else {
            None
        };
        if let Some(problem) = problem {
            self.error = Some(language.text(problem).to_owned());
            return None;
        }
        drop(self.secret(first + 1));
        Some(self.secret(first))
    }

    /// Hands over the content of a field.
    pub fn secret(&mut self, rank: usize) -> Secret {
        self.fields
            .get_mut(rank)
            .map_or_else(String::new, |field| field.input.take())
            .into()
    }

    /// Whether two fields hold the same text.
    fn agree(&self, first: usize, second: usize) -> bool {
        let text = |rank: usize| self.fields.get(rank).map(|field| field.input.text());
        text(first) == text(second)
    }

    /// The master password typed twice, if it can protect a vault; otherwise the
    /// dialog says why.
    pub fn new_password(&mut self, language: Language) -> Option<Secret> {
        self.typed_twice(language, 0)
    }

    /// The current master password, and the new one typed twice if it can
    /// protect a vault; otherwise the dialog says why.
    pub fn changed_password(&mut self, language: Language) -> Option<(Secret, Secret)> {
        let new = self.typed_twice(language, 1)?;
        Some((self.secret(0), new))
    }

    fn typed_twice(&mut self, language: Language, first: usize) -> Option<Secret> {
        let problem = if !self.agree(first, first + 1) {
            Some(language.text(Text::Mismatch).to_owned())
        } else if self
            .fields
            .get(first)
            .is_none_or(|field| field.input.text().chars().count() < SHORTEST)
        {
            Some(language.vault_error(&VaultError::TooShort))
        } else {
            None
        };
        if problem.is_some() {
            self.error = problem;
            return None;
        }
        // The confirmation goes too: nothing typed stays behind, and should the
        // vault refuse, typing starts over from the first field.
        self.focus(Target::Field(0));
        self.secret(first + 1);
        Some(self.secret(first))
    }

    /// The passphrase typed twice for a new key, or none of it; `None` when the
    /// two differ, which the dialog says.
    pub fn key_passphrase(&mut self, language: Language) -> Option<Option<Secret>> {
        if !self.agree(2, 3) {
            self.error = Some(language.text(Text::Mismatch).to_owned());
            return None;
        }
        let passphrase = self.secret(2);
        Some(Some(passphrase).filter(|passphrase| !passphrase.expose().is_empty()))
    }

    /// Ticks or unticks a box.
    pub fn toggle_option(&mut self, rank: usize) {
        if let Some(toggle) = self.toggles.get_mut(rank) {
            toggle.on = !toggle.on;
        }
        self.exchange_ticked(rank);
    }

    fn ticked(&self, rank: usize) -> bool {
        self.toggles.get(rank).is_some_and(|toggle| toggle.on)
    }

    /// The Kerberos ticket: where the user stands, and what SGKterm may do.
    pub fn ticket(
        language: Language,
        status: &TicketStatus,
        preferences: &TicketPreferences,
        now: SystemTime,
    ) -> Self {
        let label = |text| language.text(text).to_owned();
        let renewable = matches!(
            status,
            TicketStatus::Valid(held)
                if held.renewable_until.is_some_and(|until| until > held.ends)
        );
        let mut buttons = vec![(Text::GetTicket, Role::Accept)];
        if renewable {
            buttons.push((Text::Renew, Role::Renew));
        }
        if preferences.managed {
            buttons.push((Text::StopKeeping, Role::Stop));
        }
        buttons.push((Text::Save, Role::SaveTicketChoices));
        buttons.push((Text::KerberosMenu, Role::KerberosSetup));
        buttons.push((Text::Close, Role::Cancel));
        let mut dialog = Self::new(Kind::Ticket, language.text(Text::TicketTitle))
            .field(label(Text::TicketAccount), false)
            .field(label(Text::PasswordField), true)
            .field(label(Text::TicketCode), true)
            .field(label(Text::TicketCache), false)
            .buttons(language, &buttons);
        dialog.body = vec![language.ticket_status(status, now)];
        let held = match status {
            TicketStatus::Absent => None,
            TicketStatus::Valid(held) | TicketStatus::Expired(held) => Some(&held.principal),
        };
        let account = preferences.principal.as_ref().or(held);
        let filled = [
            account.map(String::as_str),
            None,
            None,
            preferences.cache.as_deref(),
        ];
        for (field, text) in dialog.fields.iter_mut().zip(filled) {
            if let Some(text) = text {
                field.input.preset(&printable(text));
            }
        }
        dialog.toggles = [
            (Text::KeepTicket, preferences.managed),
            (Text::RememberPassword, preferences.remember),
        ]
        .map(|(text, on)| Toggle {
            indent: 0,
            heading: None,
            detail: None,
            hint: None,
            label: label(text),
            on,
        })
        .into();
        // The password is what is typed next, when the account is known.
        if account.is_some() {
            dialog.focus = 1;
        }
        dialog
    }

    /// Says whether the vault holds the password of the account, as the
    /// identities do: the field says it is saved, and it can be erased. `kept`
    /// is nothing when it cannot be known, the vault being closed.
    pub fn note_kept_password(
        &mut self,
        language: Language,
        vault: VaultState,
        kept: Option<bool>,
    ) {
        let remember = self.toggles.get(1).is_some_and(|toggle| toggle.on);
        self.ticket_kept = remember && kept == Some(true);
        self.forgetting_ticket = false;
        let text = match vault {
            VaultState::Locked if remember && kept != Some(false) => {
                Some(Text::PasswordInLockedVault)
            }
            VaultState::Locked => None,
            _ if self.ticket_kept => Some(Text::PasswordKept),
            _ => None,
        };
        if let Some(field) = self.fields.get_mut(1) {
            field.hint = text.map(|text| language.text(text).to_owned());
        }
    }

    /// Whether the field of the password says one is kept, and may erase it.
    pub fn ticket_keeps_password(&self) -> bool {
        self.kind == Kind::Ticket && self.ticket_kept
    }

    /// Whether the kept password is to be erased.
    pub fn ticket_forgets(&self) -> bool {
        self.forgetting_ticket
    }

    /// Asks for the kept password to be erased, or takes that back.
    pub fn toggle_ticket_forget(&mut self) {
        self.forgetting_ticket = !self.forgetting_ticket;
        self.error = None;
    }

    /// Says that the Kerberos configuration can be written from SGKterm.
    pub fn suggest_kerberos(&mut self, language: Language) {
        self.body
            .push(language.text(Text::KerberosSuggested).to_owned());
    }

    /// Says that the directory cannot be read without a ticket.
    pub fn needed_for_directory(&mut self, language: Language) {
        self.error = Some(language.text(Text::DirectoryNeedsTicket).to_owned());
    }

    /// Says that `count` connections wait for this ticket, which they may do
    /// without.
    pub fn holding(&mut self, language: Language, count: usize) {
        self.error = Some(language.ticket_awaited(count));
        self.set_buttons(
            language,
            &[
                (Text::GetTicket, Role::Accept),
                (Text::WithoutTicket, Role::Skip),
                (Text::KerberosMenu, Role::KerberosSetup),
                (Text::Close, Role::Cancel),
            ],
        );
    }

    /// Says that the answer of the realm is awaited.
    pub fn waiting(&mut self, language: Language) {
        self.error = None;
        self.body.truncate(1);
        self.body.push(language.text(Text::AskingRealm).to_owned());
        self.awaiting = true;
    }

    /// Whether the answer of the realm is awaited.
    pub fn is_waiting(&self) -> bool {
        self.kind == Kind::Ticket && self.awaiting
    }

    /// Says what prevents going on, back at the password.
    pub fn refused(&mut self, problem: String) {
        self.awaiting = false;
        self.body.truncate(1);
        self.error = Some(problem);
        self.focus(Target::Field(1));
    }

    /// What a ticket dialog asks for, emptying its secret fields.
    pub fn ticket_form(&mut self) -> TicketForm {
        let typed = |dialog: &Self, rank: usize| {
            let text = dialog
                .fields
                .get(rank)
                .map_or("", |f| f.input.text().trim());
            Some(text.to_owned()).filter(|text| !text.is_empty())
        };
        let principal = typed(self, 0);
        let cache = typed(self, 3);
        let filled = |secret: Secret| Some(secret).filter(|s| !s.expose().is_empty());
        let password = filled(self.secret(1));
        let code = filled(self.secret(2));
        TicketForm {
            preferences: TicketPreferences {
                managed: self.ticked(0),
                principal,
                code: code.is_some(),
                remember: self.ticked(1),
                cache,
            },
            password,
            code,
            forget: self.forgetting_ticket,
        }
    }

    /// Offers what the vault can do about a secret being asked: keep it,
    /// whether the vault is open yet or not, and give the one it holds.
    fn with_vault(mut self, language: Language, state: Option<VaultState>) -> Self {
        let Some(state) = state else {
            return self;
        };
        self.toggles = vec![Toggle {
            indent: 0,
            heading: None,
            detail: None,
            hint: None,
            label: language.text(Text::RememberSecret).to_owned(),
            on: false,
        }];
        self.vault = Some(state);
        let offer = match state {
            VaultState::Open => return self,
            VaultState::Locked => Text::UnlockVault,
            VaultState::Absent => Text::CreateVault,
        };
        let button = Button {
            label: language.text(offer).to_owned(),
            role: Role::Vault,
            disabled: false,
        };
        self.buttons.insert(1.min(self.buttons.len()), button);
        // The focus stays where it was, counted among the buttons.
        self
    }

    /// Whether the vault has to be opened, or created, before this answer is
    /// given: the secret is to be kept and the vault is not open.
    pub fn needs_vault(&self, role: Role) -> bool {
        role == Role::Accept
            && matches!(self.kind, Kind::Secret | Kind::Interactive)
            && self.vault.is_some_and(|state| state != VaultState::Open)
            && self.ticked(0)
    }

    /// Puts a question of a session. Everything coming from outside is cleaned.
    pub fn question(language: Language, question: &Question) -> Self {
        let text = |text| language.text(text).to_owned();
        let secret = |title, line: String, label: Text, retry: bool, vault| {
            let mut dialog = Self::new(Kind::Secret, language.text(title))
                .field(text(label), true)
                .buttons(
                    language,
                    &[
                        (Text::Continue, Role::Accept),
                        (Text::Skip, Role::Skip),
                        (Text::Cancel, Role::Cancel),
                    ],
                );
            dialog.body.push(line);
            dialog.error = retry.then(|| text(Text::SecretRefused));
            dialog.with_vault(language, vault)
        };
        match question {
            Question::HostKey {
                server,
                algorithm,
                fingerprint,
            } => {
                let mut dialog = Self::new(Kind::HostKey, language.text(Text::HostKeyTitle))
                    .buttons(
                        language,
                        &[(Text::Trust, Role::Accept), (Text::Refuse, Role::Cancel)],
                    );
                dialog.body = vec![
                    text(Text::HostKeyExplanation),
                    language.labelled(Text::ServerLabel, server),
                    language.labelled(Text::AlgorithmLabel, algorithm),
                    language.labelled(Text::FingerprintLabel, fingerprint),
                ];
                // Return alone must not trust an unknown server.
                dialog.focus = 1;
                dialog
            }
            Question::HostKeyChanged {
                server,
                algorithm,
                fingerprint,
                previous,
                file,
                line,
            } => {
                let mut dialog = Self::new(Kind::HostKey, language.text(Text::HostKeyChangedTitle))
                    .buttons(
                        language,
                        &[
                            (Text::ReplaceKey, Role::Accept),
                            (Text::Refuse, Role::Cancel),
                        ],
                    );
                dialog.body = vec![
                    text(Text::HostKeyChangedExplanation),
                    language.labelled(Text::ServerLabel, server),
                ];
                for recorded in previous {
                    let line = language.labelled(Text::RecordedKeyLabel, recorded);
                    dialog.body.push(line);
                }
                let place = format!("{}:{line}", file.display());
                dialog.body.extend([
                    language.labelled(Text::RecordedInLabel, &printable(&place)),
                    language.labelled(Text::AlgorithmLabel, algorithm),
                    language.labelled(Text::NewKeyLabel, fingerprint),
                ]);
                // Return alone must not replace a key.
                dialog.focus = 1;
                dialog
            }
            Question::Password {
                account,
                retry,
                vault,
            } => secret(
                Text::PasswordTitle,
                printable(account),
                Text::PasswordField,
                *retry,
                *vault,
            ),
            Question::Passphrase { key, retry, vault } => secret(
                Text::PassphraseTitle,
                printable_path(key),
                Text::PassphraseField,
                *retry,
                *vault,
            ),
            Question::Interactive {
                account,
                name,
                instructions,
                prompts,
                retry,
                vault,
            } => {
                let mut dialog =
                    Self::new(Kind::Interactive, language.text(Text::InteractiveTitle));
                dialog.error = retry.then(|| text(Text::SecretRefused));
                // The account comes first: the rest is what the server says.
                dialog.body = [account.as_str(), name]
                    .into_iter()
                    .chain(instructions.lines().take(10))
                    .map(printable)
                    .filter(|line| !line.is_empty())
                    .collect();
                for prompt in prompts {
                    dialog = dialog.field(printable(&prompt.text), !prompt.echo);
                }
                dialog
                    .buttons(
                        language,
                        &[(Text::Continue, Role::Accept), (Text::Cancel, Role::Cancel)],
                    )
                    .with_vault(language, *vault)
            }
        }
    }

    /// What the dialog shows above its buttons, from the top: what Tab walks.
    pub fn widgets(&self) -> Vec<Target> {
        if let Some(widgets) = self.form_widgets() {
            return widgets;
        }
        if let Some(page) = self.page {
            return std::iter::once(Target::Pages)
                .chain(self.page_widgets(page))
                .collect();
        }
        let table = self.table.as_ref().map(|_| Target::Table);
        table
            .into_iter()
            .chain((0..self.fields.len()).map(Target::Field))
            .chain(self.tags.as_ref().map(|_| Target::Tags))
            .chain(self.area.as_ref().map(|_| Target::Area))
            .chain((0..self.choices.len()).map(Target::Choice))
            .chain((0..self.toggles.len()).map(Target::Toggle))
            .collect()
    }

    /// The role of the button drawn as the one most wanted, to be asked as the
    /// dialog opens: none when it opens on giving up, so that nothing invites
    /// to what a stray Return would not do.
    pub fn main_role(&self) -> Option<Role> {
        if let Target::Button(rank) = self.target()
            && self
                .buttons
                .get(rank)
                .is_some_and(|button| button.role == Role::Cancel)
        {
            return None;
        }
        let enabled = self.buttons.iter().filter(|button| !button.disabled);
        let mut roles = enabled.map(|button| button.role);
        roles.find(|&role| role != Role::Cancel)
    }

    /// What has the focus.
    pub fn target(&self) -> Target {
        let widgets = self.widgets();
        widgets
            .get(self.focus)
            .copied()
            .unwrap_or_else(|| Target::Button(self.focus - widgets.len()))
    }

    /// Whether what is typed now is a secret.
    pub fn typing_secret(&self) -> bool {
        match self.target() {
            Target::Field(rank) => self.fields.get(rank).is_some_and(|f| f.input.masked),
            Target::Pages
            | Target::Table
            | Target::Tags
            | Target::Area
            | Target::Choice(_)
            | Target::Toggle(_)
            | Target::AddRow(_)
            | Target::Button(_) => false,
        }
    }

    /// Moves the focus to a field or a button.
    pub fn focus(&mut self, target: Target) {
        // What another page asks is shown first.
        if self.page.is_some()
            && let Some(page) = self.page_of(target)
        {
            self.page = Some(page);
        }
        let widgets = self.widgets();
        let rank = match target {
            Target::Button(button) => Some(widgets.len() + button),
            widget => widgets.iter().position(|&shown| shown == widget),
        };
        if let Some(rank) = rank.filter(|&rank| rank < self.targets() && !self.disabled(rank)) {
            self.focus = rank;
            self.list = None;
        }
    }

    fn targets(&self) -> usize {
        self.widgets().len() + self.buttons.len()
    }

    /// Whether what stands at that rank of the focus cannot take it.
    fn disabled(&self, rank: usize) -> bool {
        rank.checked_sub(self.widgets().len())
            .and_then(|button| self.buttons.get(button))
            .is_some_and(|button| button.disabled)
    }

    /// The next rank of the focus that may take it.
    fn step(&mut self, forward: bool) {
        let targets = self.targets().max(1);
        let step = if forward { 1 } else { targets - 1 };
        for _ in 0..targets {
            self.focus = (self.focus + step) % targets;
            if !self.disabled(self.focus) {
                break;
            }
        }
        self.list = None;
    }

    /// The options of a choice that are shown: all of them, or in a list that is
    /// searched, those holding every word typed.
    pub fn visible_options(&self, rank: usize) -> Vec<usize> {
        let Some(choice) = self.choices.get(rank) else {
            return Vec::new();
        };
        let typed = match &self.list {
            Some(list) if list.rank == rank && choice.searchable => list.typed.as_str(),
            _ => "",
        };
        let words: Vec<&str> = typed.split_whitespace().collect();
        choice
            .options
            .iter()
            .enumerate()
            .filter(|(_, option)| {
                let option = option.to_lowercase();
                words.iter().all(|word| option.contains(word))
            })
            .map(|(rank, _)| rank)
            .collect()
    }

    /// What is typed in the open list of a choice that is searched.
    pub fn typed_in_list(&self) -> Option<&str> {
        let list = self.list.as_ref()?;
        self.choices
            .get(list.rank)?
            .searchable
            .then_some(list.typed.as_str())
    }

    /// The choice whose list is open, and the option highlighted in it.
    pub fn opened(&self) -> Option<(usize, usize)> {
        self.list.as_ref().map(|list| (list.rank, list.option))
    }

    /// Opens the list of a choice, on the chosen option.
    pub fn open_choice(&mut self, rank: usize) {
        let Some(chosen) = self.choices.get(rank).map(|choice| choice.chosen) else {
            return;
        };
        self.focus(Target::Choice(rank));
        self.list = Some(List {
            rank,
            option: chosen,
            typed: String::new(),
        });
    }

    /// Closes an open list without choosing, and says whether one was open.
    pub fn close_choice(&mut self) -> bool {
        self.list.take().is_some()
    }

    /// Highlights the following option of the open list, or the preceding one.
    pub fn highlight(&mut self, forward: bool) {
        let Some(rank) = self.list.as_ref().map(|list| list.rank) else {
            return;
        };
        let searched = self
            .choices
            .get(rank)
            .is_some_and(|choice| choice.searchable);
        if searched {
            let shown = self.visible_options(rank);
            if let (Some(list), false) = (&mut self.list, shown.is_empty()) {
                let at = shown.iter().position(|&option| option == list.option);
                let next = match (at, forward) {
                    (None, true) => 0,
                    (None, false) => shown.len() - 1,
                    (Some(at), true) => (at + 1) % shown.len(),
                    (Some(at), false) => (at + shown.len() - 1) % shown.len(),
                };
                list.option = shown[next];
            }
            return;
        }
        let Some(list) = &mut self.list else {
            return;
        };
        let count = self
            .choices
            .get(list.rank)
            .map_or(0, |choice| choice.options.len());
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            list.option = (list.option + step) % count;
            list.typed.clear();
        }
    }

    /// Chooses an option of a choice, and closes its list. Where several are
    /// taken together, it is ticked or unticked and the list stays open.
    pub fn pick(&mut self, rank: usize, option: usize) {
        let Some(choice) = self.choices.get_mut(rank) else {
            return;
        };
        if option >= choice.options.len() {
            return;
        }
        choice.chosen = option;
        self.recount();
        let Some(choice) = self.choices.get_mut(rank) else {
            return;
        };
        if let Some(several) = &mut choice.several {
            if !several.ticked.remove(&option) {
                several.ticked.insert(option);
            }
            several.say(&choice.options);
            if let Some(list) = &mut self.list {
                list.option = option;
                list.typed.clear();
            }
        } else {
            self.list = None;
        }
        self.error = None;
        self.refresh();
    }

    /// Highlights the option of the open list that what is typed leads to.
    pub fn seek(&mut self, typed: &str) {
        if let Some(list) = &mut self.list {
            list.typed.push_str(&typed.to_lowercase());
            self.find_typed();
        }
    }

    /// Takes back the last character typed in the open list.
    pub fn seek_back(&mut self) {
        if let Some(list) = &mut self.list {
            list.typed.pop();
            self.find_typed();
        }
    }

    /// The first option starting with what is typed, or one of whose folders
    /// does; failing that, the first one holding it.
    fn find_typed(&mut self) {
        // Where the list is searched, the first of the options kept is highlighted.
        if let Some(rank) = self.list.as_ref().map(|list| list.rank)
            && self
                .choices
                .get(rank)
                .is_some_and(|choice| choice.searchable)
        {
            let shown = self.visible_options(rank);
            if let (Some(list), Some(&first)) = (&mut self.list, shown.first()) {
                list.option = first;
            }
            return;
        }
        let Some(list) = &mut self.list else {
            return;
        };
        if list.typed.is_empty() {
            return;
        }
        let Some(choice) = self.choices.get(list.rank) else {
            return;
        };
        let options: Vec<String> = choice
            .options
            .iter()
            .map(|option| option.to_lowercase())
            .collect();
        let starting = options.iter().position(|option| {
            option.starts_with(&list.typed)
                || option.split('/').any(|part| part.starts_with(&list.typed))
        });
        let holding = || {
            options
                .iter()
                .position(|option| option.contains(&list.typed))
        };
        if let Some(found) = starting.or_else(holding) {
            list.option = found;
        }
    }

    /// Takes the following option of a choice, or the preceding one.
    pub fn cycle_choice(&mut self, rank: usize, forward: bool) {
        self.list = None;
        if let Some(choice) = self.choices.get_mut(rank) {
            let count = choice.options.len();
            // What several ticks said is not undone by an arrow.
            let ticks = choice.several.as_ref().map(|several| several.ticked.len());
            if count > 0 && ticks.is_none_or(|ticks| ticks < 2) {
                let step = if forward { 1 } else { count - 1 };
                if ticks == Some(0) {
                    choice.chosen = if forward { 0 } else { count - 1 };
                } else {
                    choice.chosen = (choice.chosen + step) % count;
                }
                if let Some(several) = &mut choice.several {
                    several.ticked = BTreeSet::from([choice.chosen]);
                    several.say(&choice.options);
                }
                self.error = None;
            }
            self.refresh();
        }
        self.recount();
    }

    /// Moves the focus forward, round to the start.
    pub fn next(&mut self) {
        self.step(true);
    }

    /// Moves the focus back, round to the end.
    pub fn previous(&mut self) {
        self.step(false);
    }

    /// The field holding the focus, to be edited: what was said of the previous
    /// attempt no longer holds. [`edited`](Self::edited) is to be called once it
    /// is.
    pub fn field_mut(&mut self) -> Option<&mut TextField> {
        let field = match self.target() {
            Target::Field(rank) => &mut self.fields.get_mut(rank)?.input,
            Target::Tags => &mut self.tags.as_mut()?.input,
            Target::Pages
            | Target::Table
            | Target::Area
            | Target::Choice(_)
            | Target::Toggle(_)
            | Target::AddRow(_)
            | Target::Button(_) => {
                return None;
            }
        };
        self.error = None;
        self.suggested = None;
        Some(field)
    }

    /// A click in the field of several lines, under its text: the field takes
    /// the keyboard, with its cursor at the end.
    pub fn click_below_text(&mut self) {
        if self.area.is_some() {
            self.focus(Target::Area);
            if let Some(area) = self.area_mut() {
                area.click_end();
            }
        }
    }

    /// The text of several lines, when it has the focus, to be edited.
    pub fn area_mut(&mut self) -> Option<&mut TextArea> {
        if self.target() != Target::Area {
            return None;
        }
        self.error = None;
        self.area.as_mut()
    }

    /// Takes account of what was just typed.
    pub fn edited(&mut self) {
        self.narrow_identities();
        self.split_tags();
        self.refresh();
        self.preview_values();
    }

    /// What the Return key chooses, if it does more than move the focus.
    pub fn submit(&mut self) -> Option<Role> {
        // In an open list, Return picks.
        if let Some((rank, option)) = self.opened() {
            // Where the list is searched, only what is shown is picked.
            if self.visible_options(rank).contains(&option) {
                self.pick(rank, option);
            }
            return None;
        }
        if self.target() == Target::Table {
            return self.enter_row();
        }
        // Among the tags, it first makes a chip.
        if self.enter_tag() {
            return None;
        }
        let writes = self.target() == Target::Field(0);
        if let Some(rank) = self.suggested.filter(|_| writes) {
            self.take_suggestion(rank);
        }
        match self.target() {
            Target::Button(button) => self
                .buttons
                .get(button)
                .filter(|button| !button.disabled)
                .map(|button| button.role),
            Target::Toggle(rank) => {
                self.toggle_option(rank);
                None
            }
            Target::AddRow(list) => {
                self.add_row(list);
                None
            }
            Target::Field(field)
                if matches!(
                    self.kind,
                    Kind::Interactive
                        | Kind::CreateVault
                        | Kind::ChangePassword
                        | Kind::NewKey
                        | Kind::AddPassword
                        | Kind::ChangeKept
                        | Kind::Synchronise
                ) && field + 1 < self.fields.len() =>
            {
                self.next();
                None
            }
            Target::Pages | Target::Field(_) | Target::Tags | Target::Choice(_) => {
                Some(Role::Accept)
            }
            // Return breaks a line there.
            Target::Area => {
                if let Some(area) = self.area_mut() {
                    area.insert("\n");
                }
                None
            }
            Target::Table => None,
        }
    }

    /// The answer a button gives to the question, emptying the fields.
    pub fn answer(&mut self, role: Role) -> Answer {
        let remember = self.ticked(0);
        let mut secrets = self
            .fields
            .iter_mut()
            .map(|field| Secret::from(field.input.take()));
        match (role, self.kind) {
            (Role::Skip, _) => Answer::Skip,
            (Role::Vault, _) => Answer::UseVault,
            (
                Role::Device
                | Role::Forgotten
                | Role::Renew
                | Role::Stop
                | Role::SaveTicketChoices
                | Role::Refresh
                | Role::Directory
                | Role::Remove
                | Role::Keep
                | Role::AddRule
                | Role::ManageIdentities
                | Role::UseAsDefault
                | Role::RaiseRule
                | Role::RemoveRule
                | Role::EditRule
                | Role::LowerRule
                | Role::Highlights
                | Role::KerberosSetup
                | Role::Certificates
                | Role::TemplateIpa
                | Role::TemplateAd
                | Role::CopyMarker
                | Role::CopyFingerprint
                | Role::Download
                | Role::ReadDirectory
                | Role::FileNow
                | Role::Reapply
                | Role::KeepApart
                | Role::Beside
                | Role::Diagnose
                | Role::Licences
                | Role::Apart
                | Role::Export
                | Role::OpenVault,
                _,
            ) => Answer::Cancel,
            (Role::Accept, Kind::HostKey) => Answer::Accept,
            (Role::Accept, Kind::Secret | Kind::Interactive) if remember => {
                secrets.next().map_or(Answer::Skip, Answer::Remember)
            }
            (Role::Accept, Kind::Secret) => secrets.next().map_or(Answer::Skip, Answer::Secret),
            (Role::Accept, Kind::Interactive) => Answer::Responses(secrets.collect()),
            // The other dialogs ask nothing of a session.
            (Role::Cancel | Role::Accept, _) => Answer::Cancel,
        }
    }
}

/// The account of a destination, with its `@`, and the rest.
fn split_account(destination: &str) -> (&str, &str) {
    destination.split_at(destination.rfind('@').map_or(0, |at| at + 1))
}

fn printable_path(path: &Path) -> String {
    printable(&path.display().to_string())
}
