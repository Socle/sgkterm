// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The forms of the inventory: what they ask, and what they change.

use super::TagOrigin;
use super::{
    Chip, Choice, Dialog, Kept, KeptPassword, Kind, Role, Table, TagInput, Target, tags::distinct,
};
use super::{Inheritance, Page, RowList, Toggle};
use crate::inventory::variables;
use crate::{
    inventory::{folder_place, identity_place, server_place},
    ssh::Secret as SecretString,
    vault::SecretId,
};
use std::collections::BTreeSet;

use crate::{
    browser::BrowserAction,
    discovery::DirectoryKind,
    i18n::{Language, Text},
    import::ImportPlan,
    inventory::DirectorySettings,
    inventory::{
        AlertColour, Catalog, Criterion, Duplicate, Entry, FilingRule, FolderId, Identity,
        IdentityScope, Inventory, JumpError, Known, MethodGroup, NewServer, Organisation,
        OrganisationError, ServerId, ServerSettings, SudoScope, TagRule, check_identity,
    },
    recording::Record,
    settings::TicketDelegation,
    ssh::{Applied, Defaults, ProxySpec, RouteError, Secret, applied, printable},
};

/// What typed for jump hosts or a key file means there is none.
const NONE: &str = "none";

/// The orders of signing in that can be chosen.
const ORDERS: [&[MethodGroup]; 15] = {
    use MethodGroup::{Kerberos as T, Keys as K, Password as P};
    [
        &[T, K, P],
        &[T, P, K],
        &[K, T, P],
        &[K, P, T],
        &[P, T, K],
        &[P, K, T],
        &[T, K],
        &[T, P],
        &[K, T],
        &[K, P],
        &[P, T],
        &[P, K],
        &[T],
        &[K],
        &[P],
    ]
};

const DELEGATIONS: [TicketDelegation; 2] =
    [TicketDelegation::Never, TicketDelegation::TrustedServers];

/// What a server may be marked, in the order offered.
const MARKS: [bool; 2] = [true, false];
/// What a session may record, in the order offered.
const RECORDS: [Record; 3] = [Record::Off, Record::Text, Record::Replay];
const COLOURS: [AlertColour; 7] = [
    AlertColour::Off,
    AlertColour::Red,
    AlertColour::Orange,
    AlertColour::Yellow,
    AlertColour::Green,
    AlertColour::Blue,
    AlertColour::Violet,
];

/// What a field or a choice of a form is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    Name,
    Address,
    User,
    Port,
    Jumps,
    File,
    Folder,
    Methods,
    Delegation,
    ForwardAgent,
    Agent,
    Summary,
    Script,
    EnvName,
    EnvValue,
    Secret,
    Proxy,
    Fill,
    Resume,
    Record,
    DirectoryKind,
    Windows,
    Colour,
    Sensitive,
    Kind,
    Group,
    Pattern,
    Setting,
    HeldServers,
    HeldRules,
    DirectoryServers,
    Existing,
    Identity,
    SingleUse,
    /// What narrows the identities listed.
    Search,
    /// What a password of the vault serves.
    /// Where a password of `sudo` is offered.
    SudoWhere,
}

/// What is said under each setting of a form, of what it inherits.
#[derive(Debug, Clone)]
pub(super) struct Hints {
    texts: Vec<(Key, String)>,
    /// The same, taken apart for a form in pages.
    inherits: Vec<(Key, Inheritance)>,
    /// What is said of a value there is none of.
    nothing: String,
    /// The tags the folder gives.
    tags: Vec<String>,
}

impl Hints {
    fn new(language: Language, inherited: &Applied, catalog: &Catalog) -> Self {
        let hint = |value: &str, origin| language.if_empty(value, origin, catalog);
        let jumps = hint(
            &language.jumps(&inherited.jumps.value),
            inherited.jumps.origin,
        );
        let key_file = hint(
            &language.key_files(inherited.key_file.value.as_deref()),
            inherited.key_file.origin,
        );
        let port = inherited.port.value.to_string();
        let texts = vec![
            (
                Key::User,
                hint(&inherited.user.value, inherited.user.origin),
            ),
            (Key::Port, hint(&port, inherited.port.origin)),
            (Key::Jumps, language.or_none(&jumps)),
            (Key::File, language.or_none(&key_file)),
            (
                Key::Methods,
                hint(
                    &language.methods(&inherited.methods.value),
                    inherited.methods.origin,
                ),
            ),
            (
                Key::Delegation,
                hint(
                    language.delegation(inherited.delegation.value),
                    inherited.delegation.origin,
                ),
            ),
            (
                Key::ForwardAgent,
                hint(
                    language.yes_or_no(inherited.forward_agent.value),
                    inherited.forward_agent.origin,
                ),
            ),
            (
                Key::Agent,
                hint(
                    inherited.agent.value.as_deref().unwrap_or(NONE),
                    inherited.agent.origin,
                ),
            ),
            (
                Key::Colour,
                hint(
                    language.colour(inherited.colour.value),
                    inherited.colour.origin,
                ),
            ),
            (
                Key::Sensitive,
                hint(
                    language.yes_or_no(inherited.sensitive.value),
                    inherited.sensitive.origin,
                ),
            ),
            (
                Key::Summary,
                format!(
                    "{}. {}",
                    hint(
                        language.yes_or_no(inherited.summary.value),
                        inherited.summary.origin,
                    ),
                    language.text(Text::SummaryLogged)
                ),
            ),
        ];
        let inherits = inherits(language, inherited, catalog);
        Self {
            texts,
            inherits,
            nothing: language.key_files(None),
            tags: Vec::new(),
        }
    }
}

/// What each setting left alone is worth.
fn inherits(language: Language, applied: &Applied, catalog: &Catalog) -> Vec<(Key, Inheritance)> {
    let said = |key, value: &str, origin| {
        let inherited = Inheritance {
            value: crate::ssh::printable(value),
            from: language.origin(origin, catalog),
            note: None,
        };
        (key, inherited)
    };
    let none = language
        .or_none("")
        .trim_start_matches(['.', ' '])
        .to_owned();
    let mut jumps = said(
        Key::Jumps,
        &language.jumps(&applied.jumps.value),
        applied.jumps.origin,
    );
    jumps.1.note = Some(none.clone());
    let mut key_file = said(
        Key::File,
        &language.key_files(applied.key_file.value.as_deref()),
        applied.key_file.origin,
    );
    key_file.1.note = Some(none);
    let mut summary = said(
        Key::Summary,
        language.yes_or_no(applied.summary.value),
        applied.summary.origin,
    );
    summary.1.note = Some(language.text(Text::SummaryLogged).to_owned());
    let mut sensitive = said(
        Key::Sensitive,
        language.yes_or_no(applied.sensitive.value),
        applied.sensitive.origin,
    );
    sensitive.1.note = Some(language.text(Text::SensitiveNote).to_owned());
    let none_held = language.key_files(None);
    let script = match applied.script.value.as_slice() {
        [] => none_held.clone(),
        lines => lines.join("\n"),
    };
    let variables = match applied.env.value.as_slice() {
        [] => none_held.clone(),
        held => {
            let written: Vec<String> = held.iter().map(|(n, v)| format!("{n}={v}")).collect();
            written.join("; ")
        }
    };
    vec![
        said(Key::EnvName, &variables, applied.env.origin),
        said(Key::Script, &script, applied.script.origin),
        said(
            Key::Proxy,
            applied.proxy.value.as_deref().unwrap_or(&none_held),
            applied.proxy.origin,
        ),
        said(
            Key::Fill,
            language.yes_or_no(applied.fill_passwords.value),
            applied.fill_passwords.origin,
        ),
        said(
            Key::Resume,
            language.yes_or_no(applied.resume.value),
            applied.resume.origin,
        ),
        said(
            Key::Record,
            language.record(applied.record.value),
            applied.record.origin,
        ),
        said(Key::User, &applied.user.value, applied.user.origin),
        said(
            Key::Port,
            &applied.port.value.to_string(),
            applied.port.origin,
        ),
        jumps,
        key_file,
        said(
            Key::Methods,
            &language.methods(&applied.methods.value),
            applied.methods.origin,
        ),
        said(
            Key::Delegation,
            language.delegation(applied.delegation.value),
            applied.delegation.origin,
        ),
        said(
            Key::ForwardAgent,
            language.yes_or_no(applied.forward_agent.value),
            applied.forward_agent.origin,
        ),
        said(
            Key::Agent,
            applied.agent.value.as_deref().unwrap_or(&none_held),
            applied.agent.origin,
        ),
        said(
            Key::Colour,
            language.colour(applied.colour.value),
            applied.colour.origin,
        ),
        sensitive,
        summary,
    ]
}

/// An identity made from the form of a server not saved yet: it waits there,
/// and is defined for the server once it is saved.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    identity: Identity,
    password: Option<SecretString>,
}

/// What applying a form did beyond what it asked.
#[derive(Debug, Clone, Default)]
pub(super) struct Outcome {
    /// The identities made for a server not saved yet.
    pending: Vec<Pending>,
    /// The passwords of the identities just defined for a new server, by the
    /// number of the identity.
    identity_secrets: Vec<(u64, SecretString)>,
    /// What there is to say of it.
    said: Option<String>,
    /// Where the password typed is to be kept, and for which account.
    keeps: Option<(String, String)>,
    /// The kept passwords to erase.
    erased: Vec<SecretId>,
    /// The rule just changed, with how many waiting servers it filed.
    changed: Option<(u64, usize)>,
    /// The identity just made, with where it is defined.
    identity_added: Option<String>,
    /// The identity just made that the server or the folder it was made from
    /// is to take as its default.
    make_default: Option<String>,
    /// The identities renamed, from the old name to the new one, which a form
    /// open underneath follows.
    renamed: Vec<(String, String)>,
}

/// How a list is drawn anew.
type Redraw = Box<dyn Fn(Language, &Catalog) -> Dialog>;

/// How many identities a menu lists; more are chosen in a window with a
/// search.
pub const MENU_IDENTITIES: usize = 10;

/// What servers may be opened with.
pub(crate) struct OpenAsChoices {
    /// The settings as they are.
    pub usual: String,
    /// The identities all the servers have.
    pub identities: Vec<String>,
    /// The one the first server opens with by default.
    pub default: Option<String>,
}

/// What the list of the identities is seen from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// A server of the inventory.
    Server(ServerId),
    /// A folder, or where a new folder will be.
    Folder(FolderId),
    /// A server not saved yet, with the folder it will be in.
    NewServer(FolderId),
    /// A folder not saved yet, with the folder it will be in.
    NewFolder(FolderId),
}

/// What an identity waits for, when it is made from a form not saved yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waiting {
    /// A server.
    Server,
    /// A folder.
    Folder,
}

impl Seen {
    /// What the form this is seen from makes, if it is not saved yet.
    fn waiting(&self) -> Option<Waiting> {
        match self {
            Self::NewServer(_) => Some(Waiting::Server),
            Self::NewFolder(_) => Some(Waiting::Folder),
            Self::Server(_) | Self::Folder(_) => None,
        }
    }
}

impl Seen {
    /// Where an identity made from there is defined: the server itself, or the
    /// folder, unless it is the top or where servers wait.
    fn scope(&self, catalog: &Catalog) -> Option<IdentityScope> {
        let folder = match self {
            Self::Server(id) => {
                catalog.entry(id)?;
                return Some(IdentityScope::Server(id.clone()));
            }
            Self::Folder(folder) | Self::NewServer(folder) | Self::NewFolder(folder) => *folder,
        };
        (folder != FolderId::ROOT && folder != FolderId::UNSORTED)
            .then_some(IdentityScope::Folder(folder))
    }
}

/// What a form changes.
#[derive(Debug, Clone)]
pub(super) enum Form {
    /// A server, or a new manual one.
    Server {
        id: Option<ServerId>,
        folders: Vec<FolderId>,
    },
    /// A folder, or a new one.
    Folder {
        id: Option<FolderId>,
        folders: Vec<FolderId>,
    },
    Move {
        servers: Vec<ServerId>,
        folders: Vec<FolderId>,
    },
    DeleteServers {
        servers: Vec<u64>,
    },
    DeleteFolder {
        id: FolderId,
    },
    Tags {
        servers: Vec<ServerId>,
        /// The chips the form opened with.
        before: Vec<Chip>,
    },
    SaveView {
        query: String,
    },
    DeleteView {
        id: u64,
    },
    DeleteRules {
        ids: Vec<u64>,
    },
    DeleteTagRules {
        ids: Vec<u64>,
    },
    /// The choice of the identity to open a server with.
    OpenAs {
        /// The servers, as they are designated.
        servers: Vec<String>,
        /// The identities all of them have, of which a search keeps some.
        all: Vec<String>,
        /// The first choice, which no search takes away.
        usual: String,
    },
    /// The list of the identities, each with whether it can be changed here.
    Identities {
        shown: Vec<(Known, bool)>,
    },
    /// An identity, new or `editing` one.
    Identity {
        editing: Option<(IdentityScope, String)>,
        /// Where it can be defined: the whole organisation, then the folders.
        scopes: Vec<IdentityScope>,
        /// Whether the first place is the server or the folder being made,
        /// which is not saved yet: the identity waits for it.
        fresh: Option<Waiting>,
    },
    DeleteIdentities {
        which: Vec<(IdentityScope, String)>,
    },
    /// The list of the rules giving tags.
    TagRules,
    /// A rule giving tags, new or changed.
    TagRule {
        editing: Option<u64>,
        /// The host groups known, in the order of their choice.
        groups: Vec<String>,
        /// Every server: name and groups.
        servers: Vec<(String, Vec<String>)>,
        language: Language,
    },
    /// The list of the filing rules.
    Rules,
    /// A filing rule, new or changed.
    Rule {
        editing: Option<u64>,
        folders: Vec<FolderId>,
        /// The host groups known, in the order of their choice.
        groups: Vec<String>,
        /// The discovered servers: name, groups, and whether it waits to be
        /// filed.
        servers: Vec<(String, Vec<String>, bool)>,
        language: Language,
    },
    /// A duplicate proposed for a merge.
    Merge {
        manual: u64,
        discovered: String,
    },
    Import {
        plan: Box<ImportPlan>,
    },
    /// A password to keep in the vault: what it asks depends on what it serves.
    KeptPassword,
    /// The password of `sudo` kept for an account, and where it is offered.
    KeptSudo,
    /// Servers to file again, each where the rules chosen say.
    Reapply {
        moves: Vec<(ServerId, FolderId)>,
    },
    /// Servers filed elsewhere to be moved where a rule says.
    MoveFiled {
        servers: Vec<ServerId>,
        folder: FolderId,
        /// How many waiting servers saving the rule filed.
        filed: usize,
    },
}

