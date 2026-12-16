// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The encrypted store of the secrets of the user.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use sgkterm_core::{
    i18n::Language,
    panel::{VaultGroup, vault_list},
    ssh::Secret,
    vault::{AutoLock, Cost, SecretId, SharedVault, Vault, VaultError, VaultState},
};

/// The lightest cost the vault accepts, so that tests stay quick.
const LIGHT: Cost = Cost {
    memory_kib: 32,
    iterations: 1,
    lanes: 1,
};

struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join("sgkterm/vault.toml")
    }

    fn vault(&self) -> Vault {
        Vault::new(self.file())
    }

    /// A vault created and left open.
    fn created(&self) -> Vault {
        let mut vault = self.vault();
        vault.create(&master(), LIGHT).unwrap();
        vault
    }
}

fn master() -> Secret {
    Secret::from("correct horse battery")
}

fn account() -> SecretId {
    SecretId::Password("alice@server.sgkterm.test".to_owned())
}

fn key() -> SecretId {
    SecretId::Passphrase(PathBuf::from("/home/test/.ssh/id_ed25519"))
}

#[test]
fn a_vault_goes_from_absent_to_open_to_locked() {
    let home = Home::new();
    let mut vault = home.vault();
    assert_eq!(vault.state(), VaultState::Absent);
    assert_eq!(vault.unlock(&master()), Err(VaultError::Absent));
    vault.create(&master(), LIGHT).unwrap();
    assert_eq!(vault.state(), VaultState::Open);
    vault.lock();
    assert_eq!(vault.state(), VaultState::Locked);
    assert_eq!(home.vault().state(), VaultState::Locked);
}

#[test]
fn secrets_survive_and_are_read_only_when_open() {
    let home = Home::new();
    let mut vault = home.created();
    vault
        .remember(account(), &Secret::from("open sesame"))
        .unwrap();
    vault.remember(key(), &Secret::from("phrase")).unwrap();
    assert_eq!(vault.secret(&account()), Some(Secret::from("open sesame")));

    let mut again = home.vault();
    assert_eq!(again.secret(&account()), None);
    assert!(again.entries().is_empty());
    again.unlock(&master()).unwrap();
    assert_eq!(again.secret(&account()), Some(Secret::from("open sesame")));
    assert_eq!(again.secret(&key()), Some(Secret::from("phrase")));
    assert_eq!(again.entries(), [account(), key()]);
    again.lock();
    assert_eq!(again.secret(&account()), None);
    assert_eq!(
        again.remember(account(), &Secret::from("x")),
        Err(VaultError::Locked)
    );
    assert_eq!(again.forget(&account()), Err(VaultError::Locked));
}

/// Its sealing is bound to texts of the format: changing them would lock every
/// vault made until then.
#[test]
fn a_vault_written_by_an_earlier_build_still_opens() {
    let home = Home::new();
    fs::create_dir_all(home.file().parent().unwrap()).unwrap();
    // Written once, by the build of 2026-11-29: never write it again.
    let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/vault-v1.toml");
    fs::copy(kept, home.file()).unwrap();
    let mut vault = home.vault();
    vault.unlock(&master()).unwrap();
    let account = SecretId::Password("alice@server.example.test".to_owned());
    assert_eq!(vault.secret(&account), Some(Secret::from("open sesame")));
}

#[test]
fn a_kerberos_password_is_kept_apart_from_that_of_a_server() {
    let home = Home::new();
    let mut vault = home.created();
    // The same text names an account of a realm and one of a server.
    let name = "alice@sgkterm.test".to_owned();
    let (realm, server) = (SecretId::Kerberos(name.clone()), SecretId::Password(name));
    vault
        .remember(realm.clone(), &Secret::from("of the realm"))
        .unwrap();
    vault
        .remember(server.clone(), &Secret::from("of the server"))
        .unwrap();
    let mut again = home.vault();
    again.unlock(&master()).unwrap();
    assert_eq!(again.secret(&realm), Some(Secret::from("of the realm")));
    assert_eq!(again.secret(&server), Some(Secret::from("of the server")));
    for language in Language::ALL {
        let (_, rows) = vault_list(
            language,
            &again.entries(),
            |_| None,
            &Default::default(),
            "",
        );
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].group, rows[1].group);
    }
}

