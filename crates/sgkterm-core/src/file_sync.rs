// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeping the files of several computers alike through a folder they share,
//! which iCloud Drive or Google Drive carries: the inventory, the snippets, the
//! settings and, if asked, the vault; never the Kerberos tickets.
//!
//! What is written there is sealed (XChaCha20-Poly1305) with a key derived from
//! a passphrase of the user (Argon2id), so that the service that carries the
//! files reads nothing. Nothing is merged: each computer remembers what it saw
//! last, and a file changed on one side only is carried over; changed on both,
//! it is left for the user to choose. The file replaced is always kept beside
//! the new one. A file of the folder this version cannot read, as a newer one
//! may write, is neither received nor written over.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use data_encoding::{BASE64, HEXLOWER};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    files,
    inventory::Organisation,
    settings::Settings,
    snippets::Snippets,
    ssh::Secret,
    vault::{self, Cost, DataKey, derive},
};

const MAGIC: &[u8; 8] = b"SGKSYNC1";
const NONCE: usize = 24;
const SALT: usize = 16;
const KEY: usize = 32;
/// The largest file read, in bytes; a vault or an inventory is far smaller.
const LARGEST: u64 = 64 * 1024 * 1024;
/// Fewest characters of the passphrase.
const SHORTEST: usize = 8;
const HEADER: &str = "sync.toml";
const CHECK: &[u8] = b"sgkterm-sync";

/// A kind of file that travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dataset {
    /// The folders and servers.
    Inventory,
    /// The snippets.
    Snippets,
    /// The settings.
    Settings,
    /// The vault, as it is: already sealed by its master password.
    Vault,
    /// The Kerberos configuration; each computer agrees to it before use.
    Kerberos,
}

impl Dataset {
    /// Every kind, in the order they are told.
    pub const ALL: [Self; 5] = [
        Self::Inventory,
        Self::Snippets,
        Self::Settings,
        Self::Vault,
        Self::Kerberos,
    ];

    /// Its name, in the state and in the name of its file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Inventory => "inventory",
            Self::Snippets => "snippets",
            Self::Settings => "settings",
            Self::Vault => "vault",
            Self::Kerberos => "kerberos",
        }
    }

    fn file(self) -> String {
        format!("{}.sgksync", self.name())
    }

    /// The name of the file this kind is, among the files of SGKterm.
    pub fn local_file(self) -> &'static str {
        match self {
            Self::Inventory => "organisation.toml",
            Self::Snippets => "snippets.toml",
            Self::Settings => "settings.toml",
            Self::Vault => "vault.toml",
            Self::Kerberos => crate::kerberos_config::SHARED,
        }
    }

    /// Whether this version reads `bytes` as a file of this kind.
    fn readable(self, bytes: &[u8]) -> bool {
        // The Kerberos configuration is agreed to by the user before use.
        if self == Self::Kerberos {
            return true;
        }
        std::str::from_utf8(bytes).is_ok_and(|text| match self {
            Self::Inventory => Organisation::parse(text).is_ok(),
            Self::Snippets => Snippets::parse(text).is_ok(),
            Self::Settings => Settings::parse(text).is_ok(),
            Self::Vault => vault::readable(text),
            Self::Kerberos => true,
        })
    }

    /// What a sealed file is bound to: no file may take the place of another.
    fn context(self) -> Vec<u8> {
        format!("sgkterm-sync/1/{}", self.name()).into_bytes()
    }
}

/// Why synchronising failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// The folder holds nothing of SGKterm yet.
    NotSet,
    /// The folder already holds a synchronisation.
    AlreadySet,
    /// The passphrase is not that of the folder.
    WrongPassphrase,
    /// The passphrase is too short.
    TooShort,
    /// A file is not what a computer of SGKterm wrote: changed, cut, moved or
    /// unreasonable.
    Tampered,
    /// A conflict was left undecided.
    Undecided,
    /// The two passphrases typed differ.
    Mismatch,
    /// The shared folder is not a folder.
    NoFolder,
    /// The system refused.
    Io(String),
}

