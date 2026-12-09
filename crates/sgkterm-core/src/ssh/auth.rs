// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Proving who the user is to a server.

use std::{fs, path::Path, sync::Arc};

use russh::{
    MethodKind, MethodSet,
    client::{AuthResult, Handle, Handler, KeyboardInteractiveAuthResponse},
    keys::{
        self, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey,
        agent::{AgentIdentity, client::AgentClient},
    },
};
use tokio::{net::UnixStream, time::timeout};

use super::{
    Answer, Hop, KerberosFailure, KeyPlace, Method, Prompt, Question, Secret, SshError, SshRequest,
    Step,
    client::{Asker, delay, fingerprint},
    kerberos::{Abort, Exchange, MECHANISM},
    turns::Turn,
};
use crate::{
    session::{Progress, SessionEvent},
    vault::{SecretId, SharedVault, VaultState},
};

/// Attempts left to the user for one secret.
const ATTEMPTS: usize = 3;
/// Rounds of questions a server may ask in one attempt.
const ROUNDS: usize = 10;

/// Outcome of one method.
enum Outcome {
    Opened,
    /// Not accepted; these methods may follow.
    Next(MethodSet),
    /// Accepted, one of these methods being asked for too.
    Partial(MethodSet),
}

fn kind(method: Method) -> MethodKind {
    match method {
        Method::Kerberos => MethodKind::GssapiWithMic,
        Method::PublicKey => MethodKind::PublicKey,
        Method::KeyboardInteractive => MethodKind::KeyboardInteractive,
        Method::Password => MethodKind::Password,
    }
}

struct Attempt<'a, H: Handler> {
    handle: &'a mut Handle<H>,
    hop: &'a Hop,
    asker: &'a mut Asker,
    vault: Option<&'a SharedVault>,
    request: &'a SshRequest,
    /// Why Kerberos did not open the account, once tried.
    kerberos_failure: Option<KerberosFailure>,
}

/// Opens the account of a hop, trying its methods in order as long as the server
/// accepts them.
pub(super) async fn authenticate<H: Handler>(
    handle: &mut Handle<H>,
    request: &SshRequest,
    hop: &Hop,
    asker: &mut Asker,
) -> Result<(), SshError> {
    let server = hop.address.to_string();
    let lost = || SshError::ConnectionLost {
        server: server.clone(),
    };
    // Asking for no method tells which ones the server offers.
    let mut offered = match handle.authenticate_none(&hop.user).await {
        Ok(AuthResult::Success) => {
            asker.trace(Step::Opened { method: None }).await?;
            return Ok(());
        }
        Ok(AuthResult::Failure {
            remaining_methods, ..
        }) => remaining_methods,
        Err(_) => return Err(lost()),
    };
    let methods = offered
        .iter()
        .map(|method| <&str>::from(method).to_owned())
        .collect();
    asker.trace(Step::Offered { methods }).await?;
    let mut attempt = Attempt {
        handle,
        hop,
        asker,
        vault: request.vault.as_ref(),
        request,
        kerberos_failure: None,
    };
    let mut pending = hop.methods.clone();
    let mut tried = Vec::new();
    while let Some(index) = pending
        .iter()
        .position(|method| offered.contains(&kind(*method)))
    {
        let method = pending.remove(index);
        tried.push(method);
        attempt.asker.trace(Step::Trying { method }).await?;
        let outcome = match method {
            Method::Kerberos => attempt.kerberos(offered).await,
            Method::PublicKey => attempt.public_key(offered).await,
            Method::KeyboardInteractive => attempt.interactive(offered).await,
            Method::Password => attempt.password(offered).await,
        }?;
        match outcome {
            Outcome::Opened => {
                let method = Some(method);
                attempt.asker.trace(Step::Opened { method }).await?;
                return Ok(());
            }
            Outcome::Next(methods) => {
                attempt.asker.trace(Step::Refused { method }).await?;
                offered = methods;
            }
            Outcome::Partial(methods) => {
                attempt.asker.trace(Step::Partial { method }).await?;
                offered = methods;
            }
        }
    }
    // A server may hang up once nothing is left to try: still a refusal.
    Err(SshError::AuthenticationFailed {
        server,
        tried,
        kerberos: attempt.kerberos_failure,
    })
}

fn contains(keys: &[PublicKey], key: &PublicKey) -> bool {
    keys.iter().any(|other| other.key_data() == key.key_data())
}