#[test]
fn a_sudo_password_of_a_user_survives_and_is_listed_as_such() {
    let home = Home::new();
    let mut vault = home.created();
    let sudo = SecretId::Sudo("alice".to_owned());
    vault
        .remember(sudo.clone(), &Secret::from("for sudo"))
        .unwrap();
    let mut again = home.vault();
    again.unlock(&master()).unwrap();
    assert_eq!(again.secret(&sudo), Some(Secret::from("for sudo")));
    for language in Language::ALL {
        let (_, rows) = vault_list(
            language,
            &again.entries(),
            |_| None,
            &Default::default(),
            "",
        );
        assert_eq!(rows[0].title, "alice");
        assert_eq!(rows[0].group, Some(VaultGroup::Sudo));
        assert!(language.text(VaultGroup::Sudo.text()).contains("sudo"));
    }
}

/// An earlier build reads no such secret: it is to say that the vault comes from
/// a newer one, not that it is damaged.
#[test]
fn the_version_of_the_file_rises_only_while_it_holds_a_sudo_password() {
    let home = Home::new();
    let mut vault = home.created();
    let version = || {
        let text = fs::read_to_string(home.file()).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        table["version"].as_integer().unwrap()
    };
    vault.remember(account(), &Secret::from("one")).unwrap();
    assert_eq!(version(), 1);
    let sudo = SecretId::Sudo("alice".to_owned());
    vault.remember(sudo.clone(), &Secret::from("two")).unwrap();
    assert_eq!(version(), 2);
    vault.forget(&sudo).unwrap();
    assert_eq!(version(), 1);
}

#[test]
fn a_secret_can_be_replaced_or_forgotten() {
    let home = Home::new();
    let mut vault = home.created();
    vault.remember(account(), &Secret::from("old")).unwrap();
    vault.remember(account(), &Secret::from("new")).unwrap();
    assert_eq!(vault.secret(&account()), Some(Secret::from("new")));
    vault.forget(&account()).unwrap();
    vault.lock();
    vault.unlock(&master()).unwrap();
    assert!(vault.entries().is_empty());
}

#[test]
fn another_password_opens_nothing() {
    let home = Home::new();
    home.created();
    let mut vault = home.vault();
    assert_eq!(
        vault.unlock(&Secret::from("correct horse")),
        Err(VaultError::WrongPassword)
    );
    assert_eq!(vault.state(), VaultState::Locked);
}

#[test]
fn a_short_master_password_is_refused() {
    let home = Home::new();
    let mut vault = home.vault();
    assert_eq!(
        vault.create(&Secret::from("seven77"), LIGHT),
        Err(VaultError::TooShort)
    );
    assert_eq!(vault.state(), VaultState::Absent);
}

#[test]
fn a_vault_is_never_overwritten() {
    let home = Home::new();
    let mut first = home.created();
    first.remember(account(), &Secret::from("kept")).unwrap();
    let mut second = home.vault();
    assert_eq!(
        second.create(&Secret::from("another password"), LIGHT),
        Err(VaultError::Exists)
    );
    second.unlock(&master()).unwrap();
    assert_eq!(second.secret(&account()), Some(Secret::from("kept")));
}

#[test]
fn nothing_of_the_secrets_shows_in_the_file() {
    let home = Home::new();
    let mut vault = home.created();
    vault
        .remember(account(), &Secret::from("open sesame"))
        .unwrap();
    vault.remember(key(), &Secret::from("phrase")).unwrap();
    let content = fs::read_to_string(home.file()).unwrap();
    for hidden in [
        "open sesame",
        "phrase\"",
        "alice",
        "server.sgkterm.test",
        "id_ed25519",
        "correct horse",
    ] {
        assert!(!content.contains(hidden), "{hidden} in {content}");
    }
    let format = format!("{vault:?}");
    assert!(
        !format.contains("open sesame") && !format.contains("alice"),
        "{format}"
    );
}

#[cfg(unix)]
#[test]
fn only_its_owner_reads_the_file() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::new();
    let mut vault = home.created();
    vault.remember(account(), &Secret::from("x")).unwrap();
    let mode = fs::metadata(home.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    // Beside it stands only what it notes, as private.
    let note = home.file().with_extension("places.toml");
    let mode = fs::metadata(note).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let files = fs::read_dir(home.file().parent().unwrap()).unwrap().count();
    assert_eq!(files, 2);
}