/// The folders that can be chosen: the top, where asked the one to file into,
/// then those of the user by path, leaving out `without` and what it holds.
fn folders(
    language: Language,
    catalog: &Catalog,
    unsorted: bool,
    without: Option<FolderId>,
) -> (Vec<FolderId>, Vec<String>) {
    let inside = |mut folder: FolderId| {
        while let Some(found) = catalog.folder(folder) {
            if Some(folder) == without {
                return true;
            }
            folder = found.parent;
        }
        false
    };
    let mut made: Vec<(String, FolderId)> = catalog
        .folders()
        .filter(|folder| !inside(folder.id))
        .map(|folder| (catalog.path(folder.id), folder.id))
        .collect();
    made.sort_by_cached_key(|(path, _)| path.to_lowercase());
    let mut all = vec![(language.text(Text::TopFolder).to_owned(), FolderId::ROOT)];
    if unsorted {
        let name = language.text(Text::Unsorted).to_owned();
        all.push((name, FolderId::UNSORTED));
    }
    all.extend(made);
    all.into_iter().map(|(name, id)| (id, name)).unzip()
}

/// The first lines of a list: a long one would push the buttons out of sight.
fn shortened(mut lines: Vec<String>) -> Vec<String> {
    const SHOWN: usize = 8;
    if lines.len() > SHOWN {
        let more = lines.len() - SHOWN;
        lines.truncate(SHOWN);
        lines.push(format!("+{more}"));
    }
    lines
}

/// The rank of a value among options, the first standing for none.
fn rank<T: PartialEq>(options: &[T], value: Option<&T>) -> usize {
    value
        .and_then(|value| options.iter().position(|option| option == value))
        .map_or(0, |rank| rank + 1)
}

impl Dialog {
    fn form(title: &str, form: Form) -> Self {
        let mut dialog = Self::new(Kind::Form, title);
        dialog.form = Some(form);
        dialog
    }

    fn asking(mut self, language: Language, label: Text, key: Key, text: &str) -> Self {
        self = self.field(language.text(label).to_owned(), false);
        if let Some(field) = self.fields.last_mut() {
            field.picks_file = matches!(key, Key::File);
            field.key = Some(key);
            field.input.preset(text);
        }
        self
    }

    /// The password to keep for what the form edits, never shown again.
    fn asking_password(mut self, language: Language, hint: Text) -> Self {
        self = self.field(language.text(Text::SharedPasswordLabel).to_owned(), true);
        if let Some(field) = self.fields.last_mut() {
            field.key = Some(Key::Secret);
            field.hint = Some(language.text(hint).to_owned());
        }
        self
    }

    /// Whether a password was typed to be kept, which needs the vault.
    pub fn holds_password(&self) -> bool {
        let field = self.fields.iter().find(|f| f.key == Some(Key::Secret));
        field.is_some_and(|field| !field.input.text().is_empty())
    }

    /// Whether applying the form may take identities away, and what the vault
    /// keeps for them.
    pub fn may_erase_identities(&self) -> bool {
        matches!(
            self.form,
            Some(
                Form::DeleteIdentities { .. }
                    | Form::DeleteFolder { .. }
                    | Form::DeleteServers { .. }
            )
        )
    }

    /// Whether an identity made for the server being saved holds a password,
    /// which the vault must then take.
    pub fn holds_pending_password(&self) -> bool {
        self.pending.iter().any(|held| held.password.is_some())
    }

    /// The passwords of the identities just defined for the server saved, to
    /// keep.
    pub fn identity_passwords_to_keep(&mut self) -> Vec<(SecretId, SecretString)> {
        std::mem::take(&mut self.outcome.identity_secrets)
            .into_iter()
            .map(|(id, password)| {
                let place = identity_place(id);
                (
                    SecretId::Inventory {
                        place,
                        account: String::new(),
                    },
                    password,
                )
            })
            .collect()
    }

    /// The passwords to erase once the form was applied.
    pub fn passwords_to_erase(&mut self) -> Vec<SecretId> {
        std::mem::take(&mut self.outcome.erased)
    }

    /// The password to keep once the form was applied, emptying its field.
    pub fn password_to_keep(&mut self) -> Option<(SecretId, SecretString)> {
        let (place, account) = self.outcome.keeps.take()?;
        let field = self
            .fields
            .iter_mut()
            .find(|f| f.key == Some(Key::Secret))?;
        let password = SecretString::from(field.input.take());
        Some((SecretId::Inventory { place, account }, password))
    }

    /// The account the password typed is for: the one this form sets or
    /// inherits.
    fn secret_account(&self, language: Language) -> Result<String, String> {
        self.account_here().ok_or_else(|| {
            self.refused.set(Some(Page::Access));
            language.text(Text::AccountNameWanted).to_owned()
        })
    }

    pub(super) fn choosing(
        mut self,
        label: &str,
        key: Key,
        options: Vec<String>,
        chosen: usize,
    ) -> Self {
        self.choices.push(Choice {
            inherited: None,
            label: label.to_owned(),
            options,
            chosen,
            several: None,
            hint: None,
            key,
            searchable: false,
        });
        self
    }

    /// Lets the list of the last choice be searched by typing.
    fn searching(mut self) -> Self {
        if let Some(choice) = self.choices.last_mut() {
            choice.searchable = true;
        }
        self
    }

    /// Lets several options of the last choice be taken together.
    fn ticking(mut self, none: &str, ticked: BTreeSet<usize>) -> Self {
        if let Some(choice) = self.choices.last_mut() {
            choice.take_several(none, ticked);
        }
        self
    }

    fn with_choice_hint(mut self, hint: &str) -> Self {
        if let Some(choice) = self.choices.last_mut() {
            choice.hint = Some(hint.to_owned());
        }
        self
    }

    /// The choices saying what kind of directory is read, and how.
    pub(super) fn asking_kind(self, language: Language, settings: &DirectorySettings) -> Self {
        let mut kinds = vec![language.text(Text::RecognisedKind).to_owned()];
        kinds.extend(DirectoryKind::ALL.map(|kind| kind.name().to_owned()));
        let chosen = rank(&DirectoryKind::ALL, settings.kind.as_ref());
        let windows = [false, true];
        self.choosing(
            language.text(Text::KindLabel),
            Key::DirectoryKind,
            kinds,
            chosen,
        )
        .choosing(
            language.text(Text::WindowsLabel),
            Key::Windows,
            windows
                .map(|listed| language.yes_or_no(listed).to_owned())
                .to_vec(),
            usize::from(settings.windows),
        )
    }

    /// The kind chosen, none leaving it to be recognised, and whether Windows
    /// computers are listed.
    pub(super) fn chosen_kind(&self) -> (Option<DirectoryKind>, bool) {
        let kind = self
            .chosen(Key::DirectoryKind)
            .and_then(|rank| rank.checked_sub(1))
            .and_then(|rank| DirectoryKind::ALL.get(rank).copied());
        (kind, self.chosen(Key::Windows) == Some(1))
    }

    /// The fields and choices of the settings.
    fn asking_settings(
        self,
        language: Language,
        own: &ServerSettings,
        catalog: &Catalog,
        folder: FolderId,
        server: Option<&ServerId>,
    ) -> Self {
        let port = own.port.map(|port| port.to_string()).unwrap_or_default();
        let jumps = match &own.jumps {
            None => String::new(),
            Some(jumps) if jumps.is_empty() => NONE.to_owned(),
            Some(jumps) => {
                let written: Vec<String> = jumps.iter().map(|jump| catalog.written(jump)).collect();
                written.join(", ")
            }
        };
        let proxy = match own.proxy.as_deref() {
            None => String::new(),
            Some("") => NONE.to_owned(),
            Some(proxy) => proxy.to_owned(),
        };
        let inherit = language.text(Text::Inherited).to_owned();
        let options = |texts: Vec<String>| {
            let mut options = vec![inherit.clone()];
            options.extend(texts);
            options
        };
        let delegations = DELEGATIONS
            .iter()
            .map(|&delegation| language.delegation(delegation.into()).to_owned())
            .collect();
        let colours = COLOURS
            .iter()
            .map(|&colour| language.colour(Some(colour)).to_owned())
            .collect();
        self.asking_lists(language, own)
            .asking(language, Text::PortLabel, Key::Port, &port)
            .asking(language, Text::JumpHostsLabel, Key::Jumps, &jumps)
            .asking(language, Text::ProxyLabel, Key::Proxy, &proxy)
            .asking(
                language,
                Text::AgentLabel,
                Key::Agent,
                own.agent.as_deref().unwrap_or_default(),
            )
            .choosing(
                language.text(Text::DelegationLabel),
                Key::Delegation,
                options(delegations),
                rank(&DELEGATIONS, own.delegation.as_ref()),
            )
            .choosing(
                language.text(Text::AgentForwardingLabel),
                Key::ForwardAgent,
                options(
                    MARKS
                        .map(|lent| language.yes_or_no(lent).to_owned())
                        .to_vec(),
                ),
                rank(&MARKS, own.forward_agent.as_ref()),
            )
            .choosing(
                language.text(Text::ColourLabel),
                Key::Colour,
                options(colours),
                rank(&COLOURS, own.colour.as_ref()),
            )
            .choosing(
                language.text(Text::SensitiveLabel),
                Key::Sensitive,
                options(
                    MARKS
                        .map(|mark| language.yes_or_no(mark).to_owned())
                        .to_vec(),
                ),
                rank(&MARKS, own.sensitive.as_ref()),
            )
            .choosing(
                language.text(Text::FillLabel),
                Key::Fill,
                options(
                    MARKS
                        .map(|fill| language.yes_or_no(fill).to_owned())
                        .to_vec(),
                ),
                rank(&MARKS, own.fill_passwords.as_ref()),
            )
            .choosing(
                language.text(Text::ResumeLabel),
                Key::Resume,
                options(
                    MARKS
                        .map(|resume| language.yes_or_no(resume).to_owned())
                        .to_vec(),
                ),
                rank(&MARKS, own.resume.as_ref()),
            )
            .choosing(
                language.text(Text::RecordLabel),
                Key::Record,
                options(
                    RECORDS
                        .map(|record| language.record(record).to_owned())
                        .to_vec(),
                ),
                rank(&RECORDS, own.record.as_ref()),
            )
            .choosing(
                language.text(Text::SummaryLabel),
                Key::Summary,
                options(
                    MARKS
                        .map(|asked| language.yes_or_no(asked).to_owned())
                        .to_vec(),
                ),
                rank(&MARKS, own.summary.as_ref()),
            )
            .asking_identities(language, own, catalog, folder, server)
    }

    /// The default identity: among those available from `folder`, which is
    /// where the form edits or where its server will be.
    fn asking_identities(
        self,
        language: Language,
        own: &ServerSettings,
        catalog: &Catalog,
        folder: FolderId,
        server: Option<&ServerId>,
    ) -> Self {
        // A server sees what it defines for itself besides what its folder has.
        let available = match server.and_then(|id| catalog.entry(id)) {
            Some(entry) => catalog.identities_for(entry),
            None => catalog.identities_in(folder),
        };
        let mut names: Vec<String> = available
            .into_iter()
            .map(|known| known.identity.name)
            .collect();
        // What is named but gone stays, so that saving the form does not lose it.
        if let Some(name) = &own.identity
            && !names
                .iter()
                .any(|known| known.to_lowercase() == name.to_lowercase())
        {
            names.push(name.clone());
        }
        names.sort_by_cached_key(|name| name.to_lowercase());
        let mut options = vec![language.text(Text::Inherited).to_owned()];
        options.extend(names.iter().cloned());
        let chosen = own
            .identity
            .as_ref()
            .and_then(|name| {
                names
                    .iter()
                    .position(|known| known.to_lowercase() == name.to_lowercase())
            })
            .map_or(0, |rank| rank + 1);
        self.choosing(
            language.text(Text::DefaultIdentityLabel),
            Key::Identity,
            options,
            chosen,
        )
    }

    /// The default identity a form chose: none where the form has no such
    /// choice.
    fn identity_settings(&self) -> Option<String> {
        self.choices
            .iter()
            .find(|choice| choice.key == Key::Identity)
            .and_then(|choice| choice.chosen.checked_sub(1).map(|rank| (choice, rank)))
            .and_then(|(choice, rank)| choice.options.get(rank + 1).cloned())
    }

    /// The lines of the variables and commands set here, and the boxes that
    /// take none.
    fn asking_lists(mut self, language: Language, own: &ServerSettings) -> Self {
        self.language = Some(language);
        for label in [Text::NoVariables, Text::NoCommands] {
            self.toggles.push(Toggle {
                indent: 0,
                heading: None,
                detail: None,
                hint: None,
                label: language.text(label).to_owned(),
                on: false,
            });
        }
        if let Some(line) = own.env.as_deref() {
            for (name, value) in variables(line).unwrap_or_default() {
                self.push_row(RowList::Variables, &name, &value);
            }
            self.toggles[RowList::Variables.toggle()].on = line.is_empty();
        }
        if let Some(script) = own.script.as_deref() {
            for line in script.split('\n').filter(|line| !line.is_empty()) {
                self.push_row(RowList::Commands, line, "");
            }
            self.toggles[RowList::Commands.toggle()].on = script.is_empty();
        }
        self
    }

    /// Says under each setting what it inherits.
    fn hinted(mut self, hints: &Hints) -> Self {
        self.say(hints);
        self
    }

    fn say(&mut self, hints: &Hints) {
        for (key, inherited) in &hints.inherits {
            let list = match key {
                Key::EnvName => Some(RowList::Variables),
                Key::Script => Some(RowList::Commands),
                _ => None,
            };
            if let Some(list) = list {
                // Nothing is said of what gives nothing.
                let nothing = inherited.value == hints.nothing;
                self.above[list.toggle()] = (!nothing).then(|| inherited.clone());
                continue;
            }
            for field in &mut self.fields {
                if field.key == Some(*key) {
                    field.inherited = Some(inherited.clone());
                }
            }
            for choice in &mut self.choices {
                if choice.key == *key {
                    choice.inherited = Some(inherited.clone());
                }
            }
        }
        for (key, hint) in &hints.texts {
            for field in &mut self.fields {
                if field.key == Some(*key) {
                    field.hint = Some(hint.clone());
                }
            }
            for choice in &mut self.choices {
                if choice.key == *key {
                    choice.hint = Some(hint.clone());
                }
            }
        }
    }

    /// Says what the folder now chosen passes on, in a form choosing one.
    pub(super) fn inherit(&mut self) {
        let chosen = self.chosen(Key::Folder);
        if let Some(hints) = chosen.and_then(|rank| self.inheritance.get(rank)).cloned() {
            self.say(&hints);
            if let Some(tags) = &mut self.tags {
                tags.receive_all(hints.tags);
            }
        }
    }

    pub(super) fn with_field_hint(mut self, hint: String) -> Self {
        if let Some(field) = self.fields.last_mut() {
            field.hint = Some(hint);
        }
        self
    }

    fn saving(self, language: Language) -> Self {
        self.buttons(
            language,
            &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
        )
    }

    /// The form of a server of the inventory, or of a new manual one put in
    /// `folder`; `None` when the server is gone.
    pub(crate) fn server_form(
        language: Language,
        id: Option<&ServerId>,
        folder: FolderId,
        defaults: &Defaults,
    ) -> Option<Self> {
        Self::server_form_from(language, id, None, folder, defaults)
    }

    /// The form of a new manual server, filled with what `source` has, its name
    /// followed by "copy". Nothing is made until the form is saved. The
    /// identities defined for the source alone are not copied, and the form
    /// says so.
    pub(crate) fn server_copy_form(
        language: Language,
        source: &ServerId,
        folder: FolderId,
        defaults: &Defaults,
    ) -> Option<Self> {
        Self::server_form_from(language, None, Some(source), folder, defaults)
    }