/// The public key of a private key file, read without any passphrase.
fn public_part(file: &Path) -> Option<PublicKey> {
    let text = fs::read_to_string(file).map(zeroize::Zeroizing::new).ok()?;
    if let Ok(key) = PrivateKey::from_openssh(text.as_str()) {
        return Some(key.public_key().clone());
    }
    let mut companion = file.as_os_str().to_owned();
    companion.push(".pub");
    keys::load_public_key(companion).ok()
}

/// What remains after a key was offered: an outcome when the method is over.
fn settle(result: AuthResult, offered: &mut MethodSet) -> Option<Outcome> {
    *offered = remaining(&result);
    outcome(result)
}

/// Reads the answer of the server: `None` when the same method may be retried.
fn outcome(result: AuthResult) -> Option<Outcome> {
    match result {
        AuthResult::Success => Some(Outcome::Opened),
        AuthResult::Failure {
            remaining_methods,
            partial_success: true,
        } => Some(Outcome::Partial(remaining_methods)),
        AuthResult::Failure { .. } => None,
    }
}

fn remaining(result: &AuthResult) -> MethodSet {
    match result {
        AuthResult::Success => MethodSet::empty(),
        AuthResult::Failure {
            remaining_methods, ..
        } => remaining_methods.clone(),
    }
}

