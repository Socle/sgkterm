// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeping the files of several computers alike through a shared folder
//! (iCloud Drive, Google Drive): sealed with a passphrase, never merged behind
//! the user's back.

use std::{fs, path::Path};

use sgkterm_core::{
    file_sync::{
        Action, Carried, Dataset, Device, Done, Folder, Moment, Resolution, State, SyncError,
        carry, fingerprint, finish, install, pass_over, plan, prepare, prepare_kept, replace,
        turn_off,
    },
    ssh::Secret,
    vault::Cost,
};

/// Cheap enough for a test, which only checks what is done with the cost.
const COST: Cost = Cost {
    memory_kib: 64,
    iterations: 1,
    lanes: 1,
};

fn pass(text: &str) -> Secret {
    Secret::from(text)
}

fn created(folder: &Path) -> Folder {
    Folder::create(folder, &pass("correct horse"), COST).unwrap()
}

#[test]
fn a_folder_is_set_up_once_and_opened_with_its_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Folder::open(dir.path(), &pass("correct horse")),
        Err(SyncError::NotSet)
    ));
    created(dir.path());
    assert!(matches!(
        Folder::create(dir.path(), &pass("another one"), COST),
        Err(SyncError::AlreadySet)
    ));
    assert!(matches!(
        Folder::open(dir.path(), &pass("wrong passphrase")),
        Err(SyncError::WrongPassphrase)
    ));
    Folder::open(dir.path(), &pass("correct horse")).unwrap();
}

#[test]
fn a_passphrase_too_short_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Folder::create(dir.path(), &pass("short"), COST),
        Err(SyncError::TooShort)
    ));
}

#[test]
fn what_is_written_is_sealed_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    assert_eq!(folder.read(Dataset::Inventory).unwrap(), None);
    let first = folder
        .write(Dataset::Inventory, b"[[server]]\nname = \"web\"\n")
        .unwrap();
    let file = fs::read(dir.path().join("inventory.sgksync")).unwrap();
    assert!(!String::from_utf8_lossy(&file).contains("web"));
    assert_eq!(
        folder.read(Dataset::Inventory).unwrap().unwrap().as_slice(),
        b"[[server]]\nname = \"web\"\n"
    );
    assert_eq!(
        folder.revision(Dataset::Inventory).unwrap(),
        Some(first.clone())
    );
    // The same content is not the same file: every writing has its own nonce.
    let second = folder
        .write(Dataset::Inventory, b"[[server]]\nname = \"web\"\n")
        .unwrap();
    assert_ne!(first, second);
}

#[test]
fn the_files_are_for_their_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    folder
        .write(Dataset::Settings, b"history_lines = 10\n")
        .unwrap();
    for name in ["sync.toml", "settings.sgksync"] {
        let mode = fs::metadata(dir.path().join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}

#[test]
fn a_file_changed_cut_or_moved_to_another_dataset_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    folder.write(Dataset::Inventory, b"inventory").unwrap();
    let path = dir.path().join("inventory.sgksync");
    let good = fs::read(&path).unwrap();

    let mut changed = good.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&path, &changed).unwrap();
    assert!(matches!(
        folder.read(Dataset::Inventory),
        Err(SyncError::Tampered)
    ));

    fs::write(&path, &good[..good.len() - 3]).unwrap();
    assert!(matches!(
        folder.read(Dataset::Inventory),
        Err(SyncError::Tampered)
    ));

    fs::write(&path, b"not a sealed file").unwrap();
    assert!(matches!(
        folder.read(Dataset::Inventory),
        Err(SyncError::Tampered)
    ));

    // A sealed file is bound to what it holds.
    fs::write(dir.path().join("snippets.sgksync"), &good).unwrap();
    assert!(matches!(
        folder.read(Dataset::Snippets),
        Err(SyncError::Tampered)
    ));
}

#[test]
fn a_file_larger_than_anything_kept_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    let file = fs::File::create(dir.path().join("vault.sgksync")).unwrap();
    file.set_len(200 * 1024 * 1024).unwrap();
    assert!(matches!(
        folder.read(Dataset::Vault),
        Err(SyncError::Tampered)
    ));
}

