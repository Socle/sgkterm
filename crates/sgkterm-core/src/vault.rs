// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The vault: the secrets of the user, sealed in one file.
//!
//! A random data key seals the secrets (XChaCha20-Poly1305). That key is itself
//! sealed by a key derived from the master password (Argon2id), so that other
//! ways of opening the vault can seal the same data key.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{files, ssh::Secret};

const VERSION: u32 = 1;
/// The version of a file holding the `sudo` password of an account name.
const WITH_SUDO: u32 = 2;
/// Fewest characters of a master password.
const SHORTEST: usize = 8;
/// A vault holds short secrets: a larger file is something else.
const LARGEST: u64 = 4 * 1024 * 1024;
const KEY: usize = 32;
const SALT: usize = 16;
const NONCE: usize = 24;

pub(crate) type DataKey = Zeroizing<[u8; KEY]>;

/// What identifies a secret.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SecretId {
    /// The password of `account@server`.
    Password(String),
    /// The passphrase of a private key file.
    Passphrase(PathBuf),
    /// The password of a Kerberos account.
    Kerberos(String),
    /// The password `sudo` asks of an account name, on any server that has none
    /// of its own. Never offered to a server to log in.
    Sudo(String),
    /// The password of an account name on the servers of a folder, or on one
    /// server of the inventory, however it is reached.
    Inventory {
        /// `folder:` and its number, `manual:` and the number of a server, or
        /// `name:` and the full name of a discovered one.
        place: String,
        /// The account name.
        account: String,
    },
}

/// Whether the vault can give secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultState {
    /// No vault was created.
    Absent,
    /// The vault waits for the user to open it.
    Locked,
    /// Secrets can be read and written.
    Open,
}

/// Why the vault did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    /// No vault was created.
    Absent,
    /// A vault already exists.
    Exists,
    /// The vault is not open.
    Locked,
    /// The master password is too short.
    TooShort,
    /// The password does not open the vault.
    WrongPassword,
    /// The file is damaged.
    Corrupt,
    /// The file comes from a newer version.
    Unsupported,
    /// The file cannot be read or written.
    File(String),
    /// The computer could not protect the key of the vault.
    Device(String),
}

/// What deriving a key from the master password costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    /// Memory, in KiB.
    pub memory_kib: u32,
    /// Passes over that memory.
    pub iterations: u32,
    /// Independent lanes.
    pub lanes: u32,
}

impl Default for Cost {
    /// The second recommended choice of RFC 9106.
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            lanes: 4,
        }
    }
}

impl Cost {
    /// Whether a file may ask for this cost: more would exhaust the computer.
    pub(crate) fn is_reasonable(self) -> bool {
        (1..=16).contains(&self.lanes)
            && (1..=16).contains(&self.iterations)
            && (8 * self.lanes..=1024 * 1024).contains(&self.memory_kib)
    }
}

/// The data key sealed by the master password.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ByPassword {
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
    salt: String,
    nonce: String,
    sealed_key: String,
}

