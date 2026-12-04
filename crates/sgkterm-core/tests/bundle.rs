// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running from an application bundle of macOS: the embedded Kerberos is pointed
//! at the files the bundle carries, and the local shells are left as the user's.

use std::{collections::BTreeMap, path::Path};

use sgkterm_core::bundle::{Bundle, restored, system_environment};

const APPLICATION: &str = "/Users/test/Library/Application Support/SGKterm/krb5/app.conf";

const EXECUTABLE: &str = "/Applications/SGKterm.app/Contents/MacOS/sgkterm";

fn bundle() -> Bundle {
    Bundle::of(Path::new(EXECUTABLE)).unwrap()
}

fn environment(inherited: &[(&str, &str)]) -> BTreeMap<String, String> {
    let inherited: BTreeMap<&str, &str> = inherited.iter().copied().collect();
    bundle()
        .environment(
            Path::new("/Users/test/Library/Application Support/SGKterm/bundle.krb5.conf"),
            Path::new(APPLICATION),
            |name| inherited.get(name).map(|value| (*value).to_owned()),
        )
        .unwrap()
        .into_iter()
        .collect()
}

#[test]
fn only_a_program_inside_an_application_runs_from_a_bundle() {
    assert!(Bundle::of(Path::new(EXECUTABLE)).is_some());
    for elsewhere in [
        "/Users/test/sgkterm/target/debug/sgkterm",
        "/Applications/SGKterm.app/sgkterm",
        "/Applications/Contents/MacOS/sgkterm",
        "sgkterm",
    ] {
        assert!(Bundle::of(Path::new(elsewhere)).is_none(), "{elsewhere}");
    }
}

#[test]
fn the_plugins_of_kerberos_are_those_of_the_bundle() {
    assert_eq!(
        bundle().configuration(),
        "[libdefaults]\n    plugin_base_dir = \
         \"/Applications/SGKterm.app/Contents/PlugIns/krb5\"\n"
    );
}

#[test]
fn kerberos_reads_the_bundle_then_the_configuration_of_the_computer() {
    let set = environment(&[("HOME", "/Users/test")]);
    assert_eq!(
        set["KRB5_CONFIG"],
        "/Users/test/Library/Application Support/SGKterm/bundle.krb5.conf\
         :/Users/test/Library/Application Support/SGKterm/krb5/app.conf\
         :/Users/test/Library/Preferences/edu.mit.Kerberos\
         :/Library/Preferences/edu.mit.Kerberos:/etc/krb5.conf"
    );
    // Nothing of the build is looked at.
    assert_eq!(set["GSS_MECH_CONFIG"], "/dev/null");
    assert_eq!(set["OPENSSL_CONF"], "/dev/null");
    assert_eq!(
        set["OPENSSL_MODULES"],
        "/Applications/SGKterm.app/Contents/Frameworks/ossl-modules"
    );
    // A configuration the user designates stays theirs.
    let set = environment(&[("KRB5_CONFIG", "/tmp/krb5.conf")]);
    assert!(set["KRB5_CONFIG"].ends_with("krb5/app.conf:/tmp/krb5.conf"));
}

#[test]
fn a_path_that_cannot_be_listed_changes_nothing() {
    let none = |_: &str| None;
    assert!(
        bundle()
            .environment(
                Path::new("/tmp/a:b/krb5.conf"),
                Path::new(APPLICATION),
                none
            )
            .is_none()
    );
}

#[test]
fn programs_started_from_the_bundle_see_the_environment_of_the_user() {
    for inherited in [
        &[("HOME", "/Users/test")][..],
        &[
            ("KRB5_CONFIG", "/tmp/krb5.conf"),
            ("OPENSSL_CONF", "/tmp/openssl.cnf"),
        ],
    ] {
        let mut now: BTreeMap<String, String> = inherited
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let before = now.clone();
        now.extend(environment(inherited));
        for (name, value) in restored(|name| now.get(name).cloned()) {
            match value {
                Some(value) => now.insert(name, value),
                None => now.remove(&name),
            };
        }
        assert_eq!(now, before);
    }
    // Outside a bundle there is nothing to undo.
    assert!(restored(|_| None).is_empty());
}

#[test]
fn the_licences_of_a_bundle_are_with_it() {
    let bundle = Bundle::of(Path::new("/Apps/SGKterm.app/Contents/MacOS/sgkterm")).unwrap();
    assert_eq!(
        bundle.licences(),
        Path::new("/Apps/SGKterm.app/Contents/Resources/Licenses")
    );
}

/// The environment after a start with `now`.
fn started(now: &BTreeMap<String, String>, set: Vec<(String, String)>) -> BTreeMap<String, String> {
    let mut next = now.clone();
    next.extend(set);
    next
}

fn system(now: &BTreeMap<String, String>) -> Vec<(String, String)> {
    system_environment(
        Path::new("/home/alice/.config/sgkterm/krb5/app.conf"),
        |name| now.get(name).cloned(),
    )
    .unwrap()
}

#[test]
fn without_a_bundle_only_the_files_of_kerberos_change() {
    let user = BTreeMap::from([("OPENSSL_CONF".to_owned(), "/tmp/openssl.cnf".to_owned())]);
    let now = started(&user, system(&user));
    assert_eq!(
        now["KRB5_CONFIG"],
        "/home/alice/.config/sgkterm/krb5/app.conf:/etc/krb5.conf"
    );
    assert_eq!(now["OPENSSL_CONF"], "/tmp/openssl.cnf");
    let mut shell = now.clone();
    for (name, value) in restored(|name| now.get(name).cloned()) {
        match value {
            Some(value) => shell.insert(name, value),
            None => shell.remove(&name),
        };
    }
    assert_eq!(shell, user);
}

#[test]
fn a_second_start_computes_the_same_environment_from_that_of_the_user() {
    for user in [
        BTreeMap::new(),
        BTreeMap::from([("KRB5_CONFIG".to_owned(), "/tmp/krb5.conf".to_owned())]),
    ] {
        let first = started(&user, system(&user));
        assert_eq!(started(&first, system(&first)), first);
    }
}

#[test]
fn an_environment_inherited_from_another_folder_is_not_trusted() {
    let user = BTreeMap::new();
    let other = system_environment(Path::new("/elsewhere/app.conf"), |_| None).unwrap();
    let inherited = started(&user, other);
    assert_eq!(
        started(&inherited, system(&inherited))["KRB5_CONFIG"],
        "/home/alice/.config/sgkterm/krb5/app.conf:/etc/krb5.conf"
    );
}