#[test]
fn each_writing_seals_anew() {
    let home = Home::new();
    let mut vault = home.created();
    vault.remember(account(), &Secret::from("same")).unwrap();
    let first = fs::read_to_string(home.file()).unwrap();
    vault.remember(account(), &Secret::from("same")).unwrap();
    assert_ne!(first, fs::read_to_string(home.file()).unwrap());
}

/// Rewrites the file with one line changed.
fn tamper(home: &Home, name: &str, change: impl Fn(&str) -> String) {
    let content = fs::read_to_string(home.file()).unwrap();
    let mut found = false;
    let changed: Vec<String> = content
        .lines()
        .map(|line| match line.split_once(" = ") {
            Some((key, value)) if key == name && !found => {
                found = true;
                format!("{key} = {}", change(value))
            }
            _ => line.to_owned(),
        })
        .collect();
    assert!(found, "no {name} in {content}");
    fs::write(home.file(), changed.join("\n")).unwrap();
}

/// Changes the first character of a quoted base 64 value.
fn other_letter(value: &str) -> String {
    let first = if value.chars().nth(1) == Some('A') {
        'B'
    } else {
        'A'
    };
    format!("\"{first}{}", &value[2..])
}

#[test]
fn a_damaged_file_opens_nothing() {
    for (name, expected) in [
        ("data", VaultError::Corrupt),
        ("sealed_key", VaultError::WrongPassword),
        ("salt", VaultError::WrongPassword),
    ] {
        let home = Home::new();
        home.created();
        tamper(&home, name, other_letter);
        assert_eq!(home.vault().unlock(&master()), Err(expected), "{name}");
    }
}

#[test]
fn a_changed_cost_is_noticed() {
    let home = Home::new();
    home.created();
    tamper(&home, "iterations", |_| "2".to_owned());
    assert_eq!(
        home.vault().unlock(&master()),
        Err(VaultError::WrongPassword)
    );
}

#[test]
fn an_unreasonable_cost_is_refused_without_being_paid() {
    for (name, value) in [
        ("memory_kib", "4294967295"),
        ("iterations", "1000000"),
        ("lanes", "0"),
    ] {
        let home = Home::new();
        home.created();
        tamper(&home, name, |_| value.to_owned());
        assert_eq!(
            home.vault().unlock(&master()),
            Err(VaultError::Corrupt),
            "{name}"
        );
    }
}

#[test]
fn another_version_or_another_content_is_said_so() {
    let home = Home::new();
    home.created();
    tamper(&home, "version", |_| "3".to_owned());
    assert_eq!(home.vault().unlock(&master()), Err(VaultError::Unsupported));
    fs::write(home.file(), "not a vault").unwrap();
    assert_eq!(home.vault().unlock(&master()), Err(VaultError::Corrupt));
    fs::remove_file(home.file()).unwrap();
    fs::create_dir(home.file()).unwrap();
    let error = home.vault().unlock(&master()).unwrap_err();
    assert!(matches!(error, VaultError::File(_)), "{error:?}");
}

#[test]
fn the_default_cost_is_the_recommended_one() {
    let cost = Cost::default();
    assert_eq!(
        (cost.memory_kib, cost.iterations, cost.lanes),
        (64 * 1024, 3, 4)
    );
}

#[test]
fn a_shared_vault_is_the_same_for_all() {
    let home = Home::new();
    let shared = SharedVault::new(home.vault());
    let other = shared.clone();
    shared.with(|vault| vault.create(&master(), LIGHT)).unwrap();
    assert_eq!(other.with(|vault| vault.state()), VaultState::Open);
}

const QUARTER: Duration = Duration::from_secs(15 * 60);

#[test]
fn locks_after_a_quarter_of_an_hour_without_activity() {
    let start = (Instant::now(), SystemTime::now());
    let at = |seconds: u64| {
        let passed = Duration::from_secs(seconds);
        (start.0 + passed, start.1 + passed)
    };
    let mut lock = AutoLock::new(QUARTER, start.0, start.1);
    // The clock is looked at every few seconds.
    for second in (5..900).step_by(5) {
        let (now, wall) = at(second);
        assert!(!lock.due(now, wall), "{second}");
    }
    let (now, wall) = at(600);
    lock.activity(now, wall);
    for second in (605..1500).step_by(5) {
        let (now, wall) = at(second);
        assert!(!lock.due(now, wall), "{second}");
    }
    let (now, wall) = at(1500);
    assert!(lock.due(now, wall));
}