impl ByPassword {
    fn cost(&self) -> Cost {
        Cost {
            memory_kib: self.memory_kib,
            iterations: self.iterations,
            lanes: self.lanes,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    nonce: String,
    data: String,
}

/// The data key sealed by the computer, in a form only it understands.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ByDevice {
    sealed_by_device: String,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    password: ByPassword,
    #[serde(skip_serializing_if = "Option::is_none")]
    device: Option<ByDevice>,
    secrets: Sealed,
}

/// Reads what the file of a vault holds, without opening it.
fn parse(content: &str) -> Result<Stored, VaultError> {
    let table: toml::Table = toml::from_str(content).map_err(|_| VaultError::Corrupt)?;
    match table.get("version").and_then(toml::Value::as_integer) {
        Some(version) if [VERSION, WITH_SUDO].map(i64::from).contains(&version) => {}
        Some(_) => return Err(VaultError::Unsupported),
        None => return Err(VaultError::Corrupt),
    }
    toml::from_str(content).map_err(|_| VaultError::Corrupt)
}

/// Whether this version reads `content` as the file of a vault.
pub(crate) fn readable(content: &str) -> bool {
    parse(content).is_ok()
}

#[derive(Clone)]
struct Open {
    key: DataKey,
    header: ByPassword,
    device: Option<ByDevice>,
    secrets: BTreeMap<SecretId, Secret>,
}

impl Open {
    /// A new vault holding nothing, whose data key is drawn now and sealed by a
    /// password. Takes a noticeable time.
    fn empty(password: &Secret, cost: Cost) -> Result<Self, VaultError> {
        if is_too_short(password) {
            return Err(VaultError::TooShort);
        }
        if !cost.is_reasonable() {
            return Err(VaultError::Corrupt);
        }
        let key: DataKey = Zeroizing::new(random()?);
        let salt = random::<SALT>()?;
        let wrapping = derive(password, &salt, cost)?;
        let sealed = seal(&wrapping, key.as_slice(), &key_context(cost))?;
        Ok(Self {
            key,
            header: ByPassword {
                memory_kib: cost.memory_kib,
                iterations: cost.iterations,
                lanes: cost.lanes,
                salt: BASE64.encode(&salt),
                nonce: sealed.nonce,
                sealed_key: sealed.data,
            },
            device: None,
            secrets: BTreeMap::new(),
        })
    }
}

/// The vault of a file, locked until opened.
pub struct Vault {
    file: PathBuf,
    open: Option<Open>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Vault")
            .field("file", &self.file)
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

fn failed(error: impl fmt::Display) -> VaultError {
    VaultError::File(error.to_string())
}

fn random<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

fn decode(text: &str) -> Result<Vec<u8>, VaultError> {
    BASE64
        .decode(text.as_bytes())
        .map_err(|_| VaultError::Corrupt)
}

fn cipher(key: &[u8; KEY]) -> Result<XChaCha20Poly1305, VaultError> {
    XChaCha20Poly1305::new_from_slice(key).map_err(failed)
}

/// Seals data, bound to `context`, under a new nonce.
fn seal(key: &[u8; KEY], data: &[u8], context: &[u8]) -> Result<Sealed, VaultError> {
    let nonce = random::<NONCE>()?;
    let payload = Payload {
        msg: data,
        aad: context,
    };
    let sealed = cipher(key)?
        .encrypt(&XNonce::from(nonce), payload)
        .map_err(|_| VaultError::Corrupt)?;
    Ok(Sealed {
        nonce: BASE64.encode(&nonce),
        data: BASE64.encode(&sealed),
    })
}

/// Opens data sealed by [`seal`]; `None` when the key or the data is wrong.
fn unseal(key: &[u8; KEY], nonce: &str, data: &str, context: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let nonce: [u8; NONCE] = decode(nonce).ok()?.try_into().ok()?;
    let data = decode(data).ok()?;
    let payload = Payload {
        msg: &data,
        aad: context,
    };
    cipher(key)
        .ok()?
        .decrypt(&XNonce::from(nonce), payload)
        .ok()
        .map(Zeroizing::new)
}

pub(crate) fn derive(password: &Secret, salt: &[u8], cost: Cost) -> Result<DataKey, VaultError> {
    let params = Params::new(cost.memory_kib, cost.iterations, cost.lanes, Some(KEY))
        .map_err(|_| VaultError::Corrupt)?;
    let mut key = Zeroizing::new([0; KEY]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.expose().as_bytes(), salt, key.as_mut_slice())
        .map_err(failed)?;
    Ok(key)
}

/// The key of the password and the data key it seals. Takes a noticeable time.
fn open_by_password(
    header: &ByPassword,
    password: &Secret,
) -> Result<(DataKey, DataKey), VaultError> {
    let cost = header.cost();
    if !cost.is_reasonable() {
        return Err(VaultError::Corrupt);
    }
    let salt = decode(&header.salt)?;
    let wrapping = derive(password, &salt, cost)?;
    let key = unseal(
        &wrapping,
        &header.nonce,
        &header.sealed_key,
        &key_context(cost),
    )
    .ok_or(VaultError::WrongPassword)?;
    let key = key.as_slice().try_into().map_err(|_| VaultError::Corrupt)?;
    Ok((wrapping, Zeroizing::new(key)))
}

fn is_too_short(password: &Secret) -> bool {
    password.expose().chars().count() < SHORTEST
}

/// The version of a file holding these secrets: an earlier build says that a
/// newer one wrote what it cannot read, instead of calling it damaged.
fn version_for(secrets: &BTreeMap<SecretId, Secret>) -> u32 {
    let newer = |id| matches!(id, &SecretId::Sudo(_));
    if secrets.keys().any(newer) {
        WITH_SUDO
    } else {
        VERSION
    }
}

/// What the sealing of the data key is bound to. Every vault made is bound to
/// this text and to that of the secrets, so neither may change.
fn key_context(cost: Cost) -> Vec<u8> {
    let Cost {
        memory_kib,
        iterations,
        lanes,
    } = cost;
    format!("sgkterm vault {VERSION} password {memory_kib} {iterations} {lanes}").into_bytes()
}

fn secrets_context() -> Vec<u8> {
    format!("sgkterm vault {VERSION} secrets").into_bytes()
}

/// What is noted beside the vault.
#[derive(Serialize, Deserialize)]
struct Note {
    #[serde(default)]
    kept: Vec<Noted>,
    /// The Kerberos accounts that have a password; unknown in a note written
    /// before they were noted.
    #[serde(default)]
    kerberos: Option<Vec<String>>,
}

/// A password noted: what it is for, not what it is.
#[derive(Serialize, Deserialize)]
struct Noted {
    place: String,
    account: String,
}

/// The secrets as bytes: for each, its kind, then its name and value, each
/// preceded by its length.
fn encode(secrets: &BTreeMap<SecretId, Secret>) -> Zeroizing<Vec<u8>> {
    let size: usize = secrets
        .iter()
        .map(|(id, secret)| 9 + name(id).len() + secret.expose().len())
        .sum();
    // Sized once, so that no copy is left behind by a growth.
    let mut bytes = Zeroizing::new(Vec::with_capacity(size));
    for (id, secret) in secrets {
        bytes.push(match id {
            SecretId::Password(_) => 1,
            SecretId::Passphrase(_) => 2,
            SecretId::Kerberos(_) => 3,
            SecretId::Sudo(_) => 4,
            SecretId::Inventory { .. } => 5,
        });
        for part in [name(id).as_bytes(), secret.expose().as_bytes()] {
            // Far longer than any file the vault accepts.
            let length = u32::try_from(part.len()).unwrap_or(u32::MAX);
            bytes.extend_from_slice(&length.to_le_bytes());
            bytes.extend_from_slice(part);
        }
    }
    bytes
}

fn name(id: &SecretId) -> std::borrow::Cow<'_, str> {
    match id {
        SecretId::Password(account) | SecretId::Kerberos(account) | SecretId::Sudo(account) => {
            account.into()
        }
        SecretId::Passphrase(file) => file.to_string_lossy(),
        // An account name holds no line break.
        SecretId::Inventory { place, account } => format!("{account}\n{place}").into(),
    }
}

fn decode_secrets(mut bytes: &[u8]) -> Option<BTreeMap<SecretId, Secret>> {
    fn part<'a>(bytes: &mut &'a [u8]) -> Option<&'a str> {
        let (length, rest) = bytes.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
        let (part, rest) = rest.split_at_checked(length)?;
        *bytes = rest;
        std::str::from_utf8(part).ok()
    }

    let mut secrets = BTreeMap::new();
    while let Some((&kind, rest)) = bytes.split_first() {
        bytes = rest;
        let name = part(&mut bytes)?;
        let id = match kind {
            1 => SecretId::Password(name.to_owned()),
            2 => SecretId::Passphrase(name.into()),
            3 => SecretId::Kerberos(name.to_owned()),
            4 => SecretId::Sudo(name.to_owned()),
            5 => {
                let (account, place) = name.split_once('\n')?;
                SecretId::Inventory {
                    place: place.to_owned(),
                    account: account.to_owned(),
                }
            }
            _ => return None,
        };
        secrets.insert(id, Secret::from(part(&mut bytes)?));
    }
    Some(secrets)
}

