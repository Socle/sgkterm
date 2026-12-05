// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The password prompts of `sudo` and `su`, and no other.
//!
//! SGKterm is no password manager: it knows these two prompts, in the
//! languages it is written in, and offers the kept password at them. It never
//! sends it alone: the user validates each time. A program of the server can
//! write the same words, which is why the offer says whose password it is and
//! waits for the user.

use crate::{
    ssh::Hop,
    vault::{SecretId, VaultState},
};

/// The longest line taken for a prompt, in characters.
const LONGEST: usize = 120;
/// What opens a prompt of `sudo`, and one of `sudo-rs`.
const SUDO: [&str; 2] = ["[sudo] ", "[sudo: authenticate] "];
/// What stands before the colon of the bare prompt of `su`, lower case.
const BARE: [&str; 8] = [
    "password",
    "mot de passe",
    "passwort",
    "contraseña",
    "contrasena",
    "senha",
    "palavra-passe",
    "パスワード",
];

/// Who asks for the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// `sudo`, which asks for the password of the account.
    Sudo,
    /// `su`, taken to ask for that of `root`.
    Su,
}

/// Which prompt a line, the one the cursor ends, is. The line must be the
/// prompt and nothing else: no text before it, none typed after it.
pub fn recognise(line: &str) -> Option<Asker> {
    if line.chars().count() > LONGEST || line.chars().any(char::is_control) {
        return None;
    }
    // Any space: French typography puts no-break ones around the colon.
    let line = line.trim_end();
    let body = line.strip_suffix(':')?;
    if let Some(rest) = SUDO.iter().find_map(|opening| body.strip_prefix(opening)) {
        return (!rest.is_empty() && !rest.contains(':')).then_some(Asker::Sudo);
    }
    let word = body.trim_end().to_lowercase();
    BARE.contains(&word.as_str()).then_some(Asker::Su)
}

/// What the line over a terminal proposes at a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// Fill in the kept password.
    Fill(Asker),
    /// Open the vault, which may hold it.
    Unlock(Asker),
    /// The open vault holds none for this prompt: said, nothing proposed.
    Missing(Asker),
}

/// What to propose, given the state of the vault and whether it holds a password
/// for this prompt. Nothing here opens or sends anything.
pub fn offer(asker: Asker, vault: VaultState, kept: bool) -> Option<Offer> {
    match vault {
        VaultState::Open if kept => Some(Offer::Fill(asker)),
        VaultState::Open => Some(Offer::Missing(asker)),
        VaultState::Locked => Some(Offer::Unlock(asker)),
        VaultState::Absent => None,
    }
}

/// The synchronized panes a single validation fills, each with its own
/// password: those whose line proposes it, and no other.
pub fn to_fill<K>(panes: impl IntoIterator<Item = (K, Option<Offer>)>) -> Vec<K> {
    panes
        .into_iter()
        .filter_map(|(pane, offer)| matches!(offer, Some(Offer::Fill(_))).then_some(pane))
        .collect()
}

/// The secrets that may be offered at a prompt, the first one kept winning. For
/// `sudo`: the password of the account of the session, then those of the server
/// and of its folders, then the one of its user name on any server. For `su`: that of `root` at the same server.
pub fn secret_ids(asker: Asker, hop: &Hop) -> Vec<SecretId> {
    match asker {
        Asker::Sudo => {
            let mut ids = vec![SecretId::Password(hop.account())];
            ids.extend(hop.shared.iter().cloned());
            ids.push(SecretId::Sudo(hop.user.clone()));
            ids
        }
        Asker::Su => vec![SecretId::Password(format!("root@{}", hop.address))],
    }
}
