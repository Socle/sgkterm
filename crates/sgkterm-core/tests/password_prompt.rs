// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Recognising the password prompts of `sudo` and `su`, and nothing else.

use sgkterm_core::{
    i18n::{Language, Text},
    password_prompt::{Asker, Offer, offer, recognise, secret_ids, to_fill},
    ssh::Hop,
    vault::{SecretId, VaultState},
};

#[test]
fn the_prompts_of_sudo_are_recognised_in_every_language() {
    for line in [
        "[sudo] password for alice:",
        "[sudo] password for alice: ",
        "[sudo] Mot de passe de alice :",
        "[sudo] contraseña para alice:",
        "[sudo] Passwort für alice:",
    ] {
        assert_eq!(recognise(line), Some(Asker::Sudo), "{line:?}");
    }
}

/// French typography puts no-break spaces around the colon, and some builds of
/// `sudo` end the prompt with one (seen with `od` on 2026-12-03).
#[test]
fn no_break_spaces_around_the_colon_are_spaces() {
    for space in ['\u{a0}', '\u{202f}'] {
        let sudo = format!("[sudo] Mot de passe de alice{space}:{space}");
        assert_eq!(recognise(&sudo), Some(Asker::Sudo), "{sudo:?}");
        let su = format!("Mot de passe{space}:{space}");
        assert_eq!(recognise(&su), Some(Asker::Su), "{su:?}");
    }
}

#[test]
fn the_bare_prompt_of_su_is_recognised() {
    for line in [
        "Password:",
        "Password: ",
        "Mot de passe :",
        "Passwort:",
        "Contraseña:",
        "password:",
    ] {
        assert_eq!(recognise(line), Some(Asker::Su), "{line:?}");
    }
}

#[test]
fn anything_else_is_no_prompt() {
    for line in [
        "",
        "alice@web:~$ ",
        "alice@web:~$ echo Password:",
        "Enter Password:",
        "Password: hunter2",
        "[sudo] password for alice: hunter2",
        "Password for alice@example.test:",
        "Old password:",
        "sudo: a password is required",
        "[sudo] password for alice:\u{1b}[2J",
        "Password:\t",
    ] {
        assert_eq!(recognise(line), None, "{line:?}");
    }
}

#[test]
fn a_prompt_longer_than_a_line_of_text_is_none() {
    let long = format!("[sudo] password for {}:", "a".repeat(300));
    assert_eq!(recognise(&long), None);
}

#[test]
fn sudo_tries_the_password_of_the_server_then_that_of_the_user_anywhere() {
    let hop = Hop::new("alice", "web.example.test:22".parse().unwrap());
    assert_eq!(
        secret_ids(Asker::Sudo, &hop),
        [
            SecretId::Password(hop.account()),
            SecretId::Sudo("alice".to_owned())
        ]
    );
}

/// The password of the server, or of one of its folders, serves `sudo` too:
/// after the one of the account on this server, before the one used anywhere.
#[test]
fn sudo_takes_the_password_of_the_server_or_of_its_folders() {
    let mut hop = Hop::new("alice", "web.example.test:22".parse().unwrap());
    let held = |place: &str| SecretId::Inventory {
        place: place.to_owned(),
        account: "alice".to_owned(),
    };
    hop.shared = vec![held("manual:1"), held("folder:2")];
    assert_eq!(
        secret_ids(Asker::Sudo, &hop),
        [
            SecretId::Password(hop.account()),
            held("manual:1"),
            held("folder:2"),
            SecretId::Sudo("alice".to_owned())
        ]
    );
    assert_eq!(secret_ids(Asker::Su, &hop).len(), 1);
}

#[test]
fn su_only_takes_the_password_of_root_at_the_server() {
    let hop = Hop::new("alice", "web.example.test:22".parse().unwrap());
    assert_eq!(
        secret_ids(Asker::Su, &hop),
        [SecretId::Password(format!("root@{}", hop.address))]
    );
}