impl fmt::Display for SyncError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSet => out.write_str("nothing is synchronised in this folder yet"),
            Self::AlreadySet => out.write_str("this folder is already synchronised"),
            Self::WrongPassphrase => out.write_str("wrong passphrase"),
            Self::TooShort => write!(out, "a passphrase has at least {SHORTEST} characters"),
            Self::Tampered => out.write_str("a file of the folder was changed or is not ours"),
            Self::Mismatch => out.write_str("the two passphrases differ"),
            Self::NoFolder => out.write_str("the shared folder does not exist"),
            Self::Undecided => out.write_str("a file changed on both sides needs a choice"),
            Self::Io(why) => out.write_str(why),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<io::Error> for SyncError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// What the file of the header says.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u32,
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
    salt: String,
    nonce: String,
    check: String,
}

impl Header {
    fn cost(&self) -> Cost {
        Cost {
            memory_kib: self.memory_kib,
            iterations: self.iterations,
            lanes: self.lanes,
        }
    }
}

/// A shared folder, opened with its passphrase.
pub struct Folder {
    path: PathBuf,
    key: DataKey,
}

fn cipher(key: &[u8; KEY]) -> Result<XChaCha20Poly1305, SyncError> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|error| SyncError::Io(error.to_string()))
}

fn random<const N: usize>() -> Result<[u8; N], SyncError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| SyncError::Io(error.to_string()))?;
    Ok(bytes)
}

fn seal(key: &[u8; KEY], data: &[u8], context: &[u8]) -> Result<([u8; NONCE], Vec<u8>), SyncError> {
    let nonce = random::<NONCE>()?;
    let payload = Payload {
        msg: data,
        aad: context,
    };
    let sealed = cipher(key)?
        .encrypt(&XNonce::from(nonce), payload)
        .map_err(|_| SyncError::Tampered)?;
    Ok((nonce, sealed))
}

fn unseal(
    key: &[u8; KEY],
    nonce: &[u8; NONCE],
    data: &[u8],
    context: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let payload = Payload {
        msg: data,
        aad: context,
    };
    cipher(key)
        .ok()?
        .decrypt(&XNonce::from(*nonce), payload)
        .ok()
        .map(Zeroizing::new)
}

impl Folder {
    /// Sets a folder up for synchronising, sealed by `passphrase`.
    pub fn create(path: &Path, passphrase: &Secret, cost: Cost) -> Result<Self, SyncError> {
        if passphrase.expose().chars().count() < SHORTEST {
            return Err(SyncError::TooShort);
        }
        if path.join(HEADER).exists() {
            return Err(SyncError::AlreadySet);
        }
        if !cost.is_reasonable() {
            return Err(SyncError::Tampered);
        }
        let salt = random::<SALT>()?;
        let key = derive(passphrase, &salt, cost).map_err(|_| SyncError::Tampered)?;
        let (nonce, check) = seal(&key, CHECK, b"sgkterm-sync/check")?;
        let header = Header {
            version: 1,
            memory_kib: cost.memory_kib,
            iterations: cost.iterations,
            lanes: cost.lanes,
            salt: BASE64.encode(&salt),
            nonce: BASE64.encode(&nonce),
            check: BASE64.encode(&check),
        };
        let text = toml::to_string(&header).map_err(|error| SyncError::Io(error.to_string()))?;
        files::replace(&path.join(HEADER), text.as_bytes())?;
        Ok(Self {
            path: path.to_owned(),
            key,
        })
    }

    /// Opens a folder set up before. Takes a noticeable time.
    pub fn open(path: &Path, passphrase: &Secret) -> Result<Self, SyncError> {
        Self::unlock(path, |salt, cost| {
            derive(passphrase, salt, cost).map_err(|_| SyncError::Tampered)
        })
    }