    fn server_form_from(
        language: Language,
        id: Option<&ServerId>,
        copy: Option<&ServerId>,
        folder: FolderId,
        defaults: &Defaults,
    ) -> Option<Self> {
        let catalog = &defaults.catalog;
        let mut left_out = Vec::new();
        let mut folder = folder;
        let entry = match (id, copy) {
            (Some(id), _) => catalog.entry(id)?.clone(),
            (None, Some(source)) => {
                let source = catalog.entry(source)?;
                let mut entry = source.clone();
                entry.name = language.copy_of(&entry.name);
                entry.link = None;
                entry.id = ServerId::Manual(0);
                // What belongs to the source alone does not follow.
                left_out = source
                    .identities
                    .iter()
                    .map(|identity| identity.name.clone())
                    .collect();
                if entry
                    .settings
                    .identity
                    .as_ref()
                    .is_some_and(|name| left_out.contains(name))
                {
                    entry.settings.identity = None;
                }
                entry.identities = Vec::new();
                entry.folder = if source.folder == FolderId::UNSORTED {
                    folder
                } else {
                    source.folder
                };
                folder = entry.folder;
                entry
            }
            (None, None) => new_entry(folder),
        };
        let without = Entry {
            settings: ServerSettings::default(),
            ..entry.clone()
        };
        let inherited = applied(&without, defaults);
        let waiting = entry.folder == FolderId::UNSORTED && copy.is_none();
        let (ids, names) = folders(language, catalog, waiting, None);
        let title = match id {
            Some(_) => Text::EditServer,
            None => Text::NewServer,
        };
        let form = Form::Server {
            id: id.cloned(),
            folders: ids.clone(),
        };
        let mut dialog = Self::form(language.text(title), form);
        dialog.kept_place = id.map(server_place);
        if !left_out.is_empty() {
            dialog.notice = Some(language.identities_not_copied(&left_out));
        }
        if let Some(ServerId::Discovered(_)) = id {
            dialog.body.push(crate::ssh::printable(&entry.name));
        } else {
            dialog = dialog.asking(language, Text::NameLabel, Key::Name, &entry.name);
            if let Some(link) = &entry.link {
                dialog.body.push(language.linked_to(link));
            } else {
                dialog = dialog.asking(language, Text::AddressLabel, Key::Address, &entry.address);
            }
        }
        dialog = dialog
            .asking_settings(
                language,
                &entry.settings,
                catalog,
                entry.folder,
                Some(&entry.id),
            )
            .hinted(&Hints::new(language, &inherited, catalog));
        let chips = entry
            .tags
            .iter()
            .map(|tag| Chip {
                name: tag.clone(),
                partial: None,
            })
            .collect();
        let mut tags = tag_input(language, chips, entry.groups.clone(), catalog);
        // A server yet to be made receives what the folder chosen gives.
        let given = match id {
            Some(_) => entry.inherited.clone(),
            None => catalog.passed_tags(folder),
        };
        let passed = Kept {
            origin: TagOrigin::Folder,
            label: language.text(Text::FolderTags).to_owned(),
            tags: given.clone(),
        };
        tags.receive(passed, given);
        tags.ruled(ruled_tags(language, entry.ruled.clone()));
        dialog.tags = Some(tags);
        if id.is_none() {
            let chosen = ids.iter().position(|&id| id == folder).unwrap_or(0);
            // Chosen first: it changes what is inherited.
            dialog = dialog.choosing(language.text(Text::FolderLabel), Key::Folder, names, chosen);
            dialog.choices.rotate_right(1);
            dialog.inheritance = inheritance(language, &ids, defaults);
        }
        Some(
            dialog
                .saving(language)
                .with_identities_button(language)
                .paged(),
        )
    }

    /// The form of what a line of the vault stands for, as the lists of the
    /// inventory open it: an identity, a folder or a server, by the place the
    /// vault keeps its password under. `None` when it is gone, or is none of
    /// these.
    pub fn edit_place(language: Language, place: &str, defaults: &Defaults) -> Option<Self> {
        let catalog = &defaults.catalog;
        let (kind, name) = place.split_once(':')?;
        match kind {
            "identity" => {
                let id: u64 = name.parse().ok()?;
                let known = catalog
                    .all_identities()
                    .into_iter()
                    .find(|known| known.identity.id == id)?;
                Some(Self::identity_form(
                    language,
                    catalog,
                    Some(&known),
                    None,
                    None,
                ))
            }
            "folder" => {
                let folder = FolderId(name.parse().ok()?);
                Self::folder_form(language, Some(folder), FolderId::ROOT, defaults)
            }
            "manual" => {
                let server = ServerId::Manual(name.parse().ok()?);
                Self::server_form(language, Some(&server), FolderId::ROOT, defaults)
            }
            "name" => {
                let server = ServerId::Discovered(name.to_owned());
                Self::server_form(language, Some(&server), FolderId::ROOT, defaults)
            }
            _ => None,
        }
    }

    /// The form of a folder, or of a new one put under `parent`; `None` when the
    /// folder is gone.
    pub(crate) fn folder_form(
        language: Language,
        id: Option<FolderId>,
        parent: FolderId,
        defaults: &Defaults,
    ) -> Option<Self> {
        let catalog = &defaults.catalog;
        let unsorted = id == Some(FolderId::UNSORTED);
        let (name, parent, own) = match id {
            Some(id) if unsorted => {
                let own = catalog.unsorted_settings().clone();
                (String::new(), id, own)
            }
            Some(id) => {
                let folder = catalog.folder(id)?;
                (folder.name.clone(), folder.parent, folder.settings.clone())
            }
            None => (String::new(), parent, ServerSettings::default()),
        };
        let above = if unsorted { FolderId::ROOT } else { parent };
        let inherited = applied(&new_entry(above), defaults);
        let (ids, names) = folders(language, catalog, false, id);
        let title = match id {
            Some(_) => Text::EditFolder,
            None => Text::NewFolder,
        };
        let form = Form::Folder {
            id,
            folders: ids.clone(),
        };
        let mut dialog = Self::form(language.text(title), form);
        dialog.kept_place = id.map(folder_place);
        if unsorted {
            dialog.body.push(language.text(Text::Unsorted).to_owned());
        } else {
            dialog = dialog.asking(language, Text::NameLabel, Key::Name, &name);
        }
        dialog = dialog
            .asking_settings(
                language,
                &own,
                catalog,
                id.filter(|_| !unsorted).unwrap_or(above),
                None,
            )
            .hinted(&Hints::new(language, &inherited, catalog));
        let chips = id
            .map_or_else(Vec::new, |id| catalog.folder_tags(id).to_vec())
            .into_iter()
            .map(|name| Chip {
                name,
                partial: None,
            })
            .collect();
        let mut tags = tag_input(language, chips, Vec::new(), catalog);
        tags.origin = Some(TagOrigin::Folder);
        let given = catalog.passed_tags(above);
        let passed = Kept {
            origin: TagOrigin::Folder,
            label: language.text(Text::FolderTagsAbove).to_owned(),
            tags: given.clone(),
        };
        tags.receive(passed, given);
        dialog.tags = Some(tags);
        if !unsorted {
            let chosen = ids.iter().position(|&id| id == parent).unwrap_or(0);
            dialog = dialog.choosing(
                language.text(Text::ParentFolder),
                Key::Folder,
                names,
                chosen,
            );
            dialog.choices.rotate_right(1);
            dialog.inheritance = inheritance(language, &ids, defaults);
        }
        Some(
            dialog
                .saving(language)
                .with_identities_button(language)
                .paged(),
        )
    }