#[test]
fn the_cost_a_header_asks_is_not_followed_beyond_reason() {
    let dir = tempfile::tempdir().unwrap();
    created(dir.path());
    let header = dir.path().join("sync.toml");
    let text = fs::read_to_string(&header).unwrap();
    let text = text.replace("memory_kib = 64", "memory_kib = 4000000000");
    fs::write(&header, text).unwrap();
    assert!(matches!(
        Folder::open(dir.path(), &pass("correct horse")),
        Err(SyncError::Tampered)
    ));
}

#[test]
fn the_previous_version_is_kept_beside_the_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    folder.write(Dataset::Snippets, b"one").unwrap();
    folder.write(Dataset::Snippets, b"two").unwrap();
    let before = fs::read(dir.path().join("snippets.sgksync.before")).unwrap();
    // It is the first, sealed as it was.
    fs::rename(
        dir.path().join("snippets.sgksync.before"),
        dir.path().join("snippets.sgksync"),
    )
    .unwrap();
    assert_eq!(
        folder.read(Dataset::Snippets).unwrap().unwrap().as_slice(),
        b"one"
    );
    assert!(!before.is_empty());
}

#[test]
fn only_five_kinds_of_files_travel_and_never_the_tickets() {
    let names: Vec<&str> = Dataset::ALL.iter().map(|dataset| dataset.name()).collect();
    assert_eq!(
        names,
        ["inventory", "snippets", "settings", "vault", "kerberos"]
    );
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    for dataset in Dataset::ALL {
        folder.write(dataset, b"x").unwrap();
    }
    let mut found: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "inventory.sgksync",
            "kerberos.sgksync",
            "settings.sgksync",
            "snippets.sgksync",
            "sync.toml",
            "vault.sgksync"
        ]
    );
}

fn unseen() -> State {
    State::default()
}

fn what(folder: &Folder, state: &State, local: Option<&[u8]>) -> Action {
    plan(folder, state, Dataset::Inventory, local).unwrap()
}

#[test]
fn nothing_on_either_side_is_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    assert_eq!(what(&folder, &unseen(), None), Action::Nothing);
}

#[test]
fn a_first_file_goes_where_the_other_side_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    assert_eq!(what(&folder, &unseen(), Some(b"mine")), Action::Push);
    folder.write(Dataset::Inventory, b"theirs").unwrap();
    assert_eq!(what(&folder, &unseen(), None), Action::Pull);
}

#[test]
fn two_computers_meeting_for_the_first_time_with_different_files_are_asked() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    folder.write(Dataset::Inventory, b"theirs").unwrap();
    assert_eq!(what(&folder, &unseen(), Some(b"mine")), Action::Conflict);
    // The same content on both sides is no conflict.
    assert_eq!(what(&folder, &unseen(), Some(b"theirs")), Action::Nothing);
}

#[test]
fn after_a_synchronisation_the_side_that_changed_wins_and_both_changing_is_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    let mut state = State::default();
    let revision = folder.write(Dataset::Inventory, b"v1").unwrap();
    state.record(Dataset::Inventory, &revision, b"v1");
    assert_eq!(what(&folder, &state, Some(b"v1")), Action::Nothing);
    // This computer changed.
    assert_eq!(what(&folder, &state, Some(b"v2")), Action::Push);
    // The other one changed.
    folder.write(Dataset::Inventory, b"v3").unwrap();
    assert_eq!(what(&folder, &state, Some(b"v1")), Action::Pull);
    // Both.
    assert_eq!(what(&folder, &state, Some(b"v2")), Action::Conflict);
    // Both, to the same.
    assert_eq!(what(&folder, &state, Some(b"v3")), Action::Nothing);
}

#[test]
fn a_file_deleted_from_the_folder_is_sent_again_never_deleted_here() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    let mut state = State::default();
    let revision = folder.write(Dataset::Inventory, b"v1").unwrap();
    state.record(Dataset::Inventory, &revision, b"v1");
    fs::remove_file(dir.path().join("inventory.sgksync")).unwrap();
    assert_eq!(what(&folder, &state, Some(b"v1")), Action::Push);
    assert_eq!(what(&folder, &state, None), Action::Nothing);
}