    /// Opens a folder with the key [`Prepared::keep_key`] kept. A passphrase
    /// changed since is [`SyncError::WrongPassphrase`].
    fn with_key(path: &Path, key: &str) -> Result<Self, SyncError> {
        let bytes = Zeroizing::new(
            BASE64
                .decode(key.as_bytes())
                .map_err(|_| SyncError::Tampered)?,
        );
        let bytes: [u8; KEY] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| SyncError::Tampered)?;
        Self::unlock(path, |_, _| Ok(Zeroizing::new(bytes)))
    }

    fn unlock(
        path: &Path,
        key_of: impl FnOnce(&[u8], Cost) -> Result<DataKey, SyncError>,
    ) -> Result<Self, SyncError> {
        let text = match fs::read_to_string(path.join(HEADER)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(SyncError::NotSet),
            Err(error) => return Err(error.into()),
        };
        let header: Header = toml::from_str(&text).map_err(|_| SyncError::Tampered)?;
        let decode = |text: &str| {
            BASE64
                .decode(text.as_bytes())
                .map_err(|_| SyncError::Tampered)
        };
        if header.version != 1 || !header.cost().is_reasonable() {
            return Err(SyncError::Tampered);
        }
        let salt = decode(&header.salt)?;
        let nonce: [u8; NONCE] = decode(&header.nonce)?
            .try_into()
            .map_err(|_| SyncError::Tampered)?;
        let check = decode(&header.check)?;
        let key = key_of(&salt, header.cost())?;
        match unseal(&key, &nonce, &check, b"sgkterm-sync/check") {
            Some(found) if found.as_slice() == CHECK => Ok(Self {
                path: path.to_owned(),
                key,
            }),
            _ => Err(SyncError::WrongPassphrase),
        }
    }

    fn file(&self, dataset: Dataset) -> PathBuf {
        self.path.join(dataset.file())
    }

    /// The bytes of a sealed file, if there is one.
    fn sealed(&self, dataset: Dataset) -> Result<Option<Vec<u8>>, SyncError> {
        let file = match fs::File::open(self.file(dataset)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if file.metadata()?.len() > LARGEST {
            return Err(SyncError::Tampered);
        }
        let mut bytes = Vec::new();
        file.take(LARGEST).read_to_end(&mut bytes)?;
        if bytes.len() < MAGIC.len() + NONCE || !bytes.starts_with(MAGIC) {
            return Err(SyncError::Tampered);
        }
        Ok(Some(bytes))
    }

    /// Which writing of a file is there: told by its nonce, which every writing
    /// changes. `None` when there is no file.
    pub fn revision(&self, dataset: Dataset) -> Result<Option<String>, SyncError> {
        Ok(self
            .sealed(dataset)?
            .map(|bytes| HEXLOWER.encode(&bytes[MAGIC.len()..MAGIC.len() + NONCE])))
    }

    /// What a file holds, opened. `None` when there is no file.
    pub fn read(&self, dataset: Dataset) -> Result<Option<Zeroizing<Vec<u8>>>, SyncError> {
        let Some(bytes) = self.sealed(dataset)? else {
            return Ok(None);
        };
        let rest = &bytes[MAGIC.len()..];
        let (nonce, data) = rest.split_at(NONCE);
        let nonce: [u8; NONCE] = nonce.try_into().map_err(|_| SyncError::Tampered)?;
        unseal(&self.key, &nonce, data, &dataset.context())
            .map(Some)
            .ok_or(SyncError::Tampered)
    }

    /// Seals `bytes` into the file of a kind, keeping the one it replaces
    /// beside it as `….before`. Gives the revision written.
    pub fn write(&self, dataset: Dataset, bytes: &[u8]) -> Result<String, SyncError> {
        let (nonce, sealed) = seal(&self.key, bytes, &dataset.context())?;
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&nonce);
        file.extend_from_slice(&sealed);
        let path = self.file(dataset);
        if path.exists() {
            let mut before = path.clone().into_os_string();
            before.push(".before");
            let kept = fs::read(&path)?;
            files::replace(Path::new(&before), &kept)?;
        }
        files::replace(&path, &file)?;
        Ok(HEXLOWER.encode(&nonce))
    }
}