#[test]
fn the_offer_says_which_password_would_be_sent() {
    let own = SecretId::Password("alice@web.example.test".to_owned());
    let anywhere = SecretId::Sudo("alice".to_owned());
    for language in Language::ALL {
        let one = language.password_offer(Asker::Sudo, &own, "Ctrl+↩");
        let other = language.password_offer(Asker::Sudo, &anywhere, "Ctrl+↩");
        assert!(one.contains("alice@web.example.test"), "{one}");
        assert!(other.contains("alice") && !other.contains('@'), "{other}");
        assert!(
            other.contains("sudo") && other.contains("Ctrl+↩"),
            "{other}"
        );
        assert_ne!(one, other);
    }
}

#[test]
fn a_locked_vault_is_offered_to_be_opened_and_nothing_more() {
    let asker = Asker::Sudo;
    assert_eq!(
        offer(asker, VaultState::Open, true),
        Some(Offer::Fill(asker))
    );
    // Silence would not tell a vault without it from a setting left off.
    assert_eq!(
        offer(asker, VaultState::Open, false),
        Some(Offer::Missing(asker))
    );
    // Locked, nobody knows what it holds.
    assert_eq!(
        offer(asker, VaultState::Locked, false),
        Some(Offer::Unlock(asker))
    );
    // Without a vault there is nothing to open.
    assert_eq!(offer(asker, VaultState::Absent, false), None);
}

#[test]
fn the_lines_about_the_vault_name_the_one_who_asks() {
    for language in Language::ALL {
        let locked = language.locked_offer(Asker::Sudo, "Ctrl+↩");
        assert!(
            locked.contains("sudo") && locked.contains("Ctrl+↩"),
            "{locked}"
        );
        let missing = language.nothing_kept(Asker::Su, "root@web.example.test");
        assert!(missing.contains("su"), "{missing}");
        assert!(missing.contains("root@web.example.test"), "{missing}");
        assert_ne!(locked, missing);
    }
}

/// The prompts as written by real systems, captured on 2026-12-03 in containers:
/// Debian 10 and 13, Ubuntu 24.04 and 26.04, AlmaLinux 9, Fedora 45 and Alpine,
/// in English, French, Spanish, German, Italian, Portuguese, Japanese and
/// Chinese.
#[test]
fn the_prompts_of_real_systems_are_recognised() {
    for line in [
        "[sudo] password for alice: ",
        "[sudo] password di alice: ",
        "[sudo] Mot de passe de alice\u{a0}:\u{a0}",
        "[sudo] Mot de passe de alice\u{a0}: ",
        "[sudo] contraseña para alice: ",
        "[sudo] Passwort für alice: ",
        "[sudo] senha para alice: ",
        "[sudo] alice のパスワード:",
        // sudo-rs, the `sudo` of Ubuntu 26.04.
        "[sudo: authenticate] Password: ",
        "[sudo: authenticate] Mot de passe\u{a0}: ",
        "[sudo: authenticate] Contraseña: ",
        "[sudo: authenticate] Passwort: ",
        "[sudo: authenticate] Palavra-passe: ",
        "[sudo: authenticate] パスワード: ",
    ] {
        assert_eq!(recognise(line), Some(Asker::Sudo), "{line:?}");
    }
    for line in [
        "Password: ",
        "Mot de passe : ",
        "Mot de passe\u{a0}: ",
        "Contraseña: ",
        "Passwort: ",
        "Senha: ",
        "Palavra-passe: ",
        "パスワード:",
    ] {
        assert_eq!(recognise(line), Some(Asker::Su), "{line:?}");
    }
}

#[test]
fn one_word_of_the_user_fills_each_synchronized_pane_that_proposes_it() {
    let sudo = Asker::Sudo;
    let panes = [
        (1, Some(Offer::Fill(sudo))),
        (2, Some(Offer::Missing(sudo))),
        (3, None),
        (4, Some(Offer::Unlock(sudo))),
        (5, Some(Offer::Fill(Asker::Su))),
    ];
    assert_eq!(to_fill(panes), [1, 5]);
}

#[test]
fn the_synchronized_line_says_each_pane_gets_its_own() {
    for language in Language::ALL {
        let said = language.text(Text::FillEachPane);
        assert!(!said.is_empty());
    }
}