#[test]
fn never_locking_by_itself_still_locks_at_sleep() {
    let start = (Instant::now(), SystemTime::now());
    let mut lock = AutoLock::new(QUARTER, start.0, start.1);
    lock.set_idle(None);
    // A day without activity, looked at every minute, locks nothing.
    for minute in 1..1440 {
        let passed = Duration::from_secs(minute * 60);
        assert!(!lock.due(start.0 + passed, start.1 + passed), "{minute}");
    }
    // Sleep does.
    let woke = (
        start.0 + Duration::from_secs(86_400 + 5),
        start.1 + Duration::from_secs(86_400 + 300),
    );
    assert!(lock.due(woke.0, woke.1));
    // A new time applies from the last activity.
    lock.set_idle(Some(QUARTER));
    let now = start.0 + Duration::from_secs(86_400 + 10);
    assert!(lock.due(now, start.1 + Duration::from_secs(86_400 + 305)));
}

#[test]
fn locks_when_the_computer_has_slept() {
    let (now, wall) = (Instant::now(), SystemTime::now());
    let mut lock = AutoLock::new(QUARTER, now, wall);
    // The monotonic clock stops during sleep; the wall clock does not.
    let woke = (
        now + Duration::from_secs(5),
        wall + Duration::from_secs(300),
    );
    assert!(lock.due(woke.0, woke.1));
}

#[test]
fn a_small_correction_of_the_clock_is_not_sleep() {
    let (now, wall) = (Instant::now(), SystemTime::now());
    let mut lock = AutoLock::new(QUARTER, now, wall);
    assert!(!lock.due(now + Duration::from_secs(5), wall + Duration::from_secs(20)));
    // Nor is a clock set back.
    assert!(!lock.due(
        now + Duration::from_secs(10),
        wall - Duration::from_secs(3600)
    ));
}

/// Stands for the chip of a computer: it seals by reversing, which is enough to
/// see what the vault hands over.
fn seal(key: &[u8]) -> Result<Vec<u8>, String> {
    Ok(key.iter().rev().copied().collect())
}

fn open_sealed(blob: &[u8]) -> Vec<u8> {
    blob.iter().rev().copied().collect()
}

#[test]
fn a_device_can_be_trusted_to_open_the_vault() {
    let home = Home::new();
    let mut vault = home.created();
    assert!(!vault.trusts_device());
    vault.remember(account(), &Secret::from("kept")).unwrap();
    vault.trust_device(seal).unwrap();
    assert!(vault.trusts_device());
    // Later writings keep the trust.
    vault.remember(key(), &Secret::from("phrase")).unwrap();
    vault.lock();

    let mut again = home.vault();
    assert!(again.trusts_device());
    let blob = again.device_blob().unwrap();
    again.unlock_with_key(&open_sealed(&blob)).unwrap();
    assert_eq!(again.secret(&account()), Some(Secret::from("kept")));
    assert_eq!(again.secret(&key()), Some(Secret::from("phrase")));
    // The master password still opens it.
    again.lock();
    again.unlock(&master()).unwrap();
}

#[test]
fn the_trust_can_be_withdrawn() {
    let home = Home::new();
    let mut vault = home.created();
    vault.remember(account(), &Secret::from("kept")).unwrap();
    vault.trust_device(seal).unwrap();
    vault.distrust_device(&master()).unwrap();
    assert!(!vault.trusts_device());
    vault.lock();
    assert_eq!(vault.device_blob(), None);
    vault.unlock(&master()).unwrap();
    assert_eq!(vault.secret(&account()), Some(Secret::from("kept")));
}