    /// Asks which folder servers go to.
    pub(crate) fn move_form(
        language: Language,
        servers: Vec<ServerId>,
        catalog: &Catalog,
    ) -> Option<Self> {
        let entries: Vec<&Entry> = servers.iter().filter_map(|id| catalog.entry(id)).collect();
        let first = entries.first()?.folder;
        let discovered = servers
            .iter()
            .all(|id| matches!(id, ServerId::Discovered(_)));
        let (ids, names) = folders(language, catalog, discovered, None);
        let chosen = ids.iter().position(|&id| id == first).unwrap_or(0);
        let listed: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        let form = Form::Move {
            servers,
            folders: ids,
        };
        let mut dialog = Self::form(language.text(Text::MoveButton), form)
            .choosing(language.text(Text::FolderLabel), Key::Folder, names, chosen)
            .buttons(
                language,
                &[
                    (Text::MoveButton, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
        dialog.body.push(language.listed(&listed));
        Some(dialog)
    }

    /// Asks before removing the manual servers among `servers`.
    pub(crate) fn delete_servers_form(
        language: Language,
        servers: &[ServerId],
        catalog: &Catalog,
    ) -> Option<Self> {
        let manual: Vec<u64> = servers
            .iter()
            .filter_map(|id| match id {
                ServerId::Manual(id) => Some(*id),
                ServerId::Discovered(_) => None,
            })
            .collect();
        let listed: Vec<&str> = manual
            .iter()
            .filter_map(|&id| catalog.entry(&ServerId::Manual(id)))
            .map(|entry| entry.name.as_str())
            .collect();
        if listed.is_empty() {
            return None;
        }
        let kept = servers.len() - manual.len();
        let body = language.delete_servers(&listed, kept);
        let form = Form::DeleteServers { servers: manual };
        Some(
            Self::form(language.text(Text::DeleteButton), form)
                .saying(body)
                .confirming(language),
        )
    }

    /// Asks before removing a folder.
    pub(crate) fn delete_folder_form(
        language: Language,
        id: FolderId,
        catalog: &Catalog,
    ) -> Option<Self> {
        let parent = catalog.folder(id)?.parent;
        let into = match catalog.path(parent) {
            path if path.is_empty() => language.text(Text::TopFolder).to_owned(),
            path => path,
        };
        let held: Vec<&Entry> = catalog
            .entries()
            .iter()
            .filter(|entry| entry.folder == id)
            .collect();
        let manual = held
            .iter()
            .filter(|entry| matches!(entry.id, ServerId::Manual(_)))
            .count();
        let rules: Vec<String> = catalog
            .rules()
            .iter()
            .filter(|rule| rule.folder == id)
            .map(|rule| rule.criterion.text().into_owned())
            .collect();
        let subfolders = catalog.folders().any(|folder| folder.parent == id);
        let mut dialog = Self::form(language.text(Text::DeleteFolder), Form::DeleteFolder { id });
        dialog
            .body
            .push(language.delete_folder(&catalog.path(id), subfolders.then_some(into.as_str())));
        let unsorted = language.move_to(language.text(Text::Unsorted));
        if manual > 0 {
            dialog = dialog.choosing(
                &language.held_servers(manual),
                Key::HeldServers,
                vec![unsorted, language.text(Text::DeleteButton).to_owned()],
                0,
            );
        }
        if held.len() > manual {
            dialog
                .body
                .push(language.discovered_wait(held.len() - manual));
        }
        if !rules.is_empty() {
            let listed = shortened(rules.clone()).join(", ");
            // Filing at the top would file nothing.
            if parent == FolderId::ROOT {
                dialog.body.push(language.rules_removed(&listed));
            } else {
                dialog = dialog.choosing(
                    &language.held_rules(&listed),
                    Key::HeldRules,
                    vec![
                        language.move_to(&into),
                        language.text(Text::DeleteButton).to_owned(),
                    ],
                    0,
                );
            }
        }
        Some(dialog.confirming(language))
    }

    /// The tags of servers, to put on and take off.
    pub(crate) fn tags_form(
        language: Language,
        servers: Vec<ServerId>,
        catalog: &Catalog,
    ) -> Option<Self> {
        let entries: Vec<&Entry> = servers.iter().filter_map(|id| catalog.entry(id)).collect();
        if entries.is_empty() {
            return None;
        }
        let carried = distinct(entries.iter().flat_map(|entry| &entry.tags));
        let chips: Vec<Chip> = carried
            .into_iter()
            .map(|name| {
                let lowered = name.to_lowercase();
                let held = entries
                    .iter()
                    .filter(|entry| entry.tags.iter().any(|tag| tag.to_lowercase() == lowered))
                    .count();
                Chip {
                    name,
                    partial: (held < entries.len()).then_some((held, entries.len())),
                }
            })
            .collect();
        let groups = distinct(entries.iter().flat_map(|entry| &entry.groups));
        let listed: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        let said = language.listed(&listed);
        let mut tags = tag_input(language, chips.clone(), groups, catalog);
        let passed = distinct(entries.iter().flat_map(|entry| &entry.inherited));
        let given = passed
            .iter()
            .filter(|tag| {
                let lowered = tag.to_lowercase();
                let has = |entry: &&Entry| {
                    entry
                        .inherited
                        .iter()
                        .any(|held| held.to_lowercase() == lowered)
                };
                entries.iter().all(has)
            })
            .cloned()
            .collect();
        let passed = Kept {
            origin: TagOrigin::Folder,
            label: language.text(Text::FolderTags).to_owned(),
            tags: passed,
        };
        tags.receive(passed, given);
        let ruled = distinct(entries.iter().flat_map(|entry| &entry.ruled));
        tags.ruled(ruled_tags(language, ruled));
        let form = Form::Tags {
            servers,
            before: chips,
        };
        let mut dialog = Self::form(language.text(Text::TagsButton), form);
        dialog.tags = Some(tags);
        dialog.body.push(said);
        Some(dialog.saving(language))
    }

    /// Asks the name to keep a search under.
    pub(crate) fn save_view_form(language: Language, query: String) -> Self {
        let body = crate::ssh::printable(&query);
        let form = Form::SaveView { query };
        let mut dialog = Self::form(language.text(Text::SaveView), form)
            .asking(language, Text::NameLabel, Key::Name, "")
            .saving(language);
        dialog.body.push(body);
        dialog
    }

    /// Asks before removing a view.
    pub(crate) fn delete_view_form(language: Language, id: u64, catalog: &Catalog) -> Option<Self> {
        let view = catalog.views().iter().find(|view| view.id == id)?;
        let body = language.delete_view(&view.name);
        let form = Form::DeleteView { id };
        Some(
            Self::form(language.text(Text::DeleteView), form)
                .saying(body)
                .confirming(language),
        )
    }

    /// The filing rules, to be selected, changed, ordered and applied.
    pub(crate) fn rules_form(language: Language, catalog: &Catalog) -> Self {
        let mut dialog = Self::form(language.text(Text::RulesButton), Form::Rules);
        dialog
            .body
            .push(language.text(Text::RulesExplanation).to_owned());
        let rules = catalog.rules();
        if rules.is_empty() {
            let missing = if catalog.folders().next().is_none() {
                Text::RuleNeedsFolder
            } else {
                Text::NoRulesYet
            };
            dialog.body.push(language.text(missing).to_owned());
            dialog.set_buttons(
                language,
                &[(Text::AddRule, Role::AddRule), (Text::Close, Role::Cancel)],
            );
            // There is nothing to file into.
            if catalog.folders().next().is_none() {
                dialog.buttons[0].disabled = true;
                dialog.focus(Target::Button(1));
            }
            return dialog;
        }
        let headings = [
            Text::ColumnRank,
            Text::ColumnMatch,
            Text::ColumnValue,
            Text::FolderLabel,
            Text::ColumnServers,
        ]
        .map(|heading| language.text(heading).to_owned())
        .to_vec();
        let servers = discovered(catalog);
        let rows = rules
            .iter()
            .enumerate()
            .map(|(rank, rule)| {
                let kind = kind_of(&rule.criterion);
                let count = servers
                    .iter()
                    .filter(|(name, groups, _)| rule.criterion.fits(name, groups))
                    .count();
                let cells = vec![
                    (rank + 1).to_string(),
                    language.text(kind).to_owned(),
                    crate::ssh::printable(&rule.criterion.text()),
                    crate::ssh::printable(&catalog.path(rule.folder)),
                    count.to_string(),
                ];
                (rule.id, cells)
            })
            .collect();
        let mut table = Table::new(language, headings, rows);
        table.fileable = discovered(catalog).iter().any(|(name, groups, waiting)| {
            let fits = |rule: &FilingRule| rule.criterion.fits(name, groups);
            *waiting && catalog.rules().iter().any(fits)
        });
        dialog.table = Some(table);
        dialog.offer_rows();
        dialog
    }

    /// What servers may be opened with: the settings as they are, then the
    /// identities all of them have, the same one for each (a name that is
    /// another identity for one of them is no choice).
    pub(crate) fn open_as_choices(
        language: Language,
        entries: &[&Entry],
        defaults: &Defaults,
    ) -> Option<OpenAsChoices> {
        let catalog = &defaults.catalog;
        let first = entries.first()?;
        let mut offered = catalog.identities_for(first);
        for entry in &entries[1..] {
            let held = catalog.identities_for(entry);
            offered.retain(|known| held.contains(known));
        }
        // The settings as they are come first: what the server does without an
        // identity, with the account it would sign in as when one server is
        // chosen.
        let mut usual = language.text(Text::UsualSettings).to_owned();
        if let [only] = entries {
            let user =
                crate::ssh::destination_as(&catalog.designation(only), "", "", Some(""), defaults)
                    .ok()
                    .and_then(|opening| opening.route.last().map(|hop| hop.user.clone()));
            if let Some(user) = user {
                usual = format!("{usual} ({})", crate::ssh::printable(&user));
            }
        }
        // The default identity is what the server would open with.
        let used = catalog
            .effective_as(first, None)
            .ok()
            .and_then(|applied| applied.identity)
            .map(|known| known.identity.name);
        Some(OpenAsChoices {
            usual,
            identities: offered
                .into_iter()
                .map(|known| known.identity.name)
                .collect(),
            default: used,
        })
    }

    /// The choice of the identity a server is opened with; `None` when there is
    /// none to choose from.
    pub(crate) fn open_as_form(
        language: Language,
        entries: &[&Entry],
        defaults: &Defaults,
    ) -> Option<Self> {
        let catalog = &defaults.catalog;
        let first = entries.first()?;
        let choices = Self::open_as_choices(language, entries, defaults)?;
        // With none to choose from, the way to make one is what opens.
        if choices.identities.is_empty() {
            if entries.len() > 1 {
                return None;
            }
            let place = Some(IdentityScope::Server(first.id.clone()));
            return Some(Self::identity_form(language, catalog, None, place, None));
        }
        let mut offered = vec![choices.usual.clone()];
        offered.extend(choices.identities.iter().cloned());
        // The default identity is chosen at first, so that Return does what a
        // double click does.
        let chosen = choices
            .default
            .and_then(|name| offered.iter().skip(1).position(|offered| *offered == name))
            .map_or(0, |rank| rank + 1);
        let servers: Vec<String> = entries
            .iter()
            .map(|entry| catalog.designation(entry))
            .collect();
        let many = choices.identities.len() > MENU_IDENTITIES;
        let form = Form::OpenAs {
            servers: servers.clone(),
            all: choices.identities,
            usual: choices.usual,
        };
        let mut dialog = Self::form(language.text(Text::OpenAsButton), form);
        // A long list is narrowed by what is typed.
        if many {
            dialog = dialog.asking(language, Text::ServerSearch, Key::Search, "");
        }
        let mut dialog = dialog.choosing(
            language.text(Text::IdentityLabel),
            Key::Identity,
            offered,
            chosen,
        );
        dialog.body.extend(shortened(
            servers.iter().map(|s| crate::ssh::printable(s)).collect(),
        ));
        dialog.set_buttons(
            language,
            &[(Text::Connect, Role::Accept), (Text::Cancel, Role::Cancel)],
        );
        dialog.refresh();
        Some(dialog)
    }

    /// Narrows the identities of the form that opens a server to what the
    /// search says, keeping the one chosen if it is still there.
    pub(super) fn narrow_identities(&mut self) {
        let Some(Form::OpenAs { all, usual, .. }) = &self.form else {
            return;
        };
        let wanted = self
            .typed(Key::Search)
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let mut options = vec![usual.clone()];
        options.extend(
            all.iter()
                .filter(|name| name.to_lowercase().contains(&wanted))
                .cloned(),
        );
        let current = self
            .choices
            .iter()
            .find(|choice| choice.key == Key::Identity)
            .map(|choice| choice.chosen_text().to_lowercase());
        let kept =
            current.and_then(|current| options.iter().position(|o| o.to_lowercase() == current));
        // What is searched for chooses the first that answers, unless the one
        // chosen is among them.
        let chosen = match kept {
            Some(at) if at > 0 || wanted.is_empty() => at,
            _ => usize::from(!wanted.is_empty() && options.len() > 1),
        };
        for choice in self.choices.iter_mut().filter(|c| c.key == Key::Identity) {
            choice.renew(options.clone(), chosen);
        }
    }

    /// The identity a form just made or changed.
    pub fn identity_added(&self) -> Option<&str> {
        self.outcome.identity_added.as_deref()
    }

    /// The servers and the identity an [`Form::OpenAs`] form chose.
    pub fn opening_as(&self) -> Option<(Vec<String>, String)> {
        let Some(Form::OpenAs { servers, .. }) = &self.form else {
            return None;
        };
        let choice = self
            .choices
            .iter()
            .find(|choice| choice.key == Key::Identity)?;
        // The first is the settings as they are: no identity, whatever the
        // default.
        let name = match choice.chosen {
            0 => String::new(),
            at => choice.options.get(at)?.clone(),
        };
        Some((servers.clone(), name))
    }

    /// The identities, to be selected and changed. Each row stands for the
    /// identity of that rank in [`Catalog::all_identities`], counted from one.
    pub(crate) fn identities_form(language: Language, catalog: &Catalog) -> Self {
        Self::identities_seen_form(language, catalog, None, &[])
    }

    /// The identities as seen from a server or a folder: what is available
    /// there, what the folder defines first, and only that can be changed.
    pub(crate) fn identities_seen_form(
        language: Language,
        catalog: &Catalog,
        seen: Option<Seen>,
        pending: &[Pending],
    ) -> Self {
        let shown: Vec<(Known, bool)> = match &seen {
            None => catalog
                .all_identities()
                .into_iter()
                .map(|known| (known, true))
                .collect(),
            Some(Seen::Server(id)) => catalog.entry(id).map_or_else(Vec::new, |entry| {
                // What the server defines itself is changed from here.
                catalog
                    .identities_for(entry)
                    .into_iter()
                    .map(|known| {
                        let own = known.scope == IdentityScope::Server(id.clone());
                        (known, own)
                    })
                    .collect()
            }),
            Some(Seen::Folder(folder) | Seen::NewServer(folder) | Seen::NewFolder(folder)) => {
                catalog
                    .identities_in(*folder)
                    .into_iter()
                    .map(|known| {
                        let own = known.scope == IdentityScope::Folder(*folder);
                        (known, own)
                    })
                    .collect()
            }
        };
        let mut dialog = Self::form(
            language.text(Text::IdentitiesButton),
            Form::Identities {
                shown: shown.clone(),
            },
        );
        dialog.identities_seen = seen.clone();
        dialog.pending = pending.to_vec();
        dialog
            .body
            .push(language.text(Text::IdentitiesExplanation).to_owned());
        if seen.is_some() {
            dialog
                .body
                .push(language.text(Text::IdentitiesSeenHint).to_owned());
        }
        let known: Vec<Known> = shown.into_iter().map(|(known, _)| known).collect();
        if known.is_empty() && pending.is_empty() {
            dialog
                .body
                .push(language.text(Text::NoIdentitiesYet).to_owned());
            dialog.set_buttons(
                language,
                &[
                    (Text::AddIdentity, Role::AddRule),
                    (Text::Close, Role::Cancel),
                ],
            );
            return dialog;
        }
        let headings = [
            Text::NameLabel,
            Text::AccountLabel,
            Text::DefinedForLabel,
            Text::SingleUseLabel,
        ]
        .map(|heading| language.text(heading).to_owned())
        .to_vec();
        // Those made for the server not saved yet come last, and are not
        // changed from here.
        let waiting = match seen.as_ref().and_then(Seen::waiting) {
            Some(Waiting::Folder) => language.text(Text::NewFolderScope),
            _ => language.text(Text::NewServerScope),
        }
        .to_owned();
        let rows = known
            .iter()
            .map(|known| {
                let place = match &known.scope {
                    IdentityScope::Global => language.text(Text::WholeOrganisation).to_owned(),
                    IdentityScope::Folder(folder) => crate::ssh::printable(&catalog.path(*folder)),
                    IdentityScope::Server(id) => server_scope(language, catalog, id),
                };
                (&known.identity, place)
            })
            .chain(pending.iter().map(|held| (&held.identity, waiting.clone())))
            .zip(1u64..)
            .map(|((identity, place), id)| {
                let single = if identity.single_use {
                    language.yes_or_no(true).to_owned()
                } else {
                    String::new()
                };
                let cells = vec![
                    crate::ssh::printable(&identity.name),
                    crate::ssh::printable(identity.user.as_deref().unwrap_or_default()),
                    place,
                    single,
                ];
                (id, cells)
            })
            .collect();
        dialog.table = Some(Table::new(language, headings, rows));
        dialog.offer_rows();
        dialog
    }

    /// An identity, new or `editing` one.
    pub(crate) fn identity_form(
        language: Language,
        catalog: &Catalog,
        editing: Option<&Known>,
        suggested: Option<IdentityScope>,
        fresh: Option<Waiting>,
    ) -> Self {
        Self::identity_form_in(language, catalog, editing, suggested, fresh, false)
    }

    /// A new identity that belongs to a folder or to a server, as the vault
    /// makes one: never to the whole organisation. `None` when there is neither
    /// a folder nor a server yet.
    pub fn add_linked_identity(language: Language, catalog: &Catalog) -> Option<Self> {
        let any = catalog.folders().next().is_some() || !catalog.entries().is_empty();
        any.then(|| Self::identity_form_in(language, catalog, None, None, None, true))
    }

    fn identity_form_in(
        language: Language,
        catalog: &Catalog,
        editing: Option<&Known>,
        suggested: Option<IdentityScope>,
        fresh: Option<Waiting>,
        linked: bool,
    ) -> Self {
        let fresh = fresh.filter(|_| editing.is_none());
        let (mut ids, mut names) = folders(language, catalog, false, None);
        // The top is the whole organisation, which comes first and by itself.
        ids.remove(0);
        names.remove(0);
        let (mut scopes, mut places) = if linked {
            (Vec::new(), Vec::new())
        } else {
            (
                vec![IdentityScope::Global],
                vec![language.text(Text::WholeOrganisation).to_owned()],
            )
        };
        scopes.extend(ids.into_iter().map(IdentityScope::Folder));
        places.extend(names);
        if linked {
            let mut servers: Vec<(String, ServerId)> = catalog
                .entries()
                .iter()
                .map(|entry| (server_scope(language, catalog, &entry.id), entry.id.clone()))
                .collect();
            servers.sort_by_key(|(name, _)| name.to_lowercase());
            for (name, id) in servers {
                scopes.push(IdentityScope::Server(id));
                places.push(name);
            }
        }
        // A server may keep one for itself alone: the first choice, then.
        let wanted = editing.map(|known| known.scope.clone()).or(suggested);
        if let Some(IdentityScope::Server(id)) = &wanted {
            scopes.insert(0, IdentityScope::Server(id.clone()));
            places.insert(0, server_scope(language, catalog, id));
        }
        let mut scope = wanted
            .and_then(|wanted| scopes.iter().position(|held| *held == wanted))
            .unwrap_or(0);
        // The server being made comes first, and is where it goes by default:
        // the form says so, instead of the folder taking it unseen.
        if let Some(waiting) = fresh {
            let text = match waiting {
                Waiting::Server => Text::NewServerScope,
                Waiting::Folder => Text::NewFolderScope,
            };
            places.insert(0, language.text(text).to_owned());
            scope = 0;
        }
        let own = editing.map(|known| &known.identity);
        let inherit = language.text(Text::Inherited).to_owned();
        let options = |texts: Vec<String>| {
            let mut options = vec![inherit.clone()];
            options.extend(texts);
            options
        };
        let orders = ORDERS.iter().map(|order| language.order(order)).collect();
        let colours = COLOURS
            .iter()
            .map(|&colour| language.colour(Some(colour)).to_owned())
            .collect();
        let key_file = match own.and_then(|own| own.key_file.as_deref()) {
            None => String::new(),
            Some("") => NONE.to_owned(),
            Some(file) => file.to_owned(),
        };
        let form = Form::Identity {
            editing: editing.map(|known| (known.scope.clone(), known.identity.name.clone())),
            scopes,
            fresh,
        };
        let title = match editing {
            Some(_) => Text::EditIdentity,
            None => Text::AddIdentity,
        };
        let name = own.map_or("", |own| own.name.as_str());
        let held_in = places.get(scope).cloned().unwrap_or_default();
        let user = own.and_then(|own| own.user.as_deref()).unwrap_or_default();
        let dialog = Self::form(language.text(title), form)
            .asking(language, Text::NameLabel, Key::Name, name)
            .asking(language, Text::AccountLabel, Key::User, user)
            .asking(language, Text::KeyFileLabel, Key::File, &key_file)
            .asking_password(language, Text::IdentityPasswordHint)
            .choosing(
                language.text(Text::SignInOrder),
                Key::Methods,
                options(orders),
                rank(
                    &ORDERS.map(<[MethodGroup]>::to_vec),
                    own.and_then(|own| own.methods.as_ref()),
                ),
            )
            .choosing(
                language.text(Text::ColourLabel),
                Key::Colour,
                options(colours),
                rank(&COLOURS, own.and_then(|own| own.colour.as_ref())),
            )
            .choosing(
                language.text(Text::SingleUseLabel),
                Key::SingleUse,
                [false, true]
                    .map(|single| language.yes_or_no(single).to_owned())
                    .to_vec(),
                usize::from(own.is_some_and(|own| own.single_use)),
            )
            .with_choice_hint(language.text(Text::SingleUseHint));
        // An identity belongs to the place it was made for: it is chosen once.
        let mut dialog = match editing {
            None => dialog
                .choosing(
                    language.text(Text::DefinedForLabel),
                    Key::Folder,
                    places,
                    scope,
                )
                .searching(),
            Some(_) => {
                let mut dialog = dialog;
                dialog.body.push(format!(
                    "{} : {held_in}",
                    language.text(Text::DefinedForLabel)
                ));
                dialog
            }
        };
        dialog = dialog.saving(language);
        dialog
            .body
            .push(language.text(Text::IdentitySudoHint).to_owned());
        dialog.kept_place = editing.map(|known| identity_place(known.identity.id));
        dialog.refresh();
        dialog
    }

    /// The rules giving tags, to be selected and changed.
    pub(crate) fn tag_rules_form(language: Language, catalog: &Catalog) -> Self {
        let mut dialog = Self::form(language.text(Text::TagRulesButton), Form::TagRules);
        dialog
            .body
            .push(language.text(Text::TagRulesExplanation).to_owned());
        let rules = catalog.tag_rules();
        if rules.is_empty() {
            dialog.body.push(language.text(Text::NoRulesYet).to_owned());
            dialog.set_buttons(
                language,
                &[(Text::AddRule, Role::AddRule), (Text::Close, Role::Cancel)],
            );
            return dialog;
        }
        let headings = [
            Text::ColumnMatch,
            Text::ColumnValue,
            Text::TagsLabel,
            Text::ColumnServers,
        ]
        .map(|heading| language.text(heading).to_owned())
        .to_vec();
        let rows = rules
            .iter()
            .map(|rule| {
                let count = catalog
                    .entries()
                    .iter()
                    .filter(|entry| rule.criterion.fits(&entry.name, &entry.groups))
                    .count();
                let cells = vec![
                    language.text(kind_of(&rule.criterion)).to_owned(),
                    crate::ssh::printable(&rule.criterion.text()),
                    crate::ssh::printable(&rule.tags.join(", ")),
                    count.to_string(),
                ];
                (rule.id, cells)
            })
            .collect();
        dialog.table = Some(Table::new(language, headings, rows));
        dialog.offer_rows();
        dialog
    }

    /// A rule giving tags, new or `editing` one.
    pub(crate) fn tag_rule_form(
        language: Language,
        catalog: &Catalog,
        editing: Option<&TagRule>,
    ) -> Self {
        let servers: Vec<(String, Vec<String>)> = catalog
            .entries()
            .iter()
            .map(|entry| (entry.name.clone(), entry.groups.clone()))
            .collect();
        let criterion = editing.map(|rule| &rule.criterion);
        let title = match editing {
            Some(_) => Text::EditRule,
            None => Text::AddRule,
        };
        let chips = editing
            .iter()
            .flat_map(|rule| &rule.tags)
            .map(|tag| Chip {
                name: tag.clone(),
                partial: None,
            })
            .collect();
        let (groups, counted, ticked) = grouped(catalog, criterion);
        let form = Form::TagRule {
            editing: editing.map(|rule| rule.id),
            groups: groups.clone(),
            servers,
            language,
        };
        let mut dialog = Self::form(language.text(title), form).matching_by(
            language,
            Text::TagRuleKind,
            Text::TagGroupsHint,
            criterion,
            (groups, counted, ticked),
        );
        let mut tags = tag_input(language, chips, Vec::new(), catalog);
        tags.origin = Some(TagOrigin::Rule);
        dialog.tags = Some(tags);
        dialog = dialog.saving(language);
        dialog
            .body
            .push(language.text(Text::TagRulesExplanation).to_owned());
        dialog.refresh();
        dialog
    }

    /// Asks what a rule looks for: a pattern of names, or host groups.
    fn matching_by(
        self,
        language: Language,
        kind_label: Text,
        hint: Text,
        editing: Option<&Criterion>,
        (groups, counted, ticked): (Vec<String>, Vec<String>, BTreeSet<usize>),
    ) -> Self {
        // Without a known group, only names can be matched.
        let mut kinds = vec![language.text(Text::NamePattern).to_owned()];
        if !groups.is_empty() {
            kinds.insert(0, language.text(Text::HostGroup).to_owned());
        }
        let (mut kind, mut pattern) = (0, "");
        if let Some(Criterion::Name(name)) = editing {
            kind = kinds.len() - 1;
            pattern = name;
        }
        self.asking(language, Text::PatternLabel, Key::Pattern, pattern)
            .with_field_hint(language.text(Text::PatternHint).to_owned())
            .choosing(language.text(kind_label), Key::Kind, kinds, kind)
            .choosing(language.text(Text::GroupsLabel), Key::Group, counted, 0)
            .ticking(language.text(Text::NoGroupChosen), ticked)
            .with_choice_hint(language.text(hint))
    }

    /// Offers the buttons that can act on the selected rules. The keyboard
    /// stays on its button.
    pub(super) fn offer_rows(&mut self) {
        let Some(table) = &self.table else {
            return;
        };
        let (language, selected) = (table.language, table.acted_on().len());
        let focused = match self.target() {
            Target::Button(rank) => self.buttons.get(rank).map(|button| button.role),
            _ => None,
        };
        let adding = if matches!(self.form, Some(Form::Identities { .. })) {
            Text::AddIdentity
        } else {
            Text::AddRule
        };
        let mut buttons = vec![(adding, Role::AddRule)];
        // Seen from a server or a folder, the identity selected may be taken as
        // its default, which is what the list is mostly opened for: first.
        if selected == 1 && self.default_candidate().is_some() {
            buttons.insert(0, (Text::UseAsDefault, Role::UseAsDefault));
        }
        // What is only seen from here is changed where it is defined.
        let changeable = match &self.form {
            Some(Form::Identities { shown }) => table.acted_on().iter().all(|rank| {
                usize::try_from(rank.saturating_sub(1))
                    .ok()
                    .and_then(|at| shown.get(at))
                    .is_some_and(|(_, own)| *own)
            }),
            _ => true,
        };
        if selected == 1 && changeable {
            buttons.push((Text::EditButton, Role::EditRule));
        }
        if selected > 0 && changeable {
            buttons.push((Text::DeleteButton, Role::RemoveRule));
            // Every rule giving tags applies: their order says nothing.
            if matches!(self.form, Some(Form::Rules)) {
                buttons.extend([
                    (Text::RaiseRule, Role::RaiseRule),
                    (Text::LowerRule, Role::LowerRule),
                ]);
            }
        }
        if table.fileable {
            buttons.push((Text::FileNow, Role::FileNow));
        }
        if matches!(self.form, Some(Form::Rules)) && !table.is_empty() {
            buttons.push((Text::ReapplyRules, Role::Reapply));
        }
        buttons.push((Text::Close, Role::Cancel));
        self.set_buttons(language, &buttons);
        if let Some(focused) = focused {
            let kept = self.buttons.iter().position(|b| b.role == focused);
            self.focus(kept.map_or(Target::Table, Target::Button));
        }
    }

    /// The name of the identity selected, when the list was opened from a server
    /// or a folder and it may be their default.
    fn default_candidate(&self) -> Option<String> {
        let Some(Form::Identities { shown }) = &self.form else {
            return None;
        };
        self.identities_seen.as_ref()?;
        let table = self.table.as_ref()?;
        let acted = table.acted_on();
        let [rank] = acted.as_slice() else {
            return None;
        };
        let at = usize::try_from(rank.checked_sub(1)?).ok()?;
        let identity = match shown.get(at) {
            Some((known, _)) => &known.identity,
            None => &self.pending.get(at.checked_sub(shown.len())?)?.identity,
        };
        (!identity.single_use).then(|| identity.name.trim().to_owned())
    }

    /// Takes the identity selected as the default one of what the list was opened
    /// from: the form underneath chooses it when this one is closed.
    pub fn choose_default(&mut self) {
        self.outcome.make_default = self.default_candidate();
    }

    /// Draws the list of rules anew, keeping what is selected.
    pub fn refresh_rules(&mut self, language: Language, catalog: &Catalog) {
        let seen = self.identities_seen.clone();
        let pending = self.pending.clone();
        let draw: Redraw = match self.form {
            Some(Form::Rules) => Box::new(Self::rules_form),
            Some(Form::TagRules) => Box::new(Self::tag_rules_form),
            Some(Form::Identities { .. }) => Box::new(move |language, catalog| {
                Self::identities_seen_form(language, catalog, seen.clone(), &pending)
            }),
            _ => return,
        };
        let focused = match self.target() {
            Target::Button(rank) => self.buttons.get(rank).map(|button| button.role),
            _ => None,
        };
        let previous = self.table.take();
        *self = draw(language, catalog);
        if let (Some(table), Some(previous)) = (&mut self.table, &previous) {
            table.keep(previous);
            self.offer_rows();
        }
        let kept = focused.and_then(|role| self.buttons.iter().position(|b| b.role == role));
        if let Some(rank) = kept {
            self.focus(Target::Button(rank));
        }
    }

    /// Draws the list of rules anew once a dialog opened over it is closed, and
    /// says what that one did.
    pub fn resume(&mut self, closed: &Self, language: Language, catalog: &Catalog) {
        if matches!(self.form, Some(Form::Server { .. } | Form::Folder { .. })) {
            // What the list of the identities held for the server not saved
            // yet is what it has made.
            if matches!(closed.form, Some(Form::Identities { .. })) {
                self.pending.clone_from(&closed.pending);
            }
            self.renew_identities(
                language,
                catalog,
                &closed.outcome.renamed,
                closed.outcome.make_default.as_deref(),
            );
            return;
        }
        if matches!(
            self.form,
            Some(Form::Rules | Form::TagRules | Form::Identities { .. })
        ) {
            // What was renamed is passed on to the form underneath, through the
            // list being drawn anew.
            let mut renamed = std::mem::take(&mut self.outcome.renamed);
            renamed.extend(closed.outcome.renamed.iter().cloned());
            self.pending.extend(closed.outcome.pending.iter().cloned());
            self.refresh_rules(language, catalog);
            // The identity just made or changed is the one selected.
            if let Some(name) = closed.outcome.identity_added.as_deref() {
                let name = crate::ssh::printable(name.trim()).to_lowercase();
                let at = self.table_rows().iter().position(|row| {
                    row.cells
                        .first()
                        .is_some_and(|cell| cell.to_lowercase() == name)
                });
                if let Some(at) = at {
                    self.click_row(at);
                }
            }
            self.outcome.renamed = renamed;
            self.preview.clone_from(&closed.outcome.said);
        }
    }

    /// Draws the identities anew once the window of the identities is closed:
    /// those that were made or deleted there, the one chosen kept if it is still
    /// there.
    fn renew_identities(
        &mut self,
        language: Language,
        catalog: &Catalog,
        renamed: &[(String, String)],
        make_default: Option<&str>,
    ) {
        let available = match self.identities_seen_from() {
            Some(Seen::Server(id)) => catalog
                .entry(&id)
                .map_or_else(Vec::new, |entry| catalog.identities_for(entry)),
            Some(Seen::Folder(folder) | Seen::NewServer(folder) | Seen::NewFolder(folder)) => {
                catalog.identities_in(folder)
            }
            None => catalog.identities_in(FolderId::ROOT),
        };
        let mut names: Vec<String> = available
            .into_iter()
            .map(|known| known.identity.name)
            // The server not saved yet has those it made, hiding the same names.
            .chain(self.pending.iter().map(|held| held.identity.name.clone()))
            .collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names.dedup_by_key(|name| name.to_lowercase());
        names.sort_by_cached_key(|name| name.to_lowercase());
        let mut options = vec![language.text(Text::Inherited).to_owned()];
        options.extend(names.iter().cloned());
        let current = self
            .choices
            .iter()
            .find(|choice| choice.key == Key::Identity)
            .map(|choice| choice.chosen_text().to_lowercase());
        // The one just made, for the form to take as its default, is the one chosen.
        let current = make_default.map(str::to_lowercase).or(current);
        // The one chosen follows its new name.
        let current = current.map(|mut current| {
            for (old, new) in renamed {
                if old.trim().to_lowercase() == current {
                    current = new.to_lowercase();
                }
            }
            current
        });
        let chosen = current
            .and_then(|current| names.iter().position(|name| name.to_lowercase() == current))
            .map_or(0, |rank| rank + 1);
        for choice in self.choices.iter_mut().filter(|c| c.key == Key::Identity) {
            choice.renew(options.clone(), chosen);
        }
        self.error = None;
    }

    /// What the identities are seen from, in the form of a server or of a
    /// folder.
    fn identities_seen_from(&self) -> Option<Seen> {
        let chosen = |folders: &[FolderId]| {
            self.chosen(Key::Folder)
                .and_then(|rank| folders.get(rank).copied())
        };
        match self.form.as_ref()? {
            Form::Server { id: Some(id), .. } => Some(Seen::Server(id.clone())),
            Form::Server { folders, .. } => chosen(folders).map(Seen::NewServer),
            Form::Folder {
                id: Some(id),
                folders: _,
            } if *id != FolderId::UNSORTED => Some(Seen::Folder(*id)),
            Form::Folder { folders, .. } => chosen(folders).map(Seen::NewFolder),
            _ => None,
        }
    }

    /// Adds the button that opens the identities from the form of a server or
    /// of a folder.
    fn with_identities_button(self, language: Language) -> Self {
        self.buttons(
            language,
            &[
                (Text::Save, Role::Accept),
                (Text::Cancel, Role::Cancel),
                (Text::IdentitiesButton, Role::ManageIdentities),
            ],
        )
    }

    /// What is left to ask once a form was applied: whether the servers filed
    /// elsewhere that a rule just changed fits are to move. `None` when there
    /// is nothing to ask.
    pub fn follow_up(&self, language: Language, catalog: &Catalog) -> Option<Self> {
        let (id, filed) = self.outcome.changed?;
        let rule = catalog.rules().iter().find(|rule| rule.id == id)?;
        let named = |folder| {
            let path = catalog.path(folder);
            if folder == FolderId::UNSORTED {
                language.text(Text::Unsorted).to_owned()
            } else if path.is_empty() {
                language.text(Text::TopFolder).to_owned()
            } else {
                path
            }
        };
        // Those the rule is the first to fit.
        let elsewhere: Vec<&Entry> = catalog
            .entries()
            .iter()
            .filter(|entry| {
                matches!(entry.id, ServerId::Discovered(_))
                    && entry.folder != FolderId::UNSORTED
                    && entry.folder != rule.folder
                    && catalog
                        .rules()
                        .iter()
                        .find(|rule| rule.criterion.fits(&entry.name, &entry.groups))
                        .is_some_and(|first| first.id == id)
            })
            .collect();
        if elsewhere.is_empty() {
            return None;
        }
        let lines = elsewhere
            .iter()
            .map(|entry| printable(&format!("{} ({})", entry.name, named(entry.folder))))
            .collect();
        let form = Form::MoveFiled {
            servers: elsewhere.iter().map(|entry| entry.id.clone()).collect(),
            folder: rule.folder,
            filed,
        };
        let mut dialog = Self::form(language.text(Text::MoveFiledTitle), form);
        dialog.body = vec![language.filed_elsewhere(elsewhere.len(), &named(rule.folder))];
        dialog.body.extend(shortened(lines));
        dialog.set_buttons(
            language,
            &[
                (Text::MoveFiledButton, Role::Accept),
                (Text::LeaveFiled, Role::Cancel),
            ],
        );
        // Return alone moves nothing.
        dialog.focus = 1;
        dialog.outcome.said.clone_from(&self.outcome.said);
        Some(dialog)
    }

    /// The dialog a button opens over the list of rules; `None` for what opens
    /// none.
    pub fn opens(&self, role: Role, language: Language, catalog: &Catalog) -> Option<Self> {
        let selected = self.table.as_ref().map_or_else(Vec::new, Table::acted_on);
        if let Some(Form::Identities { shown }) = &self.form {
            // What already waits is known to the form of the identity, which
            // does not take a name twice.
            return opens_identity(
                role,
                &selected,
                shown,
                self.identities_seen.as_ref(),
                language,
                catalog,
            )
            .map(|mut opened| {
                opened.pending.clone_from(&self.pending);
                opened
            });
        }
        if matches!(self.form, Some(Form::Server { .. } | Form::Folder { .. })) {
            return (role == Role::ManageIdentities).then(|| {
                let seen = self.identities_seen_from();
                Self::identities_seen_form(language, catalog, seen, &self.pending)
            });
        }
        if matches!(self.form, Some(Form::TagRules)) {
            return opens_tag_rule(role, selected, language, catalog);
        }
        if !matches!(self.form, Some(Form::Rules)) {
            return None;
        }
        if role == Role::Reapply {
            let chosen = self.table.as_ref().map_or_else(Vec::new, Table::marked_ids);
            return Self::reapply_form(language, catalog, &chosen);
        }
        match (role, selected.as_slice()) {
            (Role::AddRule, _) => Self::rule_form(language, catalog, None),
            (Role::EditRule, [only]) => {
                let rule = catalog.rules().iter().find(|rule| rule.id == *only)?;
                Self::rule_form(language, catalog, Some(rule))
            }
            (Role::RemoveRule, [_, ..]) => {
                let lines: Vec<String> = catalog
                    .rules()
                    .iter()
                    .enumerate()
                    .filter(|(_, rule)| selected.contains(&rule.id))
                    .map(|(rank, rule)| {
                        language.rule(rank + 1, &rule.criterion, &catalog.path(rule.folder))
                    })
                    .collect();
                let form = Form::DeleteRules { ids: selected };
                let mut dialog = Self::form(language.text(Text::DeleteButton), form)
                    .saying(language.text(Text::DeleteRules).to_owned())
                    .confirming(language);
                dialog.body.extend(shortened(lines));
                Some(dialog)
            }
            _ => None,
        }
    }

    /// A password of `sudo` to write into the vault, for an account name
    /// (`account` is what is proposed), offered on every server or on the tags
    /// and servers chosen.
    pub fn add_password(language: Language, catalog: &Catalog, account: &str) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::AddPassword, language.text(Text::AddPasswordTitle))
            .field(label(Text::KeptAccount), false)
            .field(label(Text::PasswordField), true)
            .field(label(Text::KeptPasswordAgain), true);
        dialog.fields[0].input.preset(account);
        let tags = sudo_targets(language, Vec::new(), catalog);
        // Without a tag or a server, there is nothing to choose among.
        let mut places = vec![label(Text::SudoEverywhere)];
        if tags.has_known() {
            places.push(label(Text::SudoWithTags));
        }
        dialog = dialog.choosing(language.text(Text::SudoWhere), Key::SudoWhere, places, 0);
        dialog.tags = Some(tags);
        dialog = dialog.buttons(
            language,
            &[
                (Text::AddButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.form = Some(Form::KeptPassword);
        dialog.body.push(label(Text::AddPasswordExplanation));
        dialog
    }

    /// What [`Self::add_password`] was given, if it can be kept; otherwise the
    /// dialog says why.
    pub fn kept_password(&mut self, language: Language) -> Option<KeptPassword> {
        let user = self
            .fields
            .first()
            .map_or("", |field| field.input.text())
            .trim()
            .to_owned();
        if user.is_empty()
            || user.contains(|c: char| c == '@' || c.is_whitespace() || c.is_control())
        {
            self.error = Some(language.text(Text::AccountNameWanted).to_owned());
            return None;
        }
        let scope = match self.sudo_scope(language) {
            Ok(scope) => scope,
            Err(message) => {
                self.error = Some(message);
                return None;
            }
        };
        let secret = self.typed_password(language, 1)?;
        Some(KeptPassword {
            id: SecretId::Sudo(user),
            secret,
            scope,
        })
    }

    /// Another password of `sudo` for `account`, or only another scope: where
    /// it is offered is chosen among the tags in use.
    pub fn change_kept_sudo(
        language: Language,
        account: &str,
        scope: Option<&SudoScope>,
        catalog: &Catalog,
    ) -> Self {
        let label = |text| language.text(text).to_owned();
        let wanted = match scope {
            Some(SudoScope::Targets { tags, servers }) => tags
                .iter()
                .map(|tag| Chip {
                    name: tag.clone(),
                    partial: None,
                })
                .chain(servers.iter().filter_map(|id| {
                    let entry = catalog.entry(id)?;
                    Some(Chip {
                        name: server_chip(&catalog.designation(entry)),
                        partial: None,
                    })
                }))
                .collect(),
            _ => Vec::new(),
        };
        let mut tags = sudo_targets(language, wanted, catalog);
        let with_tags = tags.has_known();
        let mut places = vec![label(Text::SudoEverywhere)];
        if with_tags {
            places.push(label(Text::SudoWithTags));
        }
        places.push(label(Text::SudoNowhere));
        let chosen = match scope {
            Some(SudoScope::Targets { .. }) if with_tags => 1,
            Some(SudoScope::Off) => places.len() - 1,
            _ => 0,
        };
        tags.only_known = true;
        let mut dialog = Self::new(Kind::ChangeKept, language.text(Text::ChangeKeptTitle))
            .field(label(Text::PasswordFieldOrKeep), true)
            .field(label(Text::KeptPasswordAgain), true)
            .choosing(
                language.text(Text::SudoWhere),
                Key::SudoWhere,
                places,
                chosen,
            )
            .buttons(
                language,
                &[(Text::Change, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.tags = Some(tags);
        dialog.form = Some(Form::KeptSudo);
        dialog
            .body
            .push(format!("{account} · {}", language.text(Text::SudoKind)));
        dialog
    }

    /// Whether the scope asked for is the tags typed.
    fn sudo_tags_chosen(&self) -> bool {
        let with_tags = self.tags.as_ref().is_some_and(TagInput::has_known);
        with_tags
            && self
                .choices
                .first()
                .is_some_and(|choice| choice.chosen == 1)
    }

    /// What [`Self::change_kept_sudo`] was given: the password, if one was
    /// typed, and where it is offered.
    pub fn kept_sudo_change(&mut self, language: Language) -> Option<(Option<Secret>, SudoScope)> {
        let asked = self.choices.first().map_or(0, |choice| choice.chosen);
        let scope = if self.sudo_tags_chosen() {
            match self.sudo_scope(language) {
                Ok(scope) => scope,
                Err(problem) => {
                    self.error = Some(problem);
                    return None;
                }
            }
        } else if asked == 0 {
            SudoScope::Everywhere
        } else {
            SudoScope::Off
        };
        let typed = self
            .fields
            .first()
            .is_some_and(|field| !field.input.text().is_empty())
            || self
                .fields
                .get(1)
                .is_some_and(|field| !field.input.text().is_empty());
        let secret = if typed {
            Some(self.typed_password(language, 0)?)
        } else {
            None
        };
        Some((secret, scope))
    }

    /// Where the password of `sudo` being added is offered.
    fn sudo_scope(&self, language: Language) -> Result<SudoScope, String> {
        if !self.sudo_tags_chosen() {
            return Ok(SudoScope::Everywhere);
        }
        let Some(input) = &self.tags else {
            return Err(language.text(Text::SudoTagsWanted).to_owned());
        };
        let chips = input.finished()?;
        let mut tags = Vec::new();
        let mut servers = Vec::new();
        for chip in chips {
            match input.server_of(&chip.name) {
                Some(id) => servers.push(id.clone()),
                None => tags.push(chip.name),
            }
        }
        if tags.is_empty() && servers.is_empty() {
            return Err(language.text(Text::SudoTagsWanted).to_owned());
        }
        Ok(SudoScope::Targets { tags, servers })
    }

    /// What files the servers again as the rules `chosen` say (all the rules
    /// when none is), each where the first of them fitting it puts it; `None`
    /// when no server would move.
    fn reapply_form(language: Language, catalog: &Catalog, chosen: &[u64]) -> Option<Self> {
        let rules: Vec<&FilingRule> = catalog
            .rules()
            .iter()
            .filter(|rule| chosen.is_empty() || chosen.contains(&rule.id))
            .collect();
        let named = |folder| {
            let path = catalog.path(folder);
            if folder == FolderId::UNSORTED {
                language.text(Text::Unsorted).to_owned()
            } else if path.is_empty() {
                language.text(Text::TopFolder).to_owned()
            } else {
                path
            }
        };
        let mut moves = Vec::new();
        let mut lines = Vec::new();
        for entry in catalog.entries() {
            if !matches!(entry.id, ServerId::Discovered(_)) {
                continue;
            }
            let Some(rule) = rules
                .iter()
                .find(|rule| rule.criterion.fits(&entry.name, &entry.groups))
            else {
                continue;
            };
            if entry.folder != rule.folder {
                lines.push(Language::moving(
                    &entry.name,
                    &named(entry.folder),
                    &named(rule.folder),
                ));
                moves.push((entry.id.clone(), rule.folder));
            }
        }
        if moves.is_empty() {
            return None;
        }
        let count = moves.len();
        let mut dialog = Self::form(language.text(Text::ReapplyTitle), Form::Reapply { moves });
        dialog.body = vec![language.reapply(count, chosen.len())];
        dialog.body.extend(shortened(lines));
        dialog.set_buttons(
            language,
            &[
                (Text::MoveFiledButton, Role::Accept),
                (Text::LeaveFiled, Role::Cancel),
            ],
        );
        // Return alone moves nothing.
        dialog.focus = 1;
        Some(dialog)
    }

    /// A filing rule, new or `editing` one; `None` while there is no folder to
    /// file into.
    pub(crate) fn rule_form(
        language: Language,
        catalog: &Catalog,
        editing: Option<&FilingRule>,
    ) -> Option<Self> {
        let (mut ids, mut names) = folders(language, catalog, false, None);
        // The top is no place to file into.
        ids.remove(0);
        names.remove(0);
        if ids.is_empty() {
            return None;
        }
        let servers = discovered(catalog);
        let criterion = editing.map(|rule| &rule.criterion);
        let (groups, counted, ticked) = grouped(catalog, criterion);
        let folder = editing
            .and_then(|rule| ids.iter().position(|&id| id == rule.folder))
            .unwrap_or(0);
        let title = match editing {
            Some(_) => Text::EditRule,
            None => Text::AddRule,
        };
        let form = Form::Rule {
            editing: editing.map(|rule| rule.id),
            folders: ids,
            groups: groups.clone(),
            servers,
            language,
        };
        let mut dialog = Self::form(language.text(title), form)
            .matching_by(
                language,
                Text::RuleKind,
                Text::GroupsHint,
                criterion,
                (groups, counted, ticked),
            )
            .choosing(language.text(Text::RuleFolder), Key::Folder, names, folder)
            .saving(language);
        dialog
            .body
            .push(language.text(Text::RulesExplanation).to_owned());
        dialog.refresh();
        Some(dialog)
    }

    /// What a form being filled for a rule looks for.
    fn criterion(&self) -> Option<Criterion> {
        let Some(Form::Rule { groups, .. } | Form::TagRule { groups, .. }) = &self.form else {
            return None;
        };
        let by_group = !groups.is_empty() && self.chosen(Key::Kind) == Some(0);
        if by_group {
            let choice = self.choices.iter().find(|c| c.key == Key::Group)?;
            let mut ticked: Vec<String> = groups
                .iter()
                .enumerate()
                .filter(|&(rank, _)| choice.ticked(rank))
                .map(|(_, group)| group.clone())
                .collect();
            return Some(match ticked.len() {
                1 => Criterion::Group(ticked.remove(0)),
                _ => Criterion::Groups(ticked),
            });
        }
        let pattern = self.typed(Key::Pattern).unwrap_or_default();
        Some(Criterion::Name(pattern.to_owned()))
    }

    /// The widgets of a form that does not show them all: a rule asks what to
    /// match, then only what that needs, then where to file.
    pub(super) fn form_widgets(&self) -> Option<Vec<Target>> {
        if matches!(self.form, Some(Form::KeptSudo)) {
            let mut widgets = vec![Target::Field(0), Target::Field(1), Target::Choice(0)];
            if self.sudo_tags_chosen() {
                widgets.push(Target::Tags);
            }
            return Some(widgets);
        }
        if matches!(self.form, Some(Form::KeptPassword)) {
            let mut widgets = vec![Target::Field(0), Target::Choice(0)];
            if self.sudo_tags_chosen() {
                widgets.push(Target::Tags);
            }
            widgets.extend([Target::Field(1), Target::Field(2)]);
            return Some(widgets);
        }
        let criterion = self.criterion()?;
        let what = match criterion {
            Criterion::Group(_) | Criterion::Groups(_) => Target::Choice(1),
            Criterion::Name(_) => Target::Field(0),
        };
        let then = match self.form {
            Some(Form::TagRule { .. }) => Target::Tags,
            _ => Target::Choice(2),
        };
        Some(vec![Target::Choice(0), what, then])
    }

    /// Says what a form now does, as what it holds changes.
    pub(super) fn refresh(&mut self) {
        self.inherit();
        if let Some(Form::TagRule {
            servers, language, ..
        }) = &self.form
            && let Some(criterion) = self.criterion()
        {
            let names: Vec<&str> = servers
                .iter()
                .filter(|(name, groups)| !criterion.is_empty() && criterion.fits(name, groups))
                .map(|(name, _)| name.as_str())
                .collect();
            self.preview = Some(language.tagging(&names));
            return;
        }
        let Some(Form::Rule {
            servers, language, ..
        }) = &self.form
        else {
            return;
        };
        let Some(criterion) = self.criterion() else {
            return;
        };
        let matching: Vec<&(String, Vec<String>, bool)> = servers
            .iter()
            .filter(|(name, groups, _)| !criterion.is_empty() && criterion.fits(name, groups))
            .collect();
        let waiting = matching.iter().filter(|(.., waiting)| *waiting).count();
        let names: Vec<&str> = matching.iter().map(|(name, ..)| name.as_str()).collect();
        self.preview = Some(language.matching(&names, waiting));
    }

    /// Proposes a merge, saying what it changes.
    pub(crate) fn merge_form(
        language: Language,
        duplicate: &Duplicate,
        defaults: &Defaults,
    ) -> Option<Self> {
        let catalog = &defaults.catalog;
        let manual = catalog.entry(&ServerId::Manual(duplicate.manual))?;
        let found = ServerId::Discovered(duplicate.discovered.clone());
        let discovered = catalog.entry(&found)?;
        let merged = Entry {
            id: found,
            name: discovered.name.clone(),
            address: discovered.address.clone(),
            ..manual.clone()
        };
        let before = applied(manual, defaults).user.value;
        let after = applied(&merged, defaults).user.value;
        let folder = catalog.path(manual.folder);
        let form = Form::Merge {
            manual: duplicate.manual,
            discovered: duplicate.discovered.clone(),
        };
        let mut dialog = Self::form(language.text(Text::MergeTitle), form);
        dialog.body = vec![
            language.duplicate(&manual.name, &folder, &discovered.name),
            language.text(Text::MergeKeeps).to_owned(),
            language.text(Text::MergeKeys).to_owned(),
        ];
        if before != after {
            dialog.body.push(language.account_changes(&before, &after));
        }
        dialog.set_buttons(
            language,
            &[
                (Text::MergeButton, Role::Accept),
                (Text::KeepApart, Role::KeepApart),
                (Text::Later, Role::Cancel),
            ],
        );
        // Return alone must not merge.
        dialog.focus = 2;
        Some(dialog)
    }

    /// What an import will do, to be confirmed before it is done.
    pub fn import_preview(language: Language, plan: &ImportPlan, catalog: &Catalog) -> Self {
        let report = language.import_report(plan, &catalog.path(plan.into));
        let form = Form::Import {
            plan: Box::new(plan.clone()),
        };
        let mut dialog = Self::form(language.text(Text::ImportTitle), form);
        dialog.body = report;
        if plan.added().is_empty() {
            dialog.set_buttons(language, &[(Text::Close, Role::Cancel)]);
        } else {
            dialog.set_buttons(
                language,
                &[
                    (Text::ImportConfirm, Role::Accept),
                    (Text::Cancel, Role::Cancel),
                ],
            );
            // Return alone must not import.
            dialog.focus = 1;
        }
        dialog
    }

    /// Whether applying the form acts on the servers selected in the inventory.
    pub(crate) fn acts_on_selection(&self) -> bool {
        matches!(
            self.form,
            Some(Form::Move { .. } | Form::DeleteServers { .. } | Form::Tags { .. })
        )
    }

    /// Whether applying the form imports servers.
    pub fn is_import(&self) -> bool {
        self.kind == Kind::Import || matches!(self.form, Some(Form::Import { .. }))
    }

    /// Does what a button other than the main one asks, and gives what went
    /// wrong, if anything.
    pub fn act(
        &mut self,
        role: Role,
        language: Language,
        inventory: &Inventory,
        organisation: &mut Organisation,
    ) -> Option<String> {
        let selected = self.table.as_ref().map_or_else(Vec::new, Table::acted_on);
        let mut said = None;
        let done = match (self.form.as_ref()?, role) {
            (Form::Rules, Role::RaiseRule) => organisation.raise_rules(&selected),
            (Form::Rules, Role::LowerRule) => organisation.lower_rules(&selected),
            (Form::Rules, Role::FileNow) => {
                said = Some(language.filed(organisation.file_unsorted(inventory)));
                Ok(())
            }
            (Form::Rules, Role::Reapply) => {
                // Asked by `opens` when some server would move.
                said = Some(language.nothing_to_move());
                Ok(())
            }
            (Form::Merge { manual, discovered }, Role::KeepApart) => {
                organisation.refuse_merge(*manual, discovered)
            }
            _ => return None,
        };
        self.refresh_rules(language, &Catalog::new(inventory, organisation));
        if said.is_some() {
            self.preview = said;
        }
        done.err().map(|error| language.organisation_error(&error))
    }

    /// What the inventory shows once a button of a form was chosen; `None` to
    /// go back to it.
    pub fn followed_by(&self, role: Role) -> Option<BrowserAction> {
        match (self.form.as_ref()?, role) {
            (Form::Merge { .. }, Role::Accept | Role::KeepApart) => Some(BrowserAction::Duplicates),
            _ => None,
        }
    }

    /// The chips of the form, what is still typed being one of them.
    fn chips(&self) -> Result<Vec<Chip>, String> {
        self.tags
            .as_ref()
            .map_or(Ok(Vec::new()), TagInput::finished)
    }

    /// Buttons to delete or not, Return alone deleting nothing.
    fn saying(mut self, body: String) -> Self {
        self.body.push(body);
        self
    }

    fn confirming(mut self, language: Language) -> Self {
        self.set_buttons(
            language,
            &[
                (Text::DeleteButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        self.focus = self.choices.len() + 1;
        self
    }

    /// What is typed in the field of a form, without the spaces around it.
    fn typed(&self, key: Key) -> Option<&str> {
        self.fields
            .iter()
            .find(|field| field.key == Some(key))
            .map(|field| field.input.text().trim())
    }

    /// The rank chosen in the choice of a form.
    pub(super) fn chosen(&self, key: Key) -> Option<usize> {
        self.choices
            .iter()
            .find(|choice| choice.key == key)
            .map(|choice| choice.chosen)
    }

    /// Says what is wrong, and remembers on which page it is.
    fn refusing(&self, language: Language, error: &OrganisationError) -> String {
        let page = match error {
            OrganisationError::BadName(_)
            | OrganisationError::NameTaken(_)
            | OrganisationError::BadAddress(_)
            | OrganisationError::BadTag(_) => Some(Page::General),
            OrganisationError::BadPort
            | OrganisationError::BadJump(_)
            | OrganisationError::BadProxy(_) => Some(Page::Connection),
            OrganisationError::BadAccount(_)
            | OrganisationError::BadKeyFile
            | OrganisationError::BadAgent(_)
            | OrganisationError::NoMethod => Some(Page::Access),
            OrganisationError::BadScript | OrganisationError::BadVariables => Some(Page::Session),
            _ => None,
        };
        self.refused.set(page);
        language.organisation_error(error)
    }

    /// The settings a form holds, or what is wrong with them.
    fn settings(&self, language: Language, catalog: &Catalog) -> Result<ServerSettings, String> {
        let wrong = |error| self.refusing(language, &error);
        let typed = |key| self.typed(key).filter(|text| !text.is_empty());
        let port = typed(Key::Port)
            .map(|port| {
                port.parse::<u16>()
                    .ok()
                    .filter(|port| *port > 0)
                    .ok_or_else(|| wrong(OrganisationError::BadPort))
            })
            .transpose()?;
        let jumps = typed(Key::Jumps)
            .map(|text| {
                if text.eq_ignore_ascii_case(NONE) {
                    return Ok(Vec::new());
                }
                text.split(',')
                    .map(|jump| {
                        catalog.jump(jump).map_err(|error| match error {
                            JumpError::Unreadable => {
                                wrong(OrganisationError::BadJump(jump.trim().to_owned()))
                            }
                            JumpError::Ambiguous { name, candidates } => {
                                language.route_error(&RouteError::Ambiguous { name, candidates })
                            }
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()
            })
            .transpose()?;
        let proxy = typed(Key::Proxy).map(|proxy| {
            if proxy.eq_ignore_ascii_case(NONE) {
                String::new()
            } else {
                proxy.to_owned()
            }
        });
        if let Some(proxy) = &proxy
            && !proxy.is_empty()
            && let Err(why) = proxy.parse::<ProxySpec>()
        {
            return Err(wrong(OrganisationError::BadProxy(why.to_string())));
        }
        let agent = typed(Key::Agent).map(str::to_owned);
        if let Some(agent) = &agent
            && !crate::inventory::is_agent(agent)
        {
            return Err(wrong(OrganisationError::BadAgent(agent.clone())));
        }
        let script = self.typed_commands();
        if let Some(lines) = &script
            && lines.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(wrong(OrganisationError::BadScript));
        }
        let env = self
            .typed_variables()
            .map_err(|()| wrong(OrganisationError::BadVariables))?;
        let at = |key| self.chosen(key).and_then(|rank| rank.checked_sub(1));
        let identity = self.identity_settings();
        Ok(ServerSettings {
            env,
            port,
            jumps,
            delegation: at(Key::Delegation).and_then(|rank| DELEGATIONS.get(rank).copied()),
            colour: at(Key::Colour).and_then(|rank| COLOURS.get(rank).copied()),
            sensitive: at(Key::Sensitive).and_then(|rank| MARKS.get(rank).copied()),
            forward_agent: at(Key::ForwardAgent).and_then(|rank| MARKS.get(rank).copied()),
            summary: at(Key::Summary).and_then(|rank| MARKS.get(rank).copied()),
            script,
            fill_passwords: at(Key::Fill).and_then(|rank| MARKS.get(rank).copied()),
            resume: at(Key::Resume).and_then(|rank| MARKS.get(rank).copied()),
            record: at(Key::Record).and_then(|rank| RECORDS.get(rank).copied()),
            proxy,
            agent,
            identity,
            ..ServerSettings::default()
        })
    }

    /// Changes the organisation as a form says, once its main button is chosen.
    /// When it cannot, nothing changes, the form says why and `false` is given.
    pub fn apply(
        &mut self,
        language: Language,
        catalog: &Catalog,
        organisation: &mut Organisation,
    ) -> bool {
        let mut changed = organisation.clone();
        let mut outcome = Outcome::default();
        let before = organisation.identity_ids();
        match self.change(language, catalog, &mut changed, &mut outcome) {
            Ok(()) => {
                // What an identity gone kept in the vault goes with it.
                let after = changed.identity_ids();
                let gone = before.into_iter().filter(|id| !after.contains(id));
                *organisation = changed;
                outcome.erased = self.erasing.clone();
                outcome.erased.extend(gone.map(|id| SecretId::Inventory {
                    place: identity_place(id),
                    account: String::new(),
                }));
                self.outcome = outcome;
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error);
                if let Some(page) = self.refused.take()
                    && self.page.is_some()
                {
                    self.show_page(page);
                }
                false
            }
        }
    }

    fn change(
        &self,
        language: Language,
        catalog: &Catalog,
        organisation: &mut Organisation,
        outcome: &mut Outcome,
    ) -> Result<(), String> {
        let wrong = |error: OrganisationError| self.refusing(language, &error);
        let Some(form) = &self.form else {
            return Ok(());
        };
        let folder = |folders: &[FolderId]| {
            self.chosen(Key::Folder)
                .and_then(|rank| folders.get(rank).copied())
        };
        match form {
            Form::Server { id, folders } => {
                if let Some(id) = id
                    && self.holds_password()
                {
                    outcome.keeps = Some((server_place(id), self.secret_account(language)?));
                }
                let settings = self.settings(language, catalog)?;
                let tags: Vec<String> = self.chips()?.into_iter().map(|chip| chip.name).collect();
                let name = self.typed(Key::Name).unwrap_or_default().to_owned();
                let address = self.typed(Key::Address).unwrap_or_default().to_owned();
                match id {
                    None => {
                        let new = NewServer {
                            name,
                            address,
                            link: None,
                            folder: folder(folders).unwrap_or_default(),
                            tags,
                            settings,
                        };
                        let id = organisation.add_server(new).map_err(wrong)?;
                        if self.holds_password() {
                            let place = server_place(&ServerId::Manual(id));
                            outcome.keeps = Some((place, self.secret_account(language)?));
                        }
                        // The identities made for it while it was not saved.
                        let server = ServerId::Manual(id);
                        for held in &self.pending {
                            let name = held.identity.name.clone();
                            organisation
                                .add_server_identity(&server, held.identity.clone())
                                .map_err(wrong)?;
                            let made = organisation
                                .identity_id_in(&IdentityScope::Server(server.clone()), &name)
                                .ok_or_else(|| wrong(OrganisationError::NoSuchIdentity))?;
                            if let Some(password) = &held.password {
                                outcome.identity_secrets.push((made, password.clone()));
                            }
                        }
                        Ok(())
                    }
                    Some(ServerId::Manual(id)) => {
                        let old = organisation
                            .server(*id)
                            .ok_or_else(|| wrong(OrganisationError::NoSuchServer))?;
                        let new = NewServer {
                            name,
                            address,
                            link: old.link.clone(),
                            folder: old.folder,
                            tags,
                            settings,
                        };
                        organisation.update_server(*id, new).map_err(wrong)
                    }
                    Some(server @ ServerId::Discovered(name)) => {
                        // Nothing is noted of a server left as it was.
                        let note = organisation.note(name);
                        let tagged = note.map_or(&[][..], |note| &note.tags) != tags;
                        let set = note.map(|note| &note.settings) != Some(&settings)
                            && (note.is_some() || !settings.is_default());
                        if tagged {
                            organisation.set_tags(server, &tags).map_err(wrong)?;
                        }
                        if set {
                            organisation.set_settings(server, settings).map_err(wrong)?;
                        }
                        Ok(())
                    }
                }
            }
            Form::Folder { id, folders } => {
                let settings = self.settings(language, catalog)?;
                let tags: Vec<String> = self.chips()?.into_iter().map(|chip| chip.name).collect();
                let name = self.typed(Key::Name).unwrap_or_default();
                let parent = folder(folders).unwrap_or_default();
                let created = id.is_none();
                let id = match id {
                    Some(FolderId::UNSORTED) => FolderId::UNSORTED,
                    Some(id) => {
                        organisation
                            .update_folder(*id, parent, name)
                            .map_err(wrong)?;
                        *id
                    }
                    None => organisation.add_folder(parent, name).map_err(wrong)?,
                };
                // The identities made for it while it was not saved.
                if created {
                    for held in &self.pending {
                        let name = held.identity.name.clone();
                        organisation
                            .add_folder_identity(id, held.identity.clone())
                            .map_err(wrong)?;
                        let made = organisation
                            .identity_id_in(&IdentityScope::Folder(id), &name)
                            .ok_or_else(|| wrong(OrganisationError::NoSuchIdentity))?;
                        if let Some(password) = &held.password {
                            outcome.identity_secrets.push((made, password.clone()));
                        }
                    }
                }
                if self.holds_password() {
                    outcome.keeps = Some((folder_place(id), self.secret_account(language)?));
                }
                organisation.set_folder_tags(id, &tags).map_err(wrong)?;
                organisation
                    .set_folder_settings(id, settings)
                    .map_err(wrong)
            }
            Form::Move { servers, folders } => organisation
                .place(servers, folder(folders).unwrap_or_default())
                .map_err(wrong),
            Form::DeleteServers { servers } => servers
                .iter()
                .try_for_each(|&id| organisation.remove_server(id))
                .map_err(wrong),
            Form::DeleteFolder { id } => organisation
                .remove_folder_with(
                    *id,
                    self.chosen(Key::HeldServers) == Some(1),
                    self.chosen(Key::HeldRules) == Some(1),
                )
                .map_err(wrong),
            Form::Tags { servers, before } => {
                let chips = self.chips()?;
                let same = |a: &Chip, b: &Chip| a.name.to_lowercase() == b.name.to_lowercase();
                // Taken off, a tag leaves every server.
                for gone in before
                    .iter()
                    .filter(|old| !chips.iter().any(|chip| same(chip, old)))
                {
                    organisation
                        .remove_tag(servers, &gone.name)
                        .map_err(wrong)?;
                }
                // Given whole, new or no longer partial, it goes to every one.
                let given = chips.iter().filter(|chip| {
                    chip.partial.is_none()
                        && !before
                            .iter()
                            .any(|old| same(chip, old) && old.partial.is_none())
                });
                for chip in given {
                    organisation.add_tag(servers, &chip.name).map_err(wrong)?;
                }
                Ok(())
            }
            Form::SaveView { query } => organisation
                .save_view(self.typed(Key::Name).unwrap_or_default(), query)
                .map(|_| ())
                .map_err(wrong),
            Form::DeleteView { id } => organisation.remove_view(*id).map_err(wrong),
            // Closing the rules changes nothing.
            Form::Rules | Form::TagRules | Form::Identities { .. } | Form::OpenAs { .. } => Ok(()),
            Form::Identity {
                editing,
                scopes,
                fresh,
            } => {
                let typed = |key| self.typed(key).filter(|text| !text.is_empty());
                let at = |key| self.chosen(key).and_then(|rank| rank.checked_sub(1));
                let key_file = match typed(Key::File) {
                    None => None,
                    Some(text) if text.eq_ignore_ascii_case(NONE) => Some(String::new()),
                    Some(text) => Some(text.to_owned()),
                };
                let identity_name = self.typed(Key::Name).unwrap_or_default().to_owned();
                let identity = Identity {
                    id: 0,
                    name: identity_name.clone(),
                    user: typed(Key::User).map(str::to_owned),
                    methods: at(Key::Methods)
                        .and_then(|rank| ORDERS.get(rank))
                        .map(|order| order.to_vec()),
                    key_file,
                    colour: at(Key::Colour).and_then(|rank| COLOURS.get(rank).copied()),
                    single_use: self.chosen(Key::SingleUse) == Some(1),
                    ..Identity::default()
                };
                // For the server not saved yet, it waits in the form of that
                // server: nothing is written of it before.
                let waits =
                    editing.is_none() && fresh.is_some() && self.chosen(Key::Folder) == Some(0);
                if waits {
                    let identity = check_identity(&identity).map_err(wrong)?;
                    // Its name is its own among those made for the server.
                    if self
                        .pending
                        .iter()
                        .any(|held| held.identity.name.eq_ignore_ascii_case(&identity.name))
                    {
                        return Err(wrong(OrganisationError::NameTaken(identity.name)));
                    }
                    let password = self
                        .holds_password()
                        .then(|| {
                            self.fields
                                .iter()
                                .find(|field| field.key == Some(Key::Secret))
                                .map(|field| SecretString::from(field.input.text().to_owned()))
                        })
                        .flatten();
                    outcome.pending.push(Pending { identity, password });
                    outcome.identity_added = Some(identity_name);
                    return Ok(());
                }
                // Where it was made, once and for all.
                let scope = match editing {
                    Some((from, _)) => from.clone(),
                    None => self
                        .chosen(Key::Folder)
                        .and_then(|rank| rank.checked_sub(usize::from(fresh.is_some())))
                        .and_then(|rank| scopes.get(rank).cloned())
                        .unwrap_or(IdentityScope::Global),
                };
                // Nothing changes unless all of it goes through.
                let mut changed = organisation.clone();
                match editing {
                    Some((_, name)) => match &scope {
                        IdentityScope::Global => changed.replace_identity(name, identity),
                        IdentityScope::Folder(folder) => {
                            changed.replace_folder_identity(*folder, name, identity)
                        }
                        IdentityScope::Server(server) => {
                            changed.replace_server_identity(server, name, identity)
                        }
                    },
                    None => match &scope {
                        IdentityScope::Global => changed.add_identity(identity),
                        IdentityScope::Folder(folder) => {
                            changed.add_folder_identity(*folder, identity)
                        }
                        IdentityScope::Server(server) => {
                            changed.add_server_identity(server, identity)
                        }
                    },
                }
                .map_err(wrong)?;
                if self.holds_password() {
                    // The password needs an account to be sent for, which the
                    // identity names; the vault keeps it by the identity alone.
                    self.secret_account(language)?;
                    let id = changed
                        .identity_id_in(&scope, &identity_name)
                        .ok_or_else(|| wrong(OrganisationError::NoSuchIdentity))?;
                    outcome.keeps = Some((identity_place(id), String::new()));
                }
                *organisation = changed;
                if let Some((_, old)) = editing
                    && old.trim().to_lowercase() != identity_name.trim().to_lowercase()
                {
                    outcome
                        .renamed
                        .push((old.clone(), identity_name.trim().to_owned()));
                }
                outcome.identity_added = Some(identity_name);
                Ok(())
            }
            Form::DeleteIdentities { which } => {
                let mut changed = organisation.clone();
                for (scope, name) in which {
                    match scope {
                        IdentityScope::Global => changed.remove_identity(name),
                        IdentityScope::Folder(folder) => {
                            changed.remove_folder_identity(*folder, name)
                        }
                        IdentityScope::Server(server) => {
                            changed.remove_server_identity(server, name)
                        }
                    }
                    .map_err(wrong)?;
                }
                *organisation = changed;
                Ok(())
            }
            Form::TagRule { editing, .. } => {
                let criterion = self
                    .criterion()
                    .unwrap_or_else(|| Criterion::Name(String::new()));
                let tags: Vec<String> = self.chips()?.into_iter().map(|chip| chip.name).collect();
                match editing {
                    Some(id) => organisation.update_tag_rule(*id, criterion, &tags),
                    None => organisation.add_tag_rule(criterion, &tags).map(|_| ()),
                }
                .map_err(wrong)
            }
            Form::Rule {
                editing, folders, ..
            } => {
                let criterion = self
                    .criterion()
                    .unwrap_or_else(|| Criterion::Name(String::new()));
                let folder = folder(folders).unwrap_or_default();
                let held = |organisation: &Organisation, id| {
                    organisation
                        .rules()
                        .iter()
                        .find(|rule| rule.id == id)
                        .cloned()
                };
                let before = editing.and_then(|id| held(organisation, id));
                let rule = match editing {
                    Some(id) => organisation
                        .update_rule(*id, criterion, folder)
                        .map(|()| *id),
                    None => organisation.add_rule(criterion, folder),
                }
                .map_err(wrong)?;
                // Saved, a rule applies to what waits for it.
                let servers = discovered(catalog);
                let waiting = servers
                    .iter()
                    .filter(|(_, _, waiting)| *waiting)
                    .map(|(name, groups, _)| (name.as_str(), groups.as_slice()));
                let filed = organisation.file_matching(rule, waiting);
                outcome.said = (filed > 0).then(|| language.filed(filed));
                // Saved as it was, a rule asks nothing of what is filed.
                if before != held(organisation, rule) {
                    outcome.changed = Some((rule, filed));
                }
                Ok(())
            }
            Form::KeptPassword | Form::KeptSudo => Ok(()),
            Form::Reapply { moves } => {
                let folders: BTreeSet<FolderId> = moves.iter().map(|(_, folder)| *folder).collect();
                for folder in folders {
                    let servers: Vec<ServerId> = moves
                        .iter()
                        .filter(|(_, to)| *to == folder)
                        .map(|(server, _)| server.clone())
                        .collect();
                    organisation.place(&servers, folder).map_err(wrong)?;
                }
                outcome.said = Some(language.filed(moves.len()));
                Ok(())
            }
            Form::MoveFiled {
                servers,
                folder,
                filed,
            } => {
                organisation.place(servers, *folder).map_err(wrong)?;
                outcome.said = Some(language.filed(filed + servers.len()));
                Ok(())
            }
            Form::DeleteRules { ids } => organisation.remove_rules(ids).map_err(wrong),
            Form::DeleteTagRules { ids } => organisation.remove_tag_rules(ids).map_err(wrong),
            Form::Merge { manual, discovered } => {
                organisation.merge(*manual, discovered).map_err(wrong)
            }
            Form::Import { plan } => plan.apply(organisation).map_err(wrong),
        }
    }
}

/// The discovered servers: name, groups, and whether each waits to be filed.
fn discovered(catalog: &Catalog) -> Vec<(String, Vec<String>, bool)> {
    catalog
        .entries()
        .iter()
        .filter(|entry| matches!(entry.id, ServerId::Discovered(_)))
        .map(|entry| {
            let waiting = entry.folder == FolderId::UNSORTED;
            (entry.name.clone(), entry.groups.clone(), waiting)
        })
        .collect()
}

/// The tags of a form, with those already used to propose.
/// What a rule looks at, in a list of rules.
fn kind_of(criterion: &Criterion) -> Text {
    match criterion {
        Criterion::Group(_) | Criterion::Groups(_) => Text::GroupLabel,
        Criterion::Name(_) => Text::PatternLabel,
    }
}

/// The groups a rule may be given, each also with how many servers it holds,
/// and the ranks of those `editing` has.
fn grouped(
    catalog: &Catalog,
    editing: Option<&Criterion>,
) -> (Vec<String>, Vec<String>, BTreeSet<usize>) {
    let servers = discovered(catalog);
    let announced = servers.iter().flat_map(|(_, groups, _)| groups);
    // The groups of a rule stay offered when no server is in them any more.
    let own = editing.map_or(&[][..], Criterion::groups);
    let groups = distinct(announced.chain(own));
    let counted = groups
        .iter()
        .map(|group| {
            let criterion = Criterion::Group(group.clone());
            let count = servers
                .iter()
                .filter(|(name, groups, _)| criterion.fits(name, groups))
                .count();
            format!("{} ({count})", crate::ssh::printable(group))
        })
        .collect();
    let ticked = own
        .iter()
        .filter_map(|own| {
            let own = own.to_lowercase();
            groups.iter().position(|known| known.to_lowercase() == own)
        })
        .collect();
    (groups, counted, ticked)
}

/// How the list names the place of an identity a server keeps for itself.
fn server_scope(language: Language, catalog: &Catalog, id: &ServerId) -> String {
    let name = catalog
        .entry(id)
        .map_or_else(|| "?".to_owned(), |entry| entry.name.clone());
    format!(
        "{} {}",
        language.text(Text::ServerScope),
        crate::ssh::printable(&name)
    )
}

/// The dialog a button opens over the list of the identities.
fn opens_identity(
    role: Role,
    selected: &[u64],
    shown: &[(Known, bool)],
    seen: Option<&Seen>,
    language: Language,
    catalog: &Catalog,
) -> Option<Dialog> {
    let suggested = seen.and_then(|seen| seen.scope(catalog));
    let fresh = seen.and_then(Seen::waiting);
    // A row is the identity of its rank, counted from one, and is changed only
    // where it can be.
    let held = |id: &u64| {
        shown
            .get(usize::try_from(id.checked_sub(1)?).ok()?)
            .filter(|(_, own)| *own)
            .map(|(known, _)| known)
    };
    match (role, selected) {
        (Role::AddRule, _) => Some(Dialog::identity_form(
            language, catalog, None, suggested, fresh,
        )),
        (Role::EditRule, [only]) => {
            let one = held(only)?;
            Some(Dialog::identity_form(
                language,
                catalog,
                Some(one),
                None,
                None,
            ))
        }
        (Role::RemoveRule, [_, ..]) => {
            let chosen: Vec<&Known> = selected.iter().filter_map(held).collect();
            let lines: Vec<String> = chosen
                .iter()
                .map(|known| crate::ssh::printable(&known.identity.name))
                .collect();
            let which = chosen
                .iter()
                .map(|known| (known.scope.clone(), known.identity.name.clone()))
                .collect();
            let form = Form::DeleteIdentities { which };
            let mut dialog = Dialog::form(language.text(Text::DeleteButton), form)
                .saying(language.text(Text::DeleteIdentities).to_owned())
                .confirming(language);
            dialog.body.extend(shortened(lines));
            Some(dialog)
        }
        _ => None,
    }
}

/// The dialog a button opens over the list of the rules giving tags.
fn opens_tag_rule(
    role: Role,
    selected: Vec<u64>,
    language: Language,
    catalog: &Catalog,
) -> Option<Dialog> {
    let rules = catalog.tag_rules();
    match (role, selected.as_slice()) {
        (Role::AddRule, _) => Some(Dialog::tag_rule_form(language, catalog, None)),
        (Role::EditRule, [only]) => {
            let rule = rules.iter().find(|rule| rule.id == *only)?;
            Some(Dialog::tag_rule_form(language, catalog, Some(rule)))
        }
        (Role::RemoveRule, [_, ..]) => {
            let lines: Vec<String> = rules
                .iter()
                .filter(|rule| selected.contains(&rule.id))
                .map(|rule| language.tag_rule(&rule.criterion, &rule.tags))
                .collect();
            let form = Form::DeleteTagRules { ids: selected };
            let mut dialog = Dialog::form(language.text(Text::DeleteButton), form)
                .saying(language.text(Text::DeleteTagRules).to_owned())
                .confirming(language);
            dialog.body.extend(shortened(lines));
            Some(dialog)
        }
        _ => None,
    }
}

/// The tags the rules give, which only the rules take back.
fn ruled_tags(language: Language, tags: Vec<String>) -> Kept {
    Kept {
        origin: TagOrigin::Rule,
        label: language.text(Text::RuleTagsKept).to_owned(),
        tags,
    }
}

/// How a server is written among the tags it is chosen with.
fn server_chip(designation: &str) -> String {
    format!("@{designation}")
}

/// The tags in use and the servers a password of `sudo` can be offered on.
fn sudo_targets(language: Language, chips: Vec<Chip>, catalog: &Catalog) -> TagInput {
    let mut tags = tag_input(language, chips, Vec::new(), catalog);
    tags.only_known = true;
    tags.label = language.text(Text::SudoTargetsLabel).to_owned();
    tags.placeholder = language.text(Text::SudoTargetsPlaceholder).to_owned();
    let mut servers: Vec<(String, ServerId)> = catalog
        .entries()
        .iter()
        .map(|entry| (server_chip(&catalog.designation(entry)), entry.id.clone()))
        .collect();
    servers.sort_by_key(|(name, _)| name.to_lowercase());
    tags.servers = servers;
    tags
}

pub(super) fn tag_input(
    language: Language,
    chips: Vec<Chip>,
    groups: Vec<String>,
    catalog: &Catalog,
) -> TagInput {
    let own = catalog
        .entries()
        .iter()
        .flat_map(|entry| entry.tags.iter().chain(&entry.inherited));
    let rules = catalog.tag_rules().iter().flat_map(|rule| &rule.tags);
    // A folder may hold nothing yet and still have tags worth proposing.
    let folders = catalog.folders().flat_map(|folder| &folder.tags);
    let known = distinct(own.chain(folders).chain(rules));
    let label = language.text(Text::TagsLabel);
    let groups = Kept {
        origin: TagOrigin::Group,
        label: language.text(Text::GroupsKept).to_owned(),
        tags: groups,
    };
    let mut tags = TagInput::new(language, label, chips, groups, known);
    tags.placeholder = language.text(Text::TagsPlaceholder).to_owned();
    tags.origin = Some(TagOrigin::Server);
    tags
}

/// What each of the folders passes on to what it holds.
fn inheritance(language: Language, folders: &[FolderId], defaults: &Defaults) -> Vec<Hints> {
    folders
        .iter()
        .map(|&folder| {
            let inherited = applied(&new_entry(folder), defaults);
            let mut hints = Hints::new(language, &inherited, &defaults.catalog);
            hints.tags = defaults.catalog.passed_tags(folder);
            hints
        })
        .collect()
}

/// A server yet to be made, in a folder.
fn new_entry(folder: FolderId) -> Entry {
    Entry {
        id: ServerId::Manual(0),
        name: String::new(),
        address: String::new(),
        link: None,
        folder,
        tags: Vec::new(),
        inherited: Vec::new(),
        ruled: Vec::new(),
        groups: Vec::new(),
        aliases: Vec::new(),
        access: None,
        settings: ServerSettings::default(),
        identities: Vec::new(),
    }
}