/// What to do with a kind of file to make both sides alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// They are alike, or neither exists.
    Nothing,
    /// This computer's file goes to the folder.
    Push,
    /// The folder's file comes here.
    Pull,
    /// Both changed since they were alike: the user chooses.
    Conflict,
    /// This version cannot read the folder's file: nothing moves until it is
    /// updated.
    Unreadable,
}

/// What a computer saw of a kind of file the last time it was alike.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seen {
    /// The revision of the folder's file.
    pub remote: String,
    /// The fingerprint of its own file.
    pub local: String,
}

/// What a computer remembers of its synchronisations; kept on this computer
/// only, never in the shared folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct State {
    seen: BTreeMap<String, Seen>,
}

impl State {
    /// Remembers that the file of a kind, written as `remote`, holds `local`
    /// here.
    pub fn record(&mut self, dataset: Dataset, remote: &str, local: &[u8]) {
        self.seen.insert(
            dataset.name().to_owned(),
            Seen {
                remote: remote.to_owned(),
                local: fingerprint(local),
            },
        );
    }

    /// Reads what was written by [`render`](Self::render).
    pub fn parse(text: &str) -> Result<Self, SyncError> {
        toml::from_str(text).map_err(|_| SyncError::Tampered)
    }

    /// The text to keep.
    pub fn render(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }
}

/// A short mark of a content, to tell that it changed. It is no protection.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}-{}", bytes.len())
}

/// What to do about a kind of file, given what this computer has of it.
pub fn plan(
    folder: &Folder,
    state: &State,
    dataset: Dataset,
    local: Option<&[u8]>,
) -> Result<Action, SyncError> {
    let remote = folder.revision(dataset)?;
    let (local, remote) = match (local, remote) {
        (None, None) => return Ok(Action::Nothing),
        (Some(_), None) => return Ok(Action::Push),
        (None, Some(_)) => return Ok(Action::Pull),
        (Some(local), Some(remote)) => (local, remote),
    };
    let seen = state.seen.get(dataset.name());
    let local_changed = seen.is_none_or(|seen| seen.local != fingerprint(local));
    let remote_changed = seen.is_none_or(|seen| seen.remote != remote);
    Ok(match (local_changed, remote_changed) {
        (false, false) => Action::Nothing,
        (true, false) => Action::Push,
        (false, true) => Action::Pull,
        (true, true) => {
            let alike = folder
                .read(dataset)?
                .is_some_and(|theirs| theirs.as_slice() == local);
            if alike {
                Action::Nothing
            } else {
                Action::Conflict
            }
        }
    })
}

/// What carrying a file over leaves to do here.
#[derive(Debug, PartialEq, Eq)]
pub enum Carried {
    /// Nothing more.
    Done,
    /// The folder's file is to replace this computer's: write `bytes` here, keep
    /// the file replaced, then [`State::record`] them with `revision`. Recording
    /// before the writing succeeded would let the old file overwrite the new
    /// one next time.
    Received {
        /// What the folder holds.
        bytes: Zeroizing<Vec<u8>>,
        /// Its revision.
        revision: String,
    },
}

/// Does what [`plan`] said, or what the user chose where it said
/// [`Action::Conflict`]: [`Action::Push`] keeps this computer's file,
/// [`Action::Pull`] takes the folder's. Sending is recorded at once.
pub fn carry(
    folder: &Folder,
    state: &mut State,
    dataset: Dataset,
    action: Action,
    local: Option<&[u8]>,
) -> Result<Carried, SyncError> {
    match action {
        Action::Nothing => {
            if let (Some(local), Some(remote)) = (local, folder.revision(dataset)?) {
                state.record(dataset, &remote, local);
            }
            Ok(Carried::Done)
        }
        Action::Push => {
            let local = local.ok_or(SyncError::Undecided)?;
            let revision = folder.write(dataset, local)?;
            state.record(dataset, &revision, local);
            Ok(Carried::Done)
        }
        Action::Pull => {
            let revision = folder.revision(dataset)?.ok_or(SyncError::Undecided)?;
            let bytes = folder.read(dataset)?.ok_or(SyncError::Undecided)?;
            Ok(Carried::Received { bytes, revision })
        }
        Action::Conflict => Err(SyncError::Undecided),
        Action::Unreadable => Ok(Carried::Done),
    }
}

