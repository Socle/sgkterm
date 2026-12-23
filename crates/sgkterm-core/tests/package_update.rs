// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Telling that the package manager knows of a newer version.

use sgkterm_core::package_update::{
    self, candidate_from_apt, candidate_from_dnf, is_newer, should_tell,
};

const APT: &str = "sgkterm:\n  Installed: 0.7.0\n  Candidate: 0.8.0-1\n  Version table:\n";

#[test]
fn the_candidate_of_apt_is_read_without_its_revision() {
    assert_eq!(candidate_from_apt(APT).as_deref(), Some("0.8.0"));
    assert_eq!(
        candidate_from_apt("sgkterm:\n  Candidate: 1:0.9.1-2ubuntu1\n").as_deref(),
        Some("0.9.1")
    );
}

#[test]
fn apt_with_no_candidate_or_no_package_says_nothing() {
    assert_eq!(candidate_from_apt("sgkterm:\n  Candidate: (none)\n"), None);
    assert_eq!(candidate_from_apt(""), None);
    assert_eq!(
        candidate_from_apt("N: Unable to locate package sgkterm\n"),
        None
    );
}

#[test]
fn the_highest_version_dnf_lists_is_the_candidate() {
    assert_eq!(candidate_from_dnf("0.8.0\n").as_deref(), Some("0.8.0"));
    assert_eq!(
        candidate_from_dnf("0.8.0\n0.10.0\n0.9.2\n").as_deref(),
        Some("0.10.0")
    );
    assert_eq!(candidate_from_dnf("\n"), None);
    assert_eq!(candidate_from_dnf("Last metadata expiration check\n"), None);
}

#[test]
fn versions_are_compared_by_number_not_by_text() {
    assert!(is_newer("0.8.0", "0.7.0"));
    assert!(is_newer("0.10.0", "0.9.9"));
    assert!(is_newer("1.0.0", "0.99.0"));
    assert!(is_newer("0.7.1", "0.7.0"));
    assert!(!is_newer("0.7.0", "0.7.0"));
    assert!(!is_newer("0.6.9", "0.7.0"));
    // A revision does not make a version newer, an unreadable one says nothing.
    assert!(!is_newer("0.7.0-2", "0.7.0"));
    assert!(!is_newer("next", "0.7.0"));
}

#[test]
fn a_version_is_told_once() {
    assert!(should_tell("0.8.0", "0.7.0", None));
    assert!(!should_tell("0.8.0", "0.7.0", Some("0.8.0")));
    // A newer one is told again, an older one told before is not.
    assert!(should_tell("0.9.0", "0.7.0", Some("0.8.0")));
    assert!(!should_tell("0.8.0", "0.7.0", Some("0.9.0")));
    // Nothing to tell when up to date.
    assert!(!should_tell("0.7.0", "0.7.0", None));
}

#[test]
fn a_package_manager_is_asked_in_the_language_its_answer_is_read_in() {
    let command = package_update::query("apt-cache", &["policy", "sgkterm"]);

    assert_eq!(command.get_program(), "apt-cache");
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        ["policy", "sgkterm"]
    );
    // Translated, `Candidate:` is another word, and no version would be found.
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == "LC_ALL" && value.is_some_and(|value| value == "C"))
    );
}