#[test]
fn a_key_given_to_a_device_no_longer_opens_the_vault_once_withdrawn() {
    let home = Home::new();
    let mut vault = home.created();
    vault.trust_device(seal).unwrap();
    let given = open_sealed(&vault.device_blob().unwrap());
    vault.distrust_device(&master()).unwrap();
    // What is kept afterwards is out of reach of the old key.
    vault.remember(account(), &Secret::from("later")).unwrap();
    vault.lock();
    assert_eq!(vault.unlock_with_key(&given), Err(VaultError::Corrupt));
    assert_eq!(vault.state(), VaultState::Locked);

    // A device trusted again is given the new key.
    vault.unlock(&master()).unwrap();
    vault.trust_device(seal).unwrap();
    let renewed = open_sealed(&vault.device_blob().unwrap());
    assert_ne!(renewed, given);
    vault.lock();
    vault.unlock_with_key(&renewed).unwrap();
    assert_eq!(vault.secret(&account()), Some(Secret::from("later")));
}

#[test]
fn withdrawing_the_trust_needs_the_master_password() {
    let home = Home::new();
    let mut vault = home.created();
    vault.trust_device(seal).unwrap();
    let before = fs::read_to_string(home.file()).unwrap();
    assert_eq!(
        vault.distrust_device(&Secret::from("not the password")),
        Err(VaultError::WrongPassword)
    );
    assert!(vault.trusts_device());
    assert_eq!(vault.state(), VaultState::Open);
    assert_eq!(fs::read_to_string(home.file()).unwrap(), before);
}

#[test]
fn a_withdrawal_that_cannot_be_written_keeps_the_key() {
    let home = Home::new();
    let mut vault = home.created();
    vault.trust_device(seal).unwrap();
    let given = open_sealed(&vault.device_blob().unwrap());
    // A folder where the new file would go stops the writing.
    let blocking = home.file().with_extension("toml.new");
    fs::create_dir(&blocking).unwrap();
    let error = vault.distrust_device(&master()).unwrap_err();
    assert!(matches!(error, VaultError::File(_)), "{error:?}");
    assert!(vault.trusts_device());
    fs::remove_dir(&blocking).unwrap();
    // Neither the key nor its sealing by the password changed.
    vault.remember(account(), &Secret::from("kept")).unwrap();
    vault.lock();
    vault.unlock_with_key(&given).unwrap();
    vault.lock();
    vault.unlock(&master()).unwrap();
}

#[test]
fn only_an_open_vault_changes_its_trust() {
    let home = Home::new();
    let mut vault = home.created();
    vault.lock();
    assert_eq!(
        vault.trust_device(|_| panic!("nothing to seal")),
        Err(VaultError::Locked)
    );
    assert_eq!(vault.distrust_device(&master()), Err(VaultError::Locked));
}

#[test]
fn a_device_that_cannot_seal_changes_nothing() {
    let home = Home::new();
    let mut vault = home.created();
    let before = fs::read_to_string(home.file()).unwrap();
    assert_eq!(
        vault.trust_device(|_| Err("no chip".to_owned())),
        Err(VaultError::Device("no chip".to_owned()))
    );
    assert!(!vault.trusts_device());
    assert_eq!(fs::read_to_string(home.file()).unwrap(), before);
}

#[test]
fn another_key_opens_nothing() {
    let home = Home::new();
    let mut vault = home.created();
    vault.lock();
    for key in [&[0_u8; 32][..], &[0; 5]] {
        assert_eq!(vault.unlock_with_key(key), Err(VaultError::Corrupt));
        assert_eq!(vault.state(), VaultState::Locked);
    }
}

#[test]
fn the_data_key_is_not_in_the_file() {
    let home = Home::new();
    let mut vault = home.created();
    let mut seen = Vec::new();
    vault
        .trust_device(|key| {
            seen = key.to_vec();
            seal(key)
        })
        .unwrap();
    assert_eq!(seen.len(), 32);
    let content = fs::read_to_string(home.file()).unwrap();
    let plain = data_encoding::BASE64.encode(&seen);
    assert!(!content.contains(&plain));
}

fn other_master() -> Secret {
    Secret::from("another long enough")
}

/// A vault keeping one secret, closed.
fn kept(home: &Home) {
    let mut vault = home.created();
    vault.remember(account(), &Secret::from("kept")).unwrap();
}