/// The key of the shared folder, as kept on this computer. Never told.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
struct KeptKey(String);

impl fmt::Debug for KeptKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("KeptKey(…)")
    }
}

/// What this computer keeps of its synchronisation, apart from the shared
/// folder: where it is, whether the vault travels, what was seen last and, when
/// it synchronises by itself, the key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Device {
    /// The shared folder.
    pub folder: String,
    /// Whether the vault travels too.
    pub vault: bool,
    /// The key, kept only to synchronise without asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<KeptKey>,
    /// What was seen last.
    pub state: State,
}

impl Device {
    /// Whether this computer synchronises by itself.
    pub fn automatic(&self) -> bool {
        self.key.is_some()
    }

    /// Reads the file; its absence gives nothing set.
    pub fn load(file: &Path) -> Result<Self, SyncError> {
        match fs::read_to_string(file) {
            Ok(text) => toml::from_str(&text).map_err(|_| SyncError::Tampered),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    /// Writes the file, for its owner alone.
    pub fn save(&self, file: &Path) -> Result<(), SyncError> {
        let text = toml::to_string(self).map_err(|error| SyncError::Io(error.to_string()))?;
        files::replace(file, text.as_bytes())?;
        Ok(())
    }
}

/// Puts what came from the folder in place of a file of this computer, which
/// is kept beside it as `….before-sync`.
pub fn install(file: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    if file.exists() {
        let mut before = file.to_owned().into_os_string();
        before.push(".before-sync");
        files::replace(Path::new(&before), &fs::read(file)?)?;
    }
    files::replace(file, bytes)?;
    Ok(())
}

/// What the user chose for the files changed on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// The files of this computer replace those of the folder.
    KeepMine,
    /// The files of the folder replace those of this computer.
    TakeTheirs,
}

/// What became of a kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Both sides were alike, or neither had it.
    Alike,
    /// It went to the folder.
    Sent,
    /// It came from the folder.
    Received,
    /// It went to the folder, as the user chose.
    SentOnChoice,
    /// It came from the folder, as the user chose.
    ReceivedOnChoice,
    /// This version cannot read the folder's file: both were left as they are.
    Unreadable,
}

/// A synchronisation that knows what it would do, and has done nothing yet.
pub struct Prepared {
    folder: Folder,
    device: Device,
    locals: BTreeMap<Dataset, Vec<u8>>,
    /// What to do with each kind that travels.
    pub plan: Vec<(Dataset, Action)>,
}

impl Prepared {
    /// Keeps the key of the folder on this computer once [`finish`] is done,
    /// to synchronise without asking; or forgets it.
    pub fn keep_key(&mut self, keep: bool) {
        self.device.key = keep.then(|| KeptKey(BASE64.encode(self.folder.key.as_slice())));
    }

    /// The kinds changed on both sides, which only the user can decide.
    pub fn conflicts(&self) -> Vec<Dataset> {
        self.plan
            .iter()
            .filter(|(_, action)| *action == Action::Conflict)
            .map(|(dataset, _)| *dataset)
            .collect()
    }
}

