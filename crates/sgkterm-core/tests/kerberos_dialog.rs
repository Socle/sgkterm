// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows of the Kerberos configuration. Names are invented.

use sgkterm_core::{
    dialog::{Dialog, Role},
    i18n::Language,
    kerberos_config::{Certificate, Configuration, Problem, Role as Use, Template},
};

const DER: [u8; 7] = [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x01];
const OTHER: [u8; 7] = [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x02];
const L: Language = Language::English;

fn held() -> Configuration {
    let mut configuration = Configuration {
        text: "[libdefaults]\n    default_realm = EXAMPLE.TEST\n".into(),
        certificates: Vec::new(),
    };
    configuration.add("root", Use::Anchor, &DER, "").unwrap();
    configuration
}

fn names(configuration: &Configuration) -> Vec<&str> {
    configuration
        .certificates
        .iter()
        .map(|certificate: &Certificate| certificate.name.as_str())
        .collect()
}

#[test]
fn certificates_are_added_once_each_under_a_name_of_their_own() {
    let mut configuration = held();
    // The same again, whatever its name.
    configuration.add("again", Use::Anchor, &DER, "").unwrap();
    assert_eq!(names(&configuration), ["root"]);
    configuration
        .add("root", Use::Intermediate, &OTHER, "")
        .unwrap();
    assert_eq!(names(&configuration), ["root", "root-2"]);
    assert_eq!(
        configuration.add("a b", Use::Anchor, &DER, ""),
        Err(Problem::BadName("a b".into()))
    );
    assert_eq!(configuration.certificates.len(), 2);
}

#[test]
fn a_certificate_that_does_not_have_the_expected_fingerprint_is_not_kept() {
    let expected = held().certificates[0].fingerprint();
    let mut configuration = Configuration::default();
    assert_eq!(
        configuration.add("other", Use::Anchor, &OTHER, &expected),
        Err(Problem::Mismatch)
    );
    assert!(configuration.certificates.is_empty());
    let written = expected.replace(':', " ").to_lowercase();
    configuration
        .add("root", Use::Anchor, &DER, &written)
        .unwrap();
    assert_eq!(names(&configuration), ["root"]);
}

#[test]
fn the_window_gives_back_what_it_holds() {
    let mut dialog = Dialog::kerberos_window(L, &held(), false);
    assert_eq!(dialog.kerberos_form(&held()), (held(), false));
    let alone = Dialog::kerberos_window(L, &held(), true).kerberos_form(&held());
    assert!(alone.1);
    let roles: Vec<Role> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(
        roles,
        [
            Role::Accept,
            Role::Certificates,
            Role::TemplateIpa,
            Role::TemplateAd,
            Role::Cancel
        ]
    );
    assert!(dialog.body.iter().any(|line| line.contains("root")));
}

#[test]
fn a_template_follows_what_is_written_and_can_be_read_by_kerberos() {
    for template in [Template::Ipa, Template::ActiveDirectory] {
        let mut configuration = Configuration::default();
        configuration.insert(template);
        assert!(configuration.text.contains("EXAMPLE.TEST"));
        configuration.check().unwrap();
        let first = configuration.text.clone();
        configuration.insert(template);
        assert!(configuration.text.starts_with(&first));
    }
}

#[test]
fn the_certificates_are_listed_with_their_fingerprint() {
    let dialog = Dialog::kerberos_certificates(L, &held(), 0);
    let rows = dialog.table_rows();
    assert_eq!(rows[0].cells[0], "root");
    // In full, on two lines that fit: a column would cut it short.
    let told = held().certificates[0].fingerprint();
    let (first, second) = told.split_at(48);
    let body = dialog.body.join("\n");
    assert!(body.contains(&format!("{first}\n{second}")), "{body}");
    assert_eq!(dialog.chosen_certificates(), [0]);
}

#[test]
fn what_was_received_is_shown_with_what_changes_and_what_it_may_do() {
    let mut received = held();
    received.text.push_str("include /tmp/other\n");
    let dialog = Dialog::kerberos_received(L, &received, "[libdefaults]\n    old = 1\n");
    let body = dialog.body.join("\n");
    assert!(body.contains("+ include /tmp/other"), "{body}");
    assert!(body.contains("- old = 1"), "{body}");
    assert!(
        body.contains(&received.certificates[0].fingerprint()),
        "{body}"
    );
    assert!(body.contains("other files"), "{body}");
    assert_eq!(dialog.buttons[0].role, Role::Accept);
}

#[test]
fn a_certificate_comes_from_a_file_a_server_or_the_directory() {
    let mut dialog = Dialog::certificate_form(L, Some("/etc/ipa/ca.crt"));
    let roles: Vec<Role> = dialog.buttons.iter().map(|button| button.role).collect();
    assert_eq!(
        roles,
        [
            Role::Accept,
            Role::Download,
            Role::ReadDirectory,
            Role::Cancel
        ]
    );
    // The file already given in the settings is proposed.
    let written = dialog.certificate_written();
    assert_eq!(written.file, "/etc/ipa/ca.crt");
    assert_eq!(written.name, "ca");
    assert_eq!(written.server, "");
    // A button that fetches leaves what is written where it is.
    dialog.answer(Role::Download);
    assert_eq!(dialog.certificate_written(), written);
    let empty = Dialog::certificate_form(L, None).certificate_written();
    assert_eq!((empty.name.as_str(), empty.file.as_str()), ("", ""));
}

#[test]
fn several_certificates_fetched_are_kept_together() {
    let first = sgkterm_core::kerberos_config::certificates_of(&DER).unwrap();
    let second = sgkterm_core::kerberos_config::certificates_of(&OTHER).unwrap();
    let mut configuration = Configuration::default();
    configuration
        .add_each("realm", Use::Anchor, &[DER.to_vec(), OTHER.to_vec()], "")
        .unwrap();
    assert_eq!(names(&configuration), ["realm", "realm-2"]);
    assert_eq!(configuration.certificates[0].pem, first[0]);
    assert_eq!(configuration.certificates[1].pem, second[0]);
}

#[test]
fn a_certificate_left_without_a_name_is_given_one() {
    let mut configuration = Configuration::default();
    configuration
        .add_each("", Use::Anchor, &[DER.to_vec()], "")
        .unwrap();
    configuration
        .add_each("", Use::Anchor, &[OTHER.to_vec()], "")
        .unwrap();
    assert_eq!(names(&configuration), ["ca", "ca-2"]);
}