#[test]
fn the_master_password_can_be_changed() {
    let home = Home::new();
    kept(&home);
    let mut vault = home.vault();
    vault.unlock(&master()).unwrap();
    vault.change_password(&master(), &other_master()).unwrap();
    // It stays as it was, open.
    assert_eq!(vault.state(), VaultState::Open);
    vault.remember(key(), &Secret::from("phrase")).unwrap();
    let mut again = home.vault();
    assert_eq!(again.unlock(&master()), Err(VaultError::WrongPassword));
    again.unlock(&other_master()).unwrap();
    assert_eq!(again.secret(&account()), Some(Secret::from("kept")));
    assert_eq!(again.secret(&key()), Some(Secret::from("phrase")));
}

#[test]
fn changing_the_password_of_a_closed_vault_leaves_it_closed() {
    let home = Home::new();
    kept(&home);
    let mut vault = home.vault();
    vault.change_password(&master(), &other_master()).unwrap();
    assert_eq!(vault.state(), VaultState::Locked);
    assert_eq!(vault.secret(&account()), None);
    vault.unlock(&other_master()).unwrap();
    assert_eq!(vault.secret(&account()), Some(Secret::from("kept")));
}

#[test]
fn a_password_is_changed_only_with_the_current_one() {
    let home = Home::new();
    kept(&home);
    let before = fs::read_to_string(home.file()).unwrap();
    let mut vault = home.vault();
    for open in [false, true] {
        if open {
            vault.unlock(&master()).unwrap();
        }
        let state = vault.state();
        assert_eq!(
            vault.change_password(&Secret::from("not the password"), &other_master()),
            Err(VaultError::WrongPassword)
        );
        assert_eq!(vault.state(), state);
        assert_eq!(fs::read_to_string(home.file()).unwrap(), before);
    }
    assert_eq!(
        home.vault()
            .change_password(&master(), &Secret::from("seven77")),
        Err(VaultError::TooShort)
    );
    assert_eq!(fs::read_to_string(home.file()).unwrap(), before);
    assert_eq!(
        Home::new()
            .vault()
            .change_password(&master(), &other_master()),
        Err(VaultError::Absent)
    );
}

#[test]
fn changing_the_password_withdraws_the_device_and_its_key() {
    let home = Home::new();
    let mut vault = home.created();
    vault.trust_device(seal).unwrap();
    let given = open_sealed(&vault.device_blob().unwrap());
    vault.change_password(&master(), &other_master()).unwrap();
    assert!(!vault.trusts_device());
    // What is kept afterwards is out of reach of the old key.
    vault.remember(account(), &Secret::from("later")).unwrap();
    vault.lock();
    assert_eq!(vault.unlock_with_key(&given), Err(VaultError::Corrupt));
}

#[test]
fn a_change_that_cannot_be_written_keeps_the_password() {
    let home = Home::new();
    kept(&home);
    // A folder where the new file would go stops the writing.
    let blocking = home.file().with_extension("toml.new");
    fs::create_dir(&blocking).unwrap();
    for open in [false, true] {
        let mut vault = home.vault();
        if open {
            vault.unlock(&master()).unwrap();
        }
        let state = vault.state();
        let error = vault.change_password(&master(), &other_master());
        assert!(matches!(error, Err(VaultError::File(_))), "{error:?}");
        assert_eq!(vault.state(), state);
    }
    fs::remove_dir(&blocking).unwrap();
    home.vault().unlock(&master()).unwrap();
}

fn former(home: &Home) -> PathBuf {
    home.file().with_file_name("vault.previous.toml")
}