/// Looks at what a synchronisation would do. `own` is the folder of the files of
/// this computer. The folder is set up on the first time, which needs the
/// passphrase twice. Nothing is changed here or there except that set-up.
/// Takes a noticeable time.
pub fn prepare(
    own: &Path,
    shared: &str,
    passphrase: &Secret,
    confirm: &Secret,
    vault: bool,
    cost: Cost,
) -> Result<Prepared, SyncError> {
    let shared = Path::new(shared.trim());
    if shared.as_os_str().is_empty() || !shared.is_dir() {
        return Err(SyncError::NoFolder);
    }
    let folder = match Folder::open(shared, passphrase) {
        Err(SyncError::NotSet) => {
            if passphrase != confirm {
                return Err(SyncError::Mismatch);
            }
            Folder::create(shared, passphrase, cost)?
        }
        other => other?,
    };
    let mut device = Device::load(&own.join(DEVICE))?;
    let chosen = shared.display().to_string();
    if device.folder != chosen {
        // What was seen of another folder says nothing of this one.
        device.state = State::default();
    }
    device.folder = chosen;
    device.vault = vault;
    look(own, folder, device)
}

/// Looks at what a synchronisation would do with the key kept on this computer.
/// [`SyncError::NotSet`] when none is kept.
pub fn prepare_kept(own: &Path) -> Result<Prepared, SyncError> {
    let device = Device::load(&own.join(DEVICE))?;
    let Some(KeptKey(key)) = &device.key else {
        return Err(SyncError::NotSet);
    };
    let shared = Path::new(&device.folder);
    if !shared.is_dir() {
        return Err(SyncError::NoFolder);
    }
    let folder = Folder::with_key(shared, key)?;
    look(own, folder, device)
}

fn look(own: &Path, folder: Folder, device: Device) -> Result<Prepared, SyncError> {
    let vault = device.vault;
    let mut locals = BTreeMap::new();
    let mut planned = Vec::new();
    for dataset in Dataset::ALL {
        if dataset == Dataset::Vault && !vault {
            continue;
        }
        let local = read_local(&own.join(dataset.local_file()))?;
        let mut action = self::plan(&folder, &device.state, dataset, local.as_deref())?;
        // Said before any choice is asked: neither answer would be safe.
        if matches!(action, Action::Pull | Action::Conflict)
            && folder
                .read(dataset)?
                .is_some_and(|theirs| !dataset.readable(&theirs))
        {
            action = Action::Unreadable;
        }
        // Most users write no Kerberos configuration: nothing to say of it.
        if dataset == Dataset::Kerberos && local.is_none() && action == Action::Nothing {
            continue;
        }
        planned.push((dataset, action));
        if let Some(local) = local {
            locals.insert(dataset, local);
        }
    }
    Ok(Prepared {
        folder,
        device,
        locals,
        plan: planned,
    })
}

/// Forgets the key: this computer synchronises only when asked again. The
/// folder is remembered.
pub fn turn_off(own: &Path) -> Result<(), SyncError> {
    let file = own.join(DEVICE);
    let mut device = Device::load(&file)?;
    device.key = None;
    device.save(&file)
}

/// Sets the shared folder up again under another passphrase, typed twice.
/// What SGKterm wrote there is removed, so that nothing stays sealed by the old
/// one; the files of the computers are untouched and are sent again.
pub fn replace(
    shared: &str,
    passphrase: &Secret,
    confirm: &Secret,
    cost: Cost,
) -> Result<(), SyncError> {
    let shared = Path::new(shared.trim());
    if shared.as_os_str().is_empty() || !shared.is_dir() {
        return Err(SyncError::NoFolder);
    }
    if passphrase != confirm {
        return Err(SyncError::Mismatch);
    }
    if passphrase.expose().chars().count() < SHORTEST {
        return Err(SyncError::TooShort);
    }
    let mut names = vec![HEADER.to_owned()];
    for dataset in Dataset::ALL {
        names.push(dataset.file());
        names.push(format!("{}.before", dataset.file()));
    }
    for name in names {
        match fs::remove_file(shared.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Folder::create(shared, passphrase, cost).map(|_| ())
}

/// When a computer synchronises by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// Before the application reads its files: they may be replaced.
    Starting,
    /// While it runs: what it holds in memory would overwrite what arrived, so
    /// nothing is received.
    Running,
}

/// What a synchronisation done alone did, and left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Gone to the folder.
    pub sent: Vec<Dataset>,
    /// Come from the folder.
    pub received: Vec<Dataset>,
    /// To be received at the next start.
    pub waiting: Vec<Dataset>,
    /// Changed on both sides: the user chooses.
    pub conflicts: Vec<Dataset>,
    /// Written by what this version cannot read: it is to be updated.
    pub unreadable: Vec<Dataset>,
}