impl Vault {
    /// The vault kept in a file, locked.
    pub fn new(file: PathBuf) -> Self {
        Self { file, open: None }
    }

    /// Whether it exists and is open.
    pub fn state(&self) -> VaultState {
        if self.open.is_some() {
            VaultState::Open
        } else {
            match fs::metadata(&self.file) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => VaultState::Absent,
                _ => VaultState::Locked,
            }
        }
    }

    /// Creates an empty vault and leaves it open.
    pub fn create(&mut self, password: &Secret, cost: Cost) -> Result<(), VaultError> {
        if self.state() != VaultState::Absent {
            return Err(VaultError::Exists);
        }
        self.start(Open::empty(password, cost)?)
    }

    /// Puts an empty vault in the place of this one, which is kept beside it in
    /// the place of any kept before: for a master password that is lost.
    pub fn replace(&mut self, password: &Secret, cost: Cost) -> Result<(), VaultError> {
        if self.state() == VaultState::Absent {
            return Err(VaultError::Absent);
        }
        let empty = Open::empty(password, cost)?;
        // Whatever the file holds, even what this version cannot read.
        let former = fs::read(&self.file).map_err(failed)?;
        files::replace(&self.beside(), &former).map_err(failed)?;
        self.start(empty)
    }

    /// The vault kept when another took its place, if there is one.
    pub fn previous(&self) -> Option<PathBuf> {
        Some(self.beside()).filter(|file| file.exists())
    }

    /// Where the one former vault is kept.
    fn beside(&self) -> PathBuf {
        self.file.with_extension("previous.toml")
    }

    /// Writes a vault and leaves it open.
    fn start(&mut self, open: Open) -> Result<(), VaultError> {
        self.write(&open)?;
        self.open = Some(open);
        Ok(())
    }

    /// Changes the master password, given the current one. The data key changes
    /// too, so that no copy of it opens what is written from now on, and no
    /// device is trusted any more. The vault stays open, or closed, as it was.
    /// Takes a noticeable time.
    pub fn change_password(&mut self, current: &Secret, new: &Secret) -> Result<(), VaultError> {
        if is_too_short(new) {
            return Err(VaultError::TooShort);
        }
        let was_open = self.open.is_some();
        self.unlock(current)?;
        let changed = self.seal_under(new);
        if !was_open {
            self.lock();
        }
        changed
    }

    /// Draws a new data key for the open vault, sealed by a password.
    fn seal_under(&mut self, password: &Secret) -> Result<(), VaultError> {
        let cost = self.open.as_ref().ok_or(VaultError::Locked)?.header.cost();
        let empty = Open::empty(password, cost)?;
        self.change_open(|open| {
            open.key = empty.key;
            open.header = empty.header;
            open.device = None;
        })
    }

    fn read(&self) -> Result<Stored, VaultError> {
        let mut content = String::new();
        fs::File::open(&self.file)
            .and_then(|file| file.take(LARGEST).read_to_string(&mut content))
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => VaultError::Absent,
                io::ErrorKind::InvalidData => VaultError::Corrupt,
                _ => failed(error),
            })?;
        parse(&content)
    }

    /// Opens the vault with the master password. Takes a noticeable time.
    pub fn unlock(&mut self, password: &Secret) -> Result<(), VaultError> {
        let stored = self.read()?;
        let cost = stored.password.cost();
        if !cost.is_reasonable() {
            return Err(VaultError::Corrupt);
        }
        let (_, key) = open_by_password(&stored.password, password)?;
        self.finish(stored, key)
    }

    /// Reads the secrets with the data key.
    fn finish(&mut self, stored: Stored, key: DataKey) -> Result<(), VaultError> {
        let secrets = unseal(
            &key,
            &stored.secrets.nonce,
            &stored.secrets.data,
            &secrets_context(),
        )
        .and_then(|bytes| decode_secrets(&bytes))
        .ok_or(VaultError::Corrupt)?;
        self.note(&secrets);
        self.open = Some(Open {
            key,
            header: stored.password,
            device: stored.device,
            secrets,
        });
        Ok(())
    }

    /// Opens the vault with its data key, as given back by a trusted device.
    pub fn unlock_with_key(&mut self, key: &[u8]) -> Result<(), VaultError> {
        let stored = self.read()?;
        let key: DataKey = Zeroizing::new(key.try_into().map_err(|_| VaultError::Corrupt)?);
        self.finish(stored, key)
    }

    /// Whether a device was trusted to open the vault.
    pub fn trusts_device(&self) -> bool {
        self.device().is_some()
    }

    /// What the trusted device must open to give back the data key.
    pub fn device_blob(&self) -> Option<Vec<u8>> {
        decode(&self.device()?.sealed_by_device).ok()
    }

    fn device(&self) -> Option<ByDevice> {
        match &self.open {
            Some(open) => open.device.clone(),
            None => self.read().ok()?.device,
        }
    }

    /// Lets a device open the vault: `seal` protects the data key and gives what
    /// to keep of it.
    pub fn trust_device(
        &mut self,
        seal: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    ) -> Result<(), VaultError> {
        let key = self.open.as_ref().ok_or(VaultError::Locked)?.key.clone();
        let sealed = seal(key.as_slice()).map_err(VaultError::Device)?;
        self.change_open(|open| {
            open.device = Some(ByDevice {
                sealed_by_device: BASE64.encode(&sealed),
            });
        })
    }

    /// Stops trusting any device, and changes the data key: the one a device was
    /// given opens nothing written from now on. The master password is needed to
    /// seal the new key. Takes a noticeable time.
    pub fn distrust_device(&mut self, password: &Secret) -> Result<(), VaultError> {
        let header = &self.open.as_ref().ok_or(VaultError::Locked)?.header;
        let (wrapping, _) = open_by_password(header, password)?;
        let key: DataKey = Zeroizing::new(random()?);
        let sealed = seal(&wrapping, key.as_slice(), &key_context(header.cost()))?;
        self.change_open(|open| {
            open.key = key;
            open.header.nonce = sealed.nonce;
            open.header.sealed_key = sealed.data;
            open.device = None;
        })
    }

    fn write(&self, open: &Open) -> Result<(), VaultError> {
        let stored = Stored {
            version: version_for(&open.secrets),
            password: open.header.clone(),
            device: open.device.clone(),
            secrets: seal(&open.key, &encode(&open.secrets), &secrets_context())?,
        };
        let content = toml::to_string(&stored).map_err(failed)?;
        files::replace(&self.file, content.as_bytes()).map_err(failed)?;
        self.note(&open.secrets);
        Ok(())
    }

    /// Where it is noted, in clear, which folders and servers have a password.
    fn places_file(&self) -> PathBuf {
        self.file.with_extension("places.toml")
    }

    /// Notes the folders, servers and accounts that have a password, none of
    /// the passwords, to be said while the vault is closed. A note that cannot
    /// be written is taken away rather than left wrong.
    fn note(&self, secrets: &BTreeMap<SecretId, Secret>) {
        let kept = secrets.keys().filter_map(|id| match id {
            SecretId::Inventory { place, account } => Some(Noted {
                place: place.clone(),
                account: account.clone(),
            }),
            _ => None,
        });
        let kerberos = secrets.keys().filter_map(|id| match id {
            SecretId::Kerberos(account) => Some(account.clone()),
            _ => None,
        });
        let note = Note {
            kept: kept.collect(),
            kerberos: Some(kerberos.collect()),
        };
        let file = self.places_file();
        let written = toml::to_string(&note)
            .ok()
            .and_then(|content| files::replace(&file, content.as_bytes()).ok());
        if written.is_none() {
            let _ = fs::remove_file(file);
        }
    }

    /// The passwords of folders and servers as last noted, readable while the
    /// vault is closed; nothing when that cannot be known, as when the vault was
    /// changed since by another hand, a synchronization for one.
    pub fn noted(&self) -> Option<Vec<SecretId>> {
        let note = self.read_note()?;
        let ids = note.kept.into_iter().map(|noted| SecretId::Inventory {
            place: noted.place,
            account: noted.account,
        });
        Some(ids.collect())
    }

    /// The Kerberos accounts that have a password, as last noted; nothing when
    /// that cannot be known.
    pub fn noted_kerberos(&self) -> Option<Vec<String>> {
        self.read_note()?.kerberos
    }

    /// What was noted beside the vault, if it is still true.
    fn read_note(&self) -> Option<Note> {
        if self.state() == VaultState::Absent {
            return Some(Note {
                kept: Vec::new(),
                kerberos: Some(Vec::new()),
            });
        }
        let changed = |file: &Path| fs::metadata(file).and_then(|m| m.modified()).ok();
        let file = self.places_file();
        if changed(&file)? < changed(&self.file)? {
            return None;
        }
        let mut content = String::new();
        let read = fs::File::open(file).ok()?;
        read.take(LARGEST).read_to_string(&mut content).ok()?;
        toml::from_str(&content).ok()
    }

    /// Closes the vault: its secrets leave memory.
    pub fn lock(&mut self) {
        self.open = None;
    }

    /// A secret, if the vault is open and holds it.
    pub fn secret(&self, id: &SecretId) -> Option<Secret> {
        self.open.as_ref()?.secrets.get(id).cloned()
    }

    /// What the open vault holds, passwords first; nothing when it is locked.
    pub fn entries(&self) -> Vec<SecretId> {
        self.open
            .as_ref()
            .map_or_else(Vec::new, |open| open.secrets.keys().cloned().collect())
    }

    /// Keeps a secret.
    pub fn remember(&mut self, id: SecretId, secret: &Secret) -> Result<(), VaultError> {
        self.change(|secrets| {
            secrets.insert(id, secret.clone());
        })
    }

    /// Drops a secret.
    pub fn forget(&mut self, id: &SecretId) -> Result<(), VaultError> {
        self.change(|secrets| {
            secrets.remove(id);
        })
    }

    /// Applies a change to the secrets and writes it.
    fn change(
        &mut self,
        change: impl FnOnce(&mut BTreeMap<SecretId, Secret>),
    ) -> Result<(), VaultError> {
        self.change_open(|open| change(&mut open.secrets))
    }

    /// Applies a change and writes it; a change that cannot be written is undone.
    fn change_open(&mut self, change: impl FnOnce(&mut Open)) -> Result<(), VaultError> {
        let mut open = self.open.take().ok_or(VaultError::Locked)?;
        let before = open.clone();
        change(&mut open);
        let written = self.write(&open);
        if written.is_err() {
            open = before;
        }
        self.open = Some(open);
        written
    }
}