#[test]
fn the_memory_of_a_computer_is_a_file_that_comes_back_the_same() {
    let mut state = State::default();
    state.record(Dataset::Settings, "abc", b"x");
    let text = state.render();
    assert_eq!(State::parse(&text).unwrap(), state);
    assert!(State::parse("surprise = true").is_err());
    assert!(State::parse("not toml at all [").is_err());
    assert_eq!(State::parse("").unwrap(), State::default());
    assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
    assert_eq!(fingerprint(b"a"), fingerprint(b"a"));
}

#[test]
fn carrying_over_sends_at_once_and_receives_only_once_it_is_written_here() {
    let dir = tempfile::tempdir().unwrap();
    let folder = created(dir.path());
    let mut state = State::default();
    let d = Dataset::Inventory;
    // Sending is remembered.
    let done = carry(&folder, &mut state, d, Action::Push, Some(b"v1")).unwrap();
    assert_eq!(done, Carried::Done);
    assert_eq!(
        plan(&folder, &state, d, Some(b"v1")).unwrap(),
        Action::Nothing
    );
    // The other computer sends, this one receives, and remembers once written.
    let other = folder.write(d, b"v2").unwrap();
    let Carried::Received { bytes, revision } =
        carry(&folder, &mut state, d, Action::Pull, Some(b"v1")).unwrap()
    else {
        panic!("nothing received");
    };
    assert_eq!(
        (bytes.as_slice(), revision.as_str()),
        (&b"v2"[..], other.as_str())
    );
    // Not written: the old file must not go back over the new one.
    assert_eq!(plan(&folder, &state, d, Some(b"v1")).unwrap(), Action::Pull);
    state.record(d, &revision, &bytes);
    assert_eq!(
        plan(&folder, &state, d, Some(b"v2")).unwrap(),
        Action::Nothing
    );
    // An undecided conflict is never carried.
    assert!(matches!(
        carry(&folder, &mut state, d, Action::Conflict, Some(b"v2")),
        Err(SyncError::Undecided)
    ));
    // Alike on both sides without a memory: remembered, nothing moves.
    let mut fresh = State::default();
    carry(&folder, &mut fresh, d, Action::Nothing, Some(b"v2")).unwrap();
    assert_eq!(
        plan(&folder, &fresh, d, Some(b"v2")).unwrap(),
        Action::Nothing
    );
}

#[test]
fn what_a_computer_keeps_is_a_file_that_comes_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sync.toml");
    assert_eq!(Device::load(&file).unwrap(), Device::default());
    let mut device = Device::default();
    device.folder = "/cloud/SGKterm".to_owned();
    device.vault = true;
    device.state.record(Dataset::Settings, "abc", b"x");
    device.save(&file).unwrap();
    assert_eq!(Device::load(&file).unwrap(), device);
    fs::write(&file, "surprise = 1").unwrap();
    assert!(Device::load(&file).is_err());
}

#[test]
fn a_file_received_replaces_the_local_one_which_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    install(&file, b"first").unwrap();
    assert!(!dir.path().join("settings.toml.before-sync").exists());
    install(&file, b"second").unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"second");
    assert_eq!(
        fs::read(dir.path().join("settings.toml.before-sync")).unwrap(),
        b"first"
    );
}

#[test]
fn each_kind_is_the_file_of_the_application_it_is_named_for() {
    let files: Vec<&str> = Dataset::ALL
        .iter()
        .map(|dataset| dataset.local_file())
        .collect();
    assert_eq!(
        files,
        [
            "organisation.toml",
            "snippets.toml",
            "settings.toml",
            "vault.toml",
            "kerberos.toml"
        ]
    );
}

/// A computer: the folder of its files.
struct Computer(tempfile::TempDir);

impl Computer {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.path().join(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.path().join(name)).unwrap_or_default()
    }

    fn sync(
        &self,
        shared: &Path,
        vault: bool,
        choice: Option<Resolution>,
    ) -> Result<Vec<(Dataset, Done)>, SyncError> {
        let prepared = prepare(
            self.0.path(),
            &shared.display().to_string(),
            &pass("correct horse"),
            &pass("correct horse"),
            vault,
            COST,
        )?;
        finish(self.0.path(), prepared, choice)
    }
}