/// Synchronises with the kept key all that needs no choice.
pub fn pass_over(own: &Path, moment: Moment) -> Result<Outcome, SyncError> {
    let mut prepared = prepare_kept(own)?;
    let mut outcome = Outcome::default();
    prepared.plan.retain(|(dataset, action)| match action {
        Action::Conflict => {
            outcome.conflicts.push(*dataset);
            false
        }
        Action::Unreadable => {
            outcome.unreadable.push(*dataset);
            false
        }
        Action::Pull if moment == Moment::Running => {
            outcome.waiting.push(*dataset);
            false
        }
        _ => true,
    });
    let before = Device::load(&own.join(DEVICE))?;
    for (dataset, done) in carried_out(own, &mut prepared, None)? {
        match done {
            Done::Sent => outcome.sent.push(dataset),
            Done::Received => outcome.received.push(dataset),
            Done::Unreadable => outcome.unreadable.push(dataset),
            _ => {}
        }
    }
    // Written only when it changed: this runs every few seconds.
    if prepared.device != before {
        prepared.device.save(&own.join(DEVICE))?;
    }
    Ok(outcome)
}

fn read_local(file: &Path) -> Result<Option<Vec<u8>>, SyncError> {
    match fs::metadata(file) {
        Ok(found) if found.len() > LARGEST => Err(SyncError::Tampered),
        Ok(_) => Ok(Some(fs::read(file)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The file of this computer where its memory is kept.
pub const DEVICE: &str = "sync.toml";

/// Does what a [`Prepared`] synchronisation said, with the choice of the user
/// for the conflicts, and remembers it. What replaces a file of this computer
/// is written before it is remembered.
pub fn finish(
    own: &Path,
    mut prepared: Prepared,
    choice: Option<Resolution>,
) -> Result<Vec<(Dataset, Done)>, SyncError> {
    let done = carried_out(own, &mut prepared, choice)?;
    prepared.device.save(&own.join(DEVICE))?;
    Ok(done)
}

fn carried_out(
    own: &Path,
    prepared: &mut Prepared,
    choice: Option<Resolution>,
) -> Result<Vec<(Dataset, Done)>, SyncError> {
    let mut done = Vec::new();
    let plan = std::mem::take(&mut prepared.plan);
    for (dataset, action) in plan {
        let (action, chosen) = match (action, choice) {
            (Action::Conflict, Some(Resolution::KeepMine)) => (Action::Push, true),
            (Action::Conflict, Some(Resolution::TakeTheirs)) => (Action::Pull, true),
            (action, _) => (action, false),
        };
        let local = prepared.locals.get(&dataset).map(Vec::as_slice);
        let carried = carry(
            &prepared.folder,
            &mut prepared.device.state,
            dataset,
            action,
            local,
        )?;
        if let Carried::Received { bytes, revision } = carried {
            // The folder may have changed since it was looked at.
            if !dataset.readable(&bytes) {
                done.push((dataset, Done::Unreadable));
                continue;
            }
            install(&own.join(dataset.local_file()), &bytes)?;
            prepared.device.state.record(dataset, &revision, &bytes);
        }
        done.push((
            dataset,
            match (action, chosen) {
                (Action::Nothing, _) => Done::Alike,
                (Action::Push, false) => Done::Sent,
                (Action::Push, true) => Done::SentOnChoice,
                (Action::Pull, false) => Done::Received,
                (Action::Pull, true) => Done::ReceivedOnChoice,
                (Action::Conflict, _) => return Err(SyncError::Undecided),
                (Action::Unreadable, _) => Done::Unreadable,
            },
        ));
    }
    Ok(done)
}