impl<H: Handler> Attempt<'_, H> {
    fn lost(&self) -> SshError {
        SshError::ConnectionLost {
            server: self.hop.address.to_string(),
        }
    }

    /// The hash of an RSA signature. SHA-1 is never used.
    async fn rsa_hash(&self) -> HashAlg {
        match self.handle.best_supported_rsa_hash().await {
            Ok(Some(Some(hash))) => hash,
            _ => HashAlg::Sha512,
        }
    }

    /// Shows the server the ticket of the user.
    async fn kerberos(&mut self, mut offered: MethodSet) -> Result<Outcome, SshError> {
        let host = self.hop.address.host().to_owned();
        let delegation = self.hop.delegation;
        let cache = self.request.ticket_cache.clone();
        // The realm is asked over the network, by calls that block.
        let preparing = tokio::task::spawn_blocking(move || {
            Exchange::start(&host, delegation, cache.as_deref())
        });
        let prepared = match timeout(delay(self.request, self.hop), preparing).await {
            Ok(Ok(prepared)) => prepared,
            Ok(Err(error)) => Err(KerberosFailure::Other {
                reason: error.to_string(),
            }),
            Err(_) => Err(KerberosFailure::NoKdc),
        };
        let failure = match prepared {
            Err(failure) => failure,
            Ok(mut exchange) => {
                let mechanisms = vec![MECHANISM.to_vec()];
                let answered = self
                    .handle
                    .authenticate_gssapi_with_mic(&self.hop.user, mechanisms, &mut exchange)
                    .await;
                match answered {
                    Ok(result) => match settle(result, &mut offered) {
                        Some(outcome) => return Ok(outcome),
                        None => KerberosFailure::Refused,
                    },
                    Err(Abort::Kerberos(failure)) => failure,
                    Err(Abort::Lost) => return Err(self.lost()),
                }
            }
        };
        // Holding no ticket is the ordinary case of many computers.
        if failure != KerberosFailure::NoTicket || self.asker.traced() {
            let progress = Progress::KerberosFailed {
                server: self.hop.address.to_string(),
                failure: failure.clone(),
            };
            self.asker.tell(SessionEvent::Progress(progress)).await?;
        }
        self.kerberos_failure = Some(failure);
        Ok(Outcome::Next(offered))
    }

    /// Offers the key the user chose, then those of the agent, then those of the
    /// usual files. Servers hang up after a few refused keys: order matters.
    async fn public_key(&mut self, mut offered: MethodSet) -> Result<Outcome, SshError> {
        let mut seen: Vec<PublicKey> = Vec::new();
        // An agent that does not answer leaves the key files.
        let mut agent = match &self.hop.agent {
            Some(socket) => AgentClient::connect_uds(socket).await.ok(),
            None => None,
        };
        let mut held = Vec::new();
        if let Some(agent) = &mut agent {
            for identity in agent.request_identities().await.unwrap_or_default() {
                if let AgentIdentity::PublicKey { key, .. } = identity {
                    held.push(key);
                }
            }
        }
        // A diagnosis says which agent was asked, and that none answered.
        let step = Step::Agent {
            socket: self.hop.agent.clone(),
            keys: agent.as_ref().map(|_| held.len()),
        };
        self.asker.trace(step).await?;

        if let Some(file) = &self.hop.chosen_key {
            // The agent spares a passphrase for a key it already holds.
            let public = public_part(file);
            let same = |key: &&PublicKey| {
                public
                    .as_ref()
                    .is_some_and(|public| public.key_data() == key.key_data())
            };
            if let (Some(agent), Some(key)) = (&mut agent, held.iter().find(same))
                && let Some(outcome) = self.sign(agent, key, &mut seen, &mut offered).await?
            {
                return Ok(outcome);
            }
            if let Some(outcome) = self.offer(file, &mut seen, &mut offered).await? {
                return Ok(outcome);
            }
        }
        if let Some(agent) = &mut agent {
            // Servers hang up after a few refused keys: those of the named files
            // come first, and alone when asked.
            let named = self
                .hop
                .identity_files
                .iter()
                .filter_map(|file| public_part(file));
            let mut ordered: Vec<&PublicKey> = named
                .filter_map(|named| held.iter().find(|key| key.key_data() == named.key_data()))
                .collect();
            if !self.hop.identities_only {
                ordered.extend(&held);
            }
            for key in ordered {
                if let Some(outcome) = self.sign(agent, key, &mut seen, &mut offered).await? {
                    return Ok(outcome);
                }
            }
        }
        for file in &self.hop.identity_files {
            if let Some(outcome) = self.offer(file, &mut seen, &mut offered).await? {
                return Ok(outcome);
            }
        }
        Ok(Outcome::Next(offered))
    }

    /// Tells a diagnosis which key is about to be offered.
    async fn trace_key(&self, key: &PublicKey, place: KeyPlace) -> Result<(), SshError> {
        let step = Step::Key {
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint(key),
            place,
        };
        self.asker.trace(step).await
    }

    /// Offers a key of the agent, unless already offered. An outcome ends the
    /// method.
    async fn sign(
        &mut self,
        agent: &mut AgentClient<UnixStream>,
        key: &PublicKey,
        seen: &mut Vec<PublicKey>,
        offered: &mut MethodSet,
    ) -> Result<Option<Outcome>, SshError> {
        if contains(seen, key) || !offered.contains(&MethodKind::PublicKey) {
            return Ok(None);
        }
        let hash = if key.algorithm().is_rsa() {
            Some(self.rsa_hash().await)
        } else {
            None
        };
        self.trace_key(key, KeyPlace::Agent).await?;
        let signed = self
            .handle
            .authenticate_publickey_with(&self.hop.user, key.clone(), hash, agent)
            .await;
        // The agent may decline to sign: the file of the key, or the next key,
        // may do.
        let Ok(result) = signed else {
            return Ok(None);
        };
        seen.push(key.clone());
        Ok(settle(result, offered))
    }

    /// Offers the key of a file, unless already offered. An outcome ends the
    /// method.
    async fn offer(
        &mut self,
        file: &Path,
        seen: &mut Vec<PublicKey>,
        offered: &mut MethodSet,
    ) -> Result<Option<Outcome>, SshError> {
        if !offered.contains(&MethodKind::PublicKey) {
            return Ok(None);
        }
        let Some(key) = self.load(file, seen).await? else {
            return Ok(None);
        };
        let hash = if key.algorithm().is_rsa() {
            Some(self.rsa_hash().await)
        } else {
            None
        };
        let place = KeyPlace::File(file.to_path_buf());
        self.trace_key(key.public_key(), place).await?;
        seen.push(key.public_key().clone());
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
        let result = self
            .handle
            .authenticate_publickey(&self.hop.user, key)
            .await
            .map_err(|_| self.lost())?;
        Ok(settle(result, offered))
    }

    /// Reads a key file, asking for its passphrase when it is encrypted. `None`
    /// when there is no key to offer.
    async fn load(
        &mut self,
        file: &Path,
        seen: &[PublicKey],
    ) -> Result<Option<PrivateKey>, SshError> {
        let Ok(text) = fs::read_to_string(file).map(zeroize::Zeroizing::new) else {
            return Ok(None);
        };
        match keys::decode_secret_key(&text, None) {
            Ok(key) if contains(seen, key.public_key()) => return Ok(None),
            Ok(key) if !key.is_encrypted() => return Ok(Some(key)),
            Ok(_) | Err(keys::Error::KeyIsEncrypted) => {}
            Err(_) => return Ok(None),
        }
        let id = SecretId::Passphrase(file.to_path_buf());
        let open = |passphrase: &Secret| {
            keys::decode_secret_key(&text, Some(passphrase.expose()))
                .ok()
                .filter(|key| !key.is_encrypted())
        };
        let mut kept = self.kept(&id);
        let mut retry = false;
        let mut asked = 0;
        while asked < ATTEMPTS {
            if let Some(passphrase) = kept.take() {
                if let Some(key) = open(&passphrase) {
                    return Ok(Some(key));
                }
                retry = true;
            }
            let question = Question::Passphrase {
                key: file.to_path_buf(),
                retry,
                vault: self.vault_state(),
            };
            let (passphrase, remember) = match self.asker.ask(question).await? {
                Answer::Secret(passphrase) => (passphrase, false),
                Answer::Remember(passphrase) => (passphrase, true),
                Answer::UseVault | Answer::VaultOpened => {
                    kept = self.kept(&id);
                    continue;
                }
                _ => break,
            };
            asked += 1;
            if let Some(key) = open(&passphrase) {
                // The passphrase has proved right: it opened the key.
                if remember {
                    self.keep(id, &passphrase).await?;
                }
                return Ok(Some(key));
            }
            retry = true;
        }
        Ok(None)
    }

    fn vault_state(&self) -> Option<VaultState> {
        self.vault.map(|vault| vault.with(|vault| vault.state()))
    }

    /// A secret the open vault holds.
    fn kept(&self, id: &SecretId) -> Option<Secret> {
        self.vault?.with(|vault| vault.secret(id))
    }

    /// The password the vault holds for this account on this server, or else
    /// one the inventory gives it.
    fn kept_password(&self, id: &SecretId) -> Option<Secret> {
        self.kept(id)
            .or_else(|| self.hop.shared.iter().find_map(|id| self.kept(id)))
    }

    /// Keeps a secret that proved right, saying so if that fails.
    async fn keep(&mut self, id: SecretId, secret: &Secret) -> Result<(), SshError> {
        let kept = self
            .vault
            .is_some_and(|vault| vault.with(|vault| vault.remember(id, secret)).is_ok());
        if !kept {
            let event = SessionEvent::Progress(Progress::SecretNotSaved);
            self.asker.tell(event).await?;
        }
        Ok(())
    }

    /// Waits for the right to send a kept password. Without a turn yet held,
    /// `false` when it must not be sent at all.
    async fn kept_may_be_sent(&mut self, turn: &mut Option<Turn>) -> Result<bool, SshError> {
        if turn.is_some() {
            return Ok(true);
        }
        let account = self.hop.user.clone();
        let turns = &self.request.kept_passwords;
        if turns.is_taken(&account) {
            let account = account.clone();
            let waiting = SessionEvent::Progress(Progress::AwaitingAccount { account });
            self.asker.tell(waiting).await?;
        }
        *turn = turns.take(&account).await;
        if turn.is_none() {
            let held = SessionEvent::Progress(Progress::KeptPasswordHeld { account });
            self.asker.tell(held).await?;
        }
        Ok(turn.is_some())
    }

    /// A password opened the account.
    fn password_proven(&self, turn: Option<Turn>) {
        match turn {
            Some(turn) => turn.proven(),
            None => self.request.kept_passwords.proven(&self.hop.user),
        }
    }

    async fn password(&mut self, mut offered: MethodSet) -> Result<Outcome, SshError> {
        let id = SecretId::Password(self.hop.account());
        let mut kept = self.kept_password(&id);
        let mut retry = false;
        let mut asked = 0;
        // Held from the first kept password sent until one proves right.
        let mut turn = None;
        // Whether the user asked for the vault, which sends its password.
        let mut chosen = false;
        while asked < ATTEMPTS {
            let held = match kept.take() {
                Some(password) if chosen || self.kept_may_be_sent(&mut turn).await? => {
                    Some(password)
                }
                _ => None,
            };
            let (password, remember) = if let Some(password) = held {
                (password, false)
            } else {
                let question = Question::Password {
                    account: self.hop.account(),
                    retry,
                    vault: self.vault_state(),
                };
                let answered = match self.asker.ask(question).await? {
                    Answer::Secret(password) => (password, false),
                    Answer::Remember(password) => (password, true),
                    Answer::UseVault => {
                        kept = self.kept_password(&id);
                        chosen = true;
                        continue;
                    }
                    // Not chosen for this one: it waits its turn.
                    Answer::VaultOpened => {
                        kept = self.kept_password(&id);
                        continue;
                    }
                    _ => break,
                };
                asked += 1;
                answered
            };
            let result = self
                .handle
                .authenticate_password(&self.hop.user, password.expose())
                .await
                .map_err(|_| self.lost())?;
            offered = remaining(&result);
            if let Some(outcome) = outcome(result) {
                self.password_proven(turn);
                if remember {
                    self.keep(id, &password).await?;
                }
                return Ok(outcome);
            }
            retry = true;
            if !offered.contains(&MethodKind::Password) {
                break;
            }
        }
        Ok(Outcome::Next(offered))
    }

    async fn interactive(&mut self, mut offered: MethodSet) -> Result<Outcome, SshError> {
        use KeyboardInteractiveAuthResponse as Reply;

        let id = SecretId::Password(self.hop.account());
        let mut kept = self.kept_password(&id);
        let mut retry = false;
        let mut asked = 0;
        let mut turn = None;
        while asked < ATTEMPTS {
            // Whether the user or the vault answered anything in this attempt.
            let mut answered = false;
            let mut by_user = false;
            let mut to_keep = None;
            let mut reply = self
                .handle
                .authenticate_keyboard_interactive_start(&self.hop.user, None)
                .await
                .map_err(|_| self.lost())?;
            for round in 0..ROUNDS {
                let Reply::InfoRequest {
                    name,
                    instructions,
                    prompts,
                } = reply
                else {
                    break;
                };
                let count = prompts.len();
                // The vault only answers the question that opens an attempt.
                let password = round == 0
                    && matches!(&prompts[..], [prompt] if !prompt.echo && asks_password(&prompt.prompt));
                let held = match kept.take().filter(|_| password) {
                    Some(secret) if self.kept_may_be_sent(&mut turn).await? => Some(secret),
                    _ => None,
                };
                let answers = if count == 0 {
                    Vec::new()
                } else if let Some(secret) = held {
                    answered = true;
                    vec![secret]
                } else {
                    let mut question = Question::Interactive {
                        account: self.hop.account(),
                        name,
                        instructions,
                        prompts: prompts
                            .into_iter()
                            .map(|prompt| Prompt {
                                text: prompt.prompt,
                                echo: prompt.echo,
                            })
                            .collect(),
                        // A later round of the same attempt is a new question.
                        retry: retry && !by_user,
                        vault: self.vault_state().filter(|_| password),
                    };
                    let answers = loop {
                        match self.asker.ask(question.clone()).await? {
                            Answer::Responses(responses) => break responses,
                            Answer::Secret(secret) => break vec![secret],
                            Answer::Remember(secret) => {
                                to_keep = Some(secret.clone());
                                break vec![secret];
                            }
                            answer @ (Answer::UseVault | Answer::VaultOpened) => {
                                let held = self.kept_password(&id).filter(|_| password);
                                if let Some(secret) = held
                                    && (answer == Answer::UseVault
                                        || self.kept_may_be_sent(&mut turn).await?)
                                {
                                    break vec![secret];
                                }
                                // The vault may be in another state now.
                                if let Question::Interactive { vault, .. } = &mut question {
                                    *vault = self.vault_state().filter(|_| password);
                                }
                            }
                            _ => return Ok(Outcome::Next(offered)),
                        }
                    };
                    answered = true;
                    by_user = true;
                    answers
                };
                let mut responses: Vec<String> = answers
                    .iter()
                    .map(|answer| answer.expose().to_owned())
                    .collect();
                responses.resize(count, String::new());
                reply = self
                    .handle
                    .authenticate_keyboard_interactive_respond(responses)
                    .await
                    .map_err(|_| self.lost())?;
            }
            asked += usize::from(by_user);
            let (opened, partial, remaining) = match reply {
                Reply::Success => (true, false, offered.clone()),
                Reply::Failure {
                    remaining_methods,
                    partial_success,
                } => (false, partial_success, remaining_methods),
                Reply::InfoRequest { .. } => break,
            };
            if opened || partial {
                self.password_proven(turn.take());
            }
            if let Some(secret) = to_keep.filter(|_| opened || partial) {
                self.keep(id.clone(), &secret).await?;
            }
            if opened {
                return Ok(Outcome::Opened);
            }
            offered = remaining;
            retry = true;
            // Only a mistyped answer, or an outdated one, is worth another
            // attempt.
            if partial || !answered || !offered.contains(&MethodKind::KeyboardInteractive) {
                break;
            }
        }
        Ok(Outcome::Next(offered))
    }
}

/// Whether a prompt asks for the password of the account, and nothing that only
/// looks like it: a one-time code, or a new password.
fn asks_password(prompt: &str) -> bool {
    let prompt = prompt.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| prompt.contains(word));
    says(&["password", "mot de passe", "contraseña"])
        && !says(&[
            "new", "nouveau", "nueva", "one-time", "otp", "token", "code",
        ])
}