#[test]
fn two_computers_share_their_files_through_the_folder() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("organisation.toml", "version = 1\n");
    one.write("snippets.toml", "version = 1\n# s\n");
    one.write("vault.toml", "secrets\n");
    // The first sends what it has; the vault only if asked.
    let done = one.sync(shared.path(), false, None).unwrap();
    assert_eq!(
        done,
        [
            (Dataset::Inventory, Done::Sent),
            (Dataset::Snippets, Done::Sent),
            (Dataset::Settings, Done::Alike),
        ]
    );
    assert!(!shared.path().join("vault.sgksync").exists());
    // The second receives, and has nothing to send back.
    let done = two.sync(shared.path(), false, None).unwrap();
    assert_eq!(done[0], (Dataset::Inventory, Done::Received));
    assert_eq!(two.read("organisation.toml"), "version = 1\n");
    assert_eq!(two.read("snippets.toml"), "version = 1\n# s\n");
    assert_eq!(two.read("settings.toml"), "");
    // Again: nothing moves.
    let again = two.sync(shared.path(), false, None).unwrap();
    assert!(
        again.iter().all(|(_, done)| *done == Done::Alike),
        "{again:?}"
    );
    // The second changes, the first receives.
    two.write("snippets.toml", "version = 1\n# s2\n");
    two.sync(shared.path(), false, None).unwrap();
    let done = one.sync(shared.path(), false, None).unwrap();
    assert_eq!(done[1], (Dataset::Snippets, Done::Received));
    assert_eq!(one.read("snippets.toml"), "version = 1\n# s2\n");
    assert_eq!(one.read("snippets.toml.before-sync"), "version = 1\n# s\n");
}

#[test]
fn a_file_changed_on_both_sides_waits_for_the_choice_and_keeps_the_loser() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("settings.toml", "history_lines = 1\n");
    one.sync(shared.path(), false, None).unwrap();
    two.sync(shared.path(), false, None).unwrap();
    one.write("settings.toml", "history_lines = 2\n");
    two.write("settings.toml", "history_lines = 3\n");
    one.sync(shared.path(), false, None).unwrap();
    // Nothing is decided for the user.
    let prepared = prepare(
        two.0.path(),
        &shared.path().display().to_string(),
        &pass("correct horse"),
        &pass("correct horse"),
        false,
        COST,
    )
    .unwrap();
    assert_eq!(prepared.conflicts(), [Dataset::Settings]);
    assert!(matches!(
        finish(two.0.path(), prepared, None),
        Err(SyncError::Undecided)
    ));
    assert_eq!(two.read("settings.toml"), "history_lines = 3\n");
    // Taking the folder's.
    let done = two
        .sync(shared.path(), false, Some(Resolution::TakeTheirs))
        .unwrap();
    assert!(done.contains(&(Dataset::Settings, Done::ReceivedOnChoice)));
    assert_eq!(two.read("settings.toml"), "history_lines = 2\n");
    assert_eq!(two.read("settings.toml.before-sync"), "history_lines = 3\n");
    // Keeping one's own, on the other side.
    one.write("settings.toml", "history_lines = 4\n");
    two.write("settings.toml", "history_lines = 5\n");
    two.sync(shared.path(), false, None).unwrap();
    let done = one
        .sync(shared.path(), false, Some(Resolution::KeepMine))
        .unwrap();
    assert!(done.contains(&(Dataset::Settings, Done::SentOnChoice)));
    assert_eq!(one.read("settings.toml"), "history_lines = 4\n");
    assert!(shared.path().join("settings.sgksync.before").exists());
}

#[test]
fn the_vault_travels_only_when_asked_and_as_it_is() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("vault.toml", VAULT);
    one.sync(shared.path(), true, None).unwrap();
    two.sync(shared.path(), true, None).unwrap();
    assert_eq!(two.read("vault.toml"), VAULT);
}

