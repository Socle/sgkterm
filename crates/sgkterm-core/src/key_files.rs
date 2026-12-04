// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The private keys of the user: listing them and creating new ones.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use russh::keys::{self, Algorithm, HashAlg, PrivateKey, PublicKey, ssh_key::LineEnding};

use crate::ssh::{Secret, printable};

/// A key file is a few kilobytes.
const LARGEST: u64 = 64 * 1024;

/// A private key of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    /// The file of the private key.
    pub file: PathBuf,
    /// Its algorithm.
    pub algorithm: String,
    /// SHA-256 fingerprint.
    pub fingerprint: String,
    /// Comment of the key.
    pub comment: String,
    /// Whether a passphrase protects it.
    pub encrypted: bool,
    /// The line to give to servers.
    pub public: String,
}

/// Why a key was not created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// The name cannot name a key file.
    Name,
    /// A file of that name exists.
    Exists,
    /// The key could not be made or written.
    Failed(String),
}

fn public_file(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".pub");
    name.into()
}

fn info(file: &Path, public: &PublicKey, encrypted: bool) -> Option<KeyInfo> {
    Some(KeyInfo {
        file: file.to_path_buf(),
        algorithm: public.algorithm().to_string(),
        fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        comment: printable(public.comment().as_ref()),
        encrypted,
        public: public.to_openssh().ok()?,
    })
}

/// Reads a file as a private key, without any passphrase.
fn read(file: &Path) -> Option<KeyInfo> {
    let metadata = fs::metadata(file).ok()?;
    if !metadata.is_file() || metadata.len() > LARGEST {
        return None;
    }
    let text = zeroize::Zeroizing::new(fs::read_to_string(file).ok()?);
    let (own, encrypted) = match PrivateKey::from_openssh(text.as_str()) {
        Ok(key) => (Some(key.public_key().clone()), key.is_encrypted()),
        // Older formats hide even the public part behind the passphrase.
        Err(_) => match keys::decode_secret_key(&text, None) {
            Ok(key) => (Some(key.public_key().clone()), false),
            Err(keys::Error::KeyIsEncrypted) => (None, true),
            Err(_) => return None,
        },
    };
    // The public file carries the comment the user may have changed.
    let beside = keys::load_public_key(public_file(file))
        .ok()
        .filter(|beside| {
            own.as_ref()
                .is_none_or(|own| own.key_data() == beside.key_data())
        });
    info(file, &beside.or(own)?, encrypted)
}

/// The private keys of a folder, by file name.
pub fn list(folder: &Path) -> Vec<KeyInfo> {
    let mut found: Vec<KeyInfo> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_none_or(|extension| extension != "pub"))
        .filter_map(|path| read(&path))
        .collect();
    found.sort_by(|a, b| a.file.cmp(&b.file));
    found
}

fn is_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.starts_with('.')
        && !name.ends_with(".pub")
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control())
}

/// Writes a file that must not exist yet.
fn create(file: &Path, content: &[u8], mode: u32) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    options.open(file)?.write_all(content)
}

/// Creates an Ed25519 key in a folder, and its public file. Nothing is ever
/// replaced.
pub fn generate(
    folder: &Path,
    name: &str,
    comment: &str,
    passphrase: Option<&Secret>,
) -> Result<KeyInfo, KeyError> {
    if !is_file_name(name) {
        return Err(KeyError::Name);
    }
    let file = folder.join(name);
    let beside = public_file(&file);
    if file.symlink_metadata().is_ok() || beside.symlink_metadata().is_ok() {
        return Err(KeyError::Exists);
    }
    let failed = |error: &dyn std::fmt::Display| KeyError::Failed(error.to_string());

    let mut key =
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).map_err(|error| failed(&error))?;
    key.set_comment(printable(comment));
    let public = key.public_key().clone();
    let passphrase = passphrase.filter(|passphrase| !passphrase.expose().is_empty());
    if let Some(passphrase) = passphrase {
        key = key
            .encrypt(&mut rand::rng(), passphrase.expose())
            .map_err(|error| failed(&error))?;
    }
    let private = key
        .to_openssh(LineEnding::LF)
        .map_err(|error| failed(&error))?;
    let public_line = public.to_openssh().map_err(|error| failed(&error))?;

    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder).map_err(|error| failed(&error))?;
    create(&file, private.as_bytes(), 0o600).map_err(|error| failed(&error))?;
    if let Err(error) = create(&beside, format!("{public_line}\n").as_bytes(), 0o644) {
        // Half a key is no key.
        let _ = fs::remove_file(&file);
        return Err(failed(&error));
    }
    info(&file, &public, passphrase.is_some())
        .ok_or_else(|| KeyError::Failed("the key cannot be shown".to_owned()))
}
