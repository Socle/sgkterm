// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One SGKterm at a time for a folder, and starting one from the files of
//! another.

use std::{fs, path::Path};

use sgkterm_core::{
    edition::Edition,
    instance::{
        Claim, ClaimError, copy_data, holds_files, is_first_start, mark_started, take_over,
    },
};

#[test]
fn a_folder_is_claimed_by_one_at_a_time() {
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path().join("deeper/still");
    // The folder is made if need be.
    let first = Claim::of(&place).unwrap();
    assert!(matches!(Claim::of(&place), Err(ClaimError::AlreadyOpen)));
    drop(first);
    Claim::of(&place).unwrap();
}

fn write(folder: &Path, name: &str, content: &str) {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

#[test]
fn a_folder_without_files_of_the_user_is_at_its_first_start_once() {
    let folder = tempfile::tempdir().unwrap();
    assert!(is_first_start(&folder.path().join("absent")));
    let _claim = Claim::of(folder.path()).unwrap();
    // What SGKterm makes on its own does not count.
    write(folder.path(), "bundle.krb5.conf", "[libdefaults]");
    write(folder.path(), "window.toml", "");
    assert!(is_first_start(folder.path()));
    mark_started(folder.path()).unwrap();
    assert!(!is_first_start(folder.path()));

    let used = tempfile::tempdir().unwrap();
    write(used.path(), "settings.toml", "");
    assert!(!is_first_start(used.path()));
}

#[test]
fn the_files_of_another_are_copied_without_what_is_its_own() {
    let from = tempfile::tempdir().unwrap();
    write(from.path(), "organisation.toml", "version = 1");
    write(from.path(), "themes/mine.itermcolors", "<plist/>");
    // What belongs to the one running there stays there.
    let _there = Claim::of(from.path()).unwrap();
    write(from.path(), "bundle.krb5.conf", "theirs");
    write(from.path(), "window.toml", "theirs");

    let to = tempfile::tempdir().unwrap();
    let into = to.path().join("new");
    assert_eq!(copy_data(from.path(), &into).unwrap(), None);
    let read = |name: &str| fs::read_to_string(into.join(name)).ok();
    assert_eq!(read("organisation.toml").as_deref(), Some("version = 1"));
    assert_eq!(read("themes/mine.itermcolors").as_deref(), Some("<plist/>"));
    assert_eq!(read("bundle.krb5.conf"), None);
    assert_eq!(read("window.toml"), None);
    Claim::of(&into).unwrap();
}

#[test]
fn files_already_there_are_kept_aside_never_written_over() {
    let from = tempfile::tempdir().unwrap();
    write(from.path(), "organisation.toml", "theirs");
    let to = tempfile::tempdir().unwrap();
    let into = to.path().join("SGKterm Dev");
    write(&into, "organisation.toml", "mine");
    write(&into, "snippets.toml", "mine too");
    write(&into, "window.toml", "kept");
    let _claim = Claim::of(&into).unwrap();
    for (rank, kept) in [(1, "mine"), (2, "theirs")] {
        let aside = copy_data(from.path(), &into).unwrap().unwrap();
        assert_eq!(
            aside,
            to.path().join(format!("SGKterm Dev before copy {rank}"))
        );
        assert_eq!(
            fs::read_to_string(aside.join("organisation.toml")).unwrap(),
            kept
        );
        assert_eq!(
            fs::read_to_string(into.join("organisation.toml")).unwrap(),
            "theirs"
        );
        // What the other does not have is not left to be mistaken for its.
        assert!(!into.join("snippets.toml").exists());
        assert_eq!(
            fs::read_to_string(into.join("window.toml")).unwrap(),
            "kept"
        );
    }
}

#[test]
fn nothing_moves_without_files_to_copy() {
    let to = tempfile::tempdir().unwrap();
    write(to.path(), "settings.toml", "mine");
    assert!(copy_data(Path::new("/nonexistent/sgkterm"), to.path()).is_err());
    assert_eq!(
        fs::read_to_string(to.path().join("settings.toml")).unwrap(),
        "mine"
    );
}

#[cfg(unix)]
#[test]
fn a_copy_stays_readable_by_its_owner_alone_and_follows_no_link() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let from = tempfile::tempdir().unwrap();
    write(from.path(), "vault.toml", "secret");
    fs::set_permissions(
        from.path().join("vault.toml"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    symlink("/etc/hosts", from.path().join("elsewhere")).unwrap();
    let to = tempfile::tempdir().unwrap();
    let into = to.path().join("new");
    copy_data(from.path(), &into).unwrap();
    let mode = fs::metadata(into.join("vault.toml"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!into.join("elsewhere").exists());
}

#[test]
fn only_a_folder_holding_something_of_the_user_is_one_to_start_from() {
    let folder = tempfile::tempdir().unwrap();
    let place = |name: &str| folder.path().join(name);
    // One made by an instance that was started, but where nothing was kept.
    write(&place("empty"), "window.toml", "");
    mark_started(&place("empty")).unwrap();
    write(&place("used"), "settings.toml", "");
    assert!(!holds_files(&place("absent")));
    assert!(!holds_files(&place("empty")));
    assert!(holds_files(&place("used")));
}

#[test]
fn only_a_build_made_to_be_tried_may_start_from_the_files_of_the_published_one() {
    let home = Path::new("/home/test");
    // The published one never starts from files made to try changes.
    assert_eq!(Edition::Published.source("macos", home, None), None);
    assert_eq!(
        Edition::Trial.source("macos", home, None),
        Some(home.join("Library/Application Support/SGKterm"))
    );
    assert_eq!(
        Edition::Trial.source("linux", home, None),
        Some(home.join(".config/sgkterm"))
    );
}

#[test]
fn the_published_application_of_linux_takes_over_the_folder_it_used_by_mistake() {
    let home = Path::new("/home/test");
    // Version 0.1.0 was packaged for Linux as a build made to be tried.
    assert_eq!(
        Edition::Published.formerly("linux", home, None),
        Some(home.join(".config/sgkterm-dev"))
    );
    assert_eq!(
        Edition::Published.formerly("linux", home, Some(Path::new("/elsewhere"))),
        Some(Path::new("/elsewhere/sgkterm-dev").to_owned())
    );
    assert_eq!(Edition::Published.formerly("macos", home, None), None);
    assert_eq!(Edition::Trial.formerly("linux", home, None), None);
}

#[test]
fn the_former_folder_is_copied_once_into_a_new_one_and_left_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("former"), folder.path().join("new"));
    // Nothing to take over.
    assert!(!take_over(&from, &to).unwrap());
    assert!(!to.exists());
    write(&from, "settings.toml", "kept");
    // Claimed by the one starting, which is no file of the user.
    let _claim = Claim::of(&to).unwrap();
    assert!(take_over(&from, &to).unwrap());
    assert_eq!(
        fs::read_to_string(to.join("settings.toml")).unwrap(),
        "kept"
    );
    assert_eq!(
        fs::read_to_string(from.join("settings.toml")).unwrap(),
        "kept"
    );
    // Not again: what is there now is the user's.
    write(&from, "settings.toml", "older");
    assert!(!take_over(&from, &to).unwrap());
    assert_eq!(
        fs::read_to_string(to.join("settings.toml")).unwrap(),
        "kept"
    );
}

#[test]
fn a_folder_already_used_takes_nothing_over() {
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("former"), folder.path().join("new"));
    write(&from, "settings.toml", "former");
    // Started once, then emptied by the user: not filled again.
    mark_started(&to).unwrap();
    assert!(!take_over(&from, &to).unwrap());
    assert!(!to.join("settings.toml").exists());
}