#[test]
fn a_synchronisation_that_cannot_start_changes_nothing() {
    let shared = tempfile::tempdir().unwrap();
    let one = Computer::new();
    one.write("settings.toml", "history_lines = 1\n");
    let attempt = |shared: &str, passphrase: &str, confirm: &str| {
        prepare(
            one.0.path(),
            shared,
            &pass(passphrase),
            &pass(confirm),
            false,
            COST,
        )
        .err()
    };
    let there = shared.path().display().to_string();
    assert_eq!(
        attempt("", "correct horse", "correct horse"),
        Some(SyncError::NoFolder)
    );
    assert_eq!(
        attempt("/nonexistent/sgkterm", "correct horse", "correct horse"),
        Some(SyncError::NoFolder)
    );
    // The first time, the passphrase is typed twice.
    assert_eq!(
        attempt(&there, "correct horse", "correct hose"),
        Some(SyncError::Mismatch)
    );
    assert!(!shared.path().join("sync.toml").exists());
    one.sync(shared.path(), false, None).unwrap();
    // Afterwards, a wrong one opens nothing.
    assert_eq!(
        attempt(&there, "wrong passphrase", "wrong passphrase"),
        Some(SyncError::WrongPassphrase)
    );
    // No memory was kept of what did not happen.
    assert!(!one.0.path().join("organisation.toml").exists());
}

impl Computer {
    /// Synchronises with the passphrase, then keeps its key to go on alone.
    fn turn_on(&self, shared: &Path, passphrase: &str) {
        let mut prepared = prepare(
            self.0.path(),
            &shared.display().to_string(),
            &pass(passphrase),
            &pass(passphrase),
            false,
            COST,
        )
        .unwrap();
        prepared.keep_key(true);
        finish(self.0.path(), prepared, None).unwrap();
    }

    fn device(&self) -> Device {
        Device::load(&self.0.path().join("sync.toml")).unwrap()
    }
}

#[test]
fn turned_on_a_computer_goes_on_without_the_passphrase() {
    let shared = tempfile::tempdir().unwrap();
    let one = Computer::new();
    one.write("snippets.toml", "one\n");
    one.turn_on(shared.path(), "correct horse");
    assert!(one.device().automatic());
    // The key is kept, the passphrase is not, and neither shows when told.
    let kept = one.read("sync.toml");
    assert!(!kept.contains("correct horse"), "{kept}");
    let told = format!("{:?}", one.device());
    let key = kept
        .lines()
        .find_map(|line| line.strip_prefix("key = "))
        .unwrap()
        .trim_matches('"');
    assert!(!told.contains(key), "{told}");
    // Nothing of the key goes to the shared folder.
    for entry in fs::read_dir(shared.path()).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(key));
    }
    finish(one.0.path(), prepare_kept(one.0.path()).unwrap(), None).unwrap();
}

#[test]
fn a_synchronisation_by_hand_keeps_no_key_and_turning_off_forgets_it() {
    let shared = tempfile::tempdir().unwrap();
    let one = Computer::new();
    one.sync(shared.path(), false, None).unwrap();
    assert!(!one.device().automatic());
    assert!(matches!(prepare_kept(one.0.path()), Err(SyncError::NotSet)));
    one.turn_on(shared.path(), "correct horse");
    turn_off(one.0.path()).unwrap();
    assert!(!one.device().automatic());
    assert!(!one.read("sync.toml").contains("key"));
    // The folder is remembered for the next time.
    assert_eq!(one.device().folder, shared.path().display().to_string());
}

#[test]
fn at_the_start_what_changed_goes_both_ways_and_a_conflict_waits() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("organisation.toml", "version = 1\n# a\n");
    one.write("snippets.toml", "version = 1\n# s\n");
    one.turn_on(shared.path(), "correct horse");
    two.turn_on(shared.path(), "correct horse");
    two.write("organisation.toml", "version = 1\n# from two\n");
    pass_over(two.0.path(), Moment::Running).unwrap();
    one.write("snippets.toml", "version = 1\n# from one\n");
    let outcome = pass_over(one.0.path(), Moment::Starting).unwrap();
    assert_eq!(outcome.received, [Dataset::Inventory]);
    assert_eq!(outcome.sent, [Dataset::Snippets]);
    assert!(outcome.conflicts.is_empty() && outcome.waiting.is_empty());
    assert_eq!(one.read("organisation.toml"), "version = 1\n# from two\n");
    // Changed on both sides: neither is touched.
    one.write("organisation.toml", "version = 1\n# mine\n");
    two.write("organisation.toml", "version = 1\n# theirs\n");
    pass_over(two.0.path(), Moment::Running).unwrap();
    for moment in [Moment::Starting, Moment::Running] {
        let outcome = pass_over(one.0.path(), moment).unwrap();
        assert_eq!(outcome.conflicts, [Dataset::Inventory], "{moment:?}");
        assert_eq!(one.read("organisation.toml"), "version = 1\n# mine\n");
    }
}