#[test]
fn an_empty_vault_takes_the_place_of_a_forgotten_one_kept_beside() {
    let home = Home::new();
    kept(&home);
    let mut vault = home.vault();
    assert_eq!(vault.previous(), None);
    vault.replace(&other_master(), LIGHT).unwrap();
    assert_eq!(vault.state(), VaultState::Open);
    assert!(vault.entries().is_empty());
    home.vault().unlock(&other_master()).unwrap();
    assert_eq!(vault.previous(), Some(former(&home)));
    // The former one is as it was.
    let mut old = Vault::new(former(&home));
    old.unlock(&master()).unwrap();
    assert_eq!(old.secret(&account()), Some(Secret::from("kept")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(former(&home)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn only_one_former_vault_is_kept() {
    let home = Home::new();
    kept(&home);
    let mut vault = home.vault();
    vault.replace(&other_master(), LIGHT).unwrap();
    vault
        .replace(&Secret::from("a third password"), LIGHT)
        .unwrap();
    // The vault, the one former vault and the note.
    let files = fs::read_dir(home.file().parent().unwrap()).unwrap().count();
    assert_eq!(files, 3);
    let mut old = Vault::new(former(&home));
    assert_eq!(old.unlock(&master()), Err(VaultError::WrongPassword));
    old.unlock(&other_master()).unwrap();
}

#[test]
fn a_file_that_opens_with_nothing_can_give_way_too() {
    for content in ["not a vault", "version = 2\n"] {
        let home = Home::new();
        home.created();
        fs::write(home.file(), content).unwrap();
        home.vault().replace(&other_master(), LIGHT).unwrap();
        assert_eq!(fs::read_to_string(former(&home)).unwrap(), content);
        home.vault().unlock(&other_master()).unwrap();
    }
}

#[test]
fn nothing_is_replaced_unless_the_new_vault_can_be_made() {
    let home = Home::new();
    assert_eq!(
        home.vault().replace(&other_master(), LIGHT),
        Err(VaultError::Absent)
    );
    kept(&home);
    let before = fs::read_to_string(home.file()).unwrap();
    let mut vault = home.vault();
    assert_eq!(
        vault.replace(&Secret::from("seven77"), LIGHT),
        Err(VaultError::TooShort)
    );
    let unreasonable = Cost { lanes: 0, ..LIGHT };
    assert_eq!(
        vault.replace(&other_master(), unreasonable),
        Err(VaultError::Corrupt)
    );
    assert_eq!(vault.previous(), None);
    // Neither the former one nor the new one can be written.
    for blocked in [former(&home), home.file()] {
        let blocking = PathBuf::from(format!("{}.new", blocked.display()));
        fs::create_dir(&blocking).unwrap();
        let error = vault.replace(&other_master(), LIGHT);
        assert!(matches!(error, Err(VaultError::File(_))), "{error:?}");
        assert_eq!(vault.state(), VaultState::Locked);
        assert_eq!(fs::read_to_string(home.file()).unwrap(), before);
        fs::remove_dir(&blocking).unwrap();
    }
}

/// A closed vault still says which folders and servers have a password, never
/// the password itself, and only while nothing else changed the vault.
#[test]
fn a_closed_vault_says_where_a_password_is_kept() {
    let home = Home::new();
    assert_eq!(home.vault().noted(), Some(Vec::new()));
    let mut vault = home.created();
    let id = SecretId::Inventory {
        place: "folder:3".to_owned(),
        account: "alice".to_owned(),
    };
    vault.remember(id.clone(), &Secret::from("sesame")).unwrap();
    vault.remember(account(), &Secret::from("other")).unwrap();
    vault.lock();
    assert_eq!(home.vault().noted(), Some(vec![id]));
    assert_eq!(home.vault().noted_kerberos(), Some(Vec::new()));
    let note = home.file().with_extension("places.toml");
    let written = fs::read_to_string(&note).unwrap();
    assert!(!written.contains("sesame") && !written.contains("server.sgkterm.test"));

    // Rewritten by another hand, the vault may hold something else.
    let later = SystemTime::now() + Duration::from_secs(60);
    let file = fs::File::options().write(true).open(home.file()).unwrap();
    file.set_modified(later).unwrap();
    assert_eq!(home.vault().noted(), None);
}

/// A closed vault says which Kerberos accounts have a password; a note written
/// before they were noted says nothing of them.
#[test]
fn a_closed_vault_says_which_kerberos_accounts_have_a_password() {
    let home = Home::new();
    let mut vault = home.created();
    let kerberos = SecretId::Kerberos("alice@SGKTERM.TEST".to_owned());
    vault.remember(kerberos, &Secret::from("sesame")).unwrap();
    vault.lock();
    let accounts = home.vault().noted_kerberos();
    assert_eq!(accounts, Some(vec!["alice@SGKTERM.TEST".to_owned()]));
    let note = home.file().with_extension("places.toml");
    assert!(!fs::read_to_string(&note).unwrap().contains("sesame"));

    // Before accounts were noted, nothing can be said.
    let later = SystemTime::now() + Duration::from_secs(60);
    fs::write(&note, "kept = []\n").unwrap();
    let file = fs::File::options().write(true).open(&note).unwrap();
    file.set_modified(later).unwrap();
    assert_eq!(home.vault().noted_kerberos(), None);
}