/// A vault used by the interface and by connections at once.
#[derive(Debug, Clone)]
pub struct SharedVault(Arc<Mutex<Vault>>);

impl SharedVault {
    /// Shares a vault.
    pub fn new(vault: Vault) -> Self {
        Self(Arc::new(Mutex::new(vault)))
    }

    /// Acts on the vault, alone.
    pub fn with<T>(&self, act: impl FnOnce(&mut Vault) -> T) -> T {
        act(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Gap between the clocks beyond which the computer has slept.
const SLEEP: Duration = Duration::from_secs(60);

/// Decides when an open vault must close: after a time without activity, or when
/// the computer has slept.
#[derive(Debug, Clone, Copy)]
pub struct AutoLock {
    idle: Option<Duration>,
    active: Instant,
    looked: (Instant, SystemTime),
}

impl AutoLock {
    /// Locks after `idle` without activity, counted from `now`.
    pub fn new(idle: Duration, now: Instant, wall: SystemTime) -> Self {
        Self {
            idle: Some(idle),
            active: now,
            looked: (now, wall),
        }
    }

    /// Changes the time without activity after which to lock; none for never.
    /// The computer sleeping locks whatever it is.
    pub fn set_idle(&mut self, idle: Option<Duration>) {
        self.idle = idle;
    }

    /// Notes that the user did something.
    pub fn activity(&mut self, now: Instant, _wall: SystemTime) {
        self.active = now;
    }

    /// Whether to lock now. To be asked every few seconds.
    pub fn due(&mut self, now: Instant, wall: SystemTime) -> bool {
        let (then, then_wall) = std::mem::replace(&mut self.looked, (now, wall));
        let counted = now.saturating_duration_since(then);
        let passed = wall.duration_since(then_wall).unwrap_or_default();
        // The monotonic clock may stop while the computer sleeps.
        let slept = passed.saturating_sub(counted) > SLEEP;
        slept
            || self
                .idle
                .is_some_and(|idle| now.saturating_duration_since(self.active) >= idle)
    }
}