#[test]
fn while_running_nothing_is_written_over_what_the_application_holds() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("snippets.toml", "version = 1\n# s\n");
    one.turn_on(shared.path(), "correct horse");
    two.turn_on(shared.path(), "correct horse");
    two.write("snippets.toml", "version = 1\n# newer\n");
    let outcome = pass_over(two.0.path(), Moment::Running).unwrap();
    assert_eq!(outcome.sent, [Dataset::Snippets]);
    for _ in 0..2 {
        let outcome = pass_over(one.0.path(), Moment::Running).unwrap();
        assert_eq!(outcome.waiting, [Dataset::Snippets]);
        assert!(outcome.received.is_empty());
        assert_eq!(one.read("snippets.toml"), "version = 1\n# s\n");
    }
    // Nothing to do leaves its memory as it was.
    let before = fs::metadata(two.0.path().join("sync.toml"))
        .unwrap()
        .modified()
        .unwrap();
    pass_over(two.0.path(), Moment::Running).unwrap();
    let after = fs::metadata(two.0.path().join("sync.toml"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn a_passphrase_is_changed_by_replacing_the_folder_and_the_others_are_told() {
    let shared = tempfile::tempdir().unwrap();
    let (one, two) = (Computer::new(), Computer::new());
    one.write("snippets.toml", "version = 1\n# s\n");
    one.turn_on(shared.path(), "correct horse");
    two.turn_on(shared.path(), "correct horse");
    one.write("snippets.toml", "version = 1\n# s2\n");
    pass_over(one.0.path(), Moment::Running).unwrap();
    // Another passphrase alone changes nothing.
    let refused = |passphrase: &str| {
        prepare(
            one.0.path(),
            &shared.path().display().to_string(),
            &pass(passphrase),
            &pass(passphrase),
            false,
            COST,
        )
    };
    assert!(matches!(
        refused("another battery"),
        Err(SyncError::WrongPassphrase)
    ));
    // Replacing asks twice, and leaves nothing sealed by the old one.
    let replace_with = |passphrase: &str, confirm: &str| {
        replace(
            &shared.path().display().to_string(),
            &pass(passphrase),
            &pass(confirm),
            COST,
        )
    };
    assert_eq!(
        replace_with("another battery", "other"),
        Err(SyncError::Mismatch)
    );
    assert_eq!(replace_with("short", "short"), Err(SyncError::TooShort));
    Folder::open(shared.path(), &pass("correct horse")).unwrap();
    replace_with("another battery", "another battery").unwrap();
    assert!(!shared.path().join("snippets.sgksync").exists());
    assert!(!shared.path().join("snippets.sgksync.before").exists());
    one.turn_on(shared.path(), "another battery");
    assert!(shared.path().join("snippets.sgksync").exists());
    assert!(matches!(
        pass_over(two.0.path(), Moment::Running),
        Err(SyncError::WrongPassphrase)
    ));
    assert_eq!(two.read("snippets.toml"), "version = 1\n# s\n");
}

#[test]
fn replacing_leaves_alone_what_is_not_of_sgkterm() {
    let shared = tempfile::tempdir().unwrap();
    created(shared.path());
    fs::write(shared.path().join("notes.txt"), "mine").unwrap();
    replace(
        &shared.path().display().to_string(),
        &pass("another battery"),
        &pass("another battery"),
        COST,
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(shared.path().join("notes.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn the_kerberos_configuration_travels_and_waits_for_an_agreement_there() {
    use sgkterm_core::kerberos_config::{Configuration, Store};

    let shared = tempfile::tempdir().unwrap();
    let folder = created(shared.path());
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let written = Configuration {
        text: "[libdefaults]\n    default_realm = EXAMPLE.TEST\n".into(),
        certificates: Vec::new(),
    };
    Store::new(here.path()).save(&written).unwrap();
    let local = fs::read(here.path().join(Dataset::Kerberos.local_file())).unwrap();
    carry(
        &folder,
        &mut State::default(),
        Dataset::Kerberos,
        Action::Push,
        Some(&local),
    )
    .unwrap();
    let Carried::Received { bytes, .. } = carry(
        &folder,
        &mut State::default(),
        Dataset::Kerberos,
        Action::Pull,
        None,
    )
    .unwrap() else {
        panic!("nothing came");
    };
    fs::write(
        there.path().join(Dataset::Kerberos.local_file()),
        bytes.as_slice(),
    )
    .unwrap();
    let store = Store::new(there.path());
    assert!(store.pending());
    assert!(!store.produced().exists());
    assert!(Dataset::ALL.contains(&Dataset::Kerberos));
}

/// A vault with nothing in it, as the application writes one.
const VAULT: &str = r#"version = 1

[password]
memory_kib = 64
iterations = 1
lanes = 1
salt = "AAAA"
nonce = "AAAA"
sealed_key = "AAAA"

[secrets]
nonce = "AAAA"
data = "AAAA"
"#;

/// What a newer version could write, for each kind that is read as a format.
const NEWER: [(Dataset, &str); 4] = [
    (Dataset::Inventory, "version = 999\n"),
    (Dataset::Snippets, "version = 999\n"),
    (Dataset::Settings, "a_setting_of_tomorrow = true\n"),
    (Dataset::Vault, "version = 999\n"),
];

#[test]
fn a_file_this_version_cannot_read_is_neither_received_nor_written_over() {
    for (dataset, newer) in NEWER {
        let shared = tempfile::tempdir().unwrap();
        let folder = created(shared.path());
        let one = Computer::new();
        let sent = folder.write(dataset, newer.as_bytes()).unwrap();
        // A computer that has none of its own, then one that has.
        for mine in [None, Some("# mine\n")] {
            if let Some(mine) = mine {
                one.write(dataset.local_file(), mine);
            }
            for choice in [
                None,
                Some(Resolution::KeepMine),
                Some(Resolution::TakeTheirs),
            ] {
                let done = one.sync(shared.path(), true, choice).unwrap();
                assert!(done.contains(&(dataset, Done::Unreadable)), "{done:?}");
                assert_eq!(one.read(dataset.local_file()), mine.unwrap_or_default());
                assert_eq!(folder.revision(dataset).unwrap().as_ref(), Some(&sent));
            }
        }
    }
}

#[test]
fn alone_an_unreadable_file_is_told_and_left_where_it_is() {
    let shared = tempfile::tempdir().unwrap();
    let one = Computer::new();
    one.write("organisation.toml", "version = 1\n");
    one.turn_on(shared.path(), "correct horse");
    let folder = Folder::open(shared.path(), &pass("correct horse")).unwrap();
    let sent = folder
        .write(Dataset::Inventory, b"version = 999\n")
        .unwrap();
    // Changed here or not, at the start or while running.
    for mine in ["version = 1\n", "version = 1\n# changed\n"] {
        one.write("organisation.toml", mine);
        for moment in [Moment::Starting, Moment::Running] {
            let outcome = pass_over(one.0.path(), moment).unwrap();
            assert_eq!(outcome.unreadable, [Dataset::Inventory], "{moment:?}");
            assert!(outcome.sent.is_empty() && outcome.received.is_empty());
            assert!(outcome.waiting.is_empty() && outcome.conflicts.is_empty());
            assert_eq!(one.read("organisation.toml"), mine);
        }
    }
    assert_eq!(folder.revision(Dataset::Inventory).unwrap(), Some(sent));
}

#[test]
fn a_file_that_became_unreadable_after_the_choice_was_asked_is_not_installed() {
    let shared = tempfile::tempdir().unwrap();
    let folder = created(shared.path());
    let one = Computer::new();
    folder
        .write(Dataset::Settings, b"history_lines = 2\n")
        .unwrap();
    one.write("settings.toml", "history_lines = 3\n");
    let prepared = prepare(
        one.0.path(),
        &shared.path().display().to_string(),
        &pass("correct horse"),
        &pass("correct horse"),
        false,
        COST,
    )
    .unwrap();
    folder
        .write(Dataset::Settings, b"a_setting_of_tomorrow = true\n")
        .unwrap();
    let done = finish(one.0.path(), prepared, Some(Resolution::TakeTheirs)).unwrap();
    assert!(done.contains(&(Dataset::Settings, Done::Unreadable)));
    assert_eq!(one.read("settings.toml"), "history_lines = 3\n");
}
