// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Kerberos configuration written in SGKterm: its text, its certificates and
//! what is produced from them for the library to read. Names are invented.

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use sgkterm_core::kerberos_config::{
    Certificate, Configuration, Problem, Role, Store, Warning, certificates_of,
};

/// The shape of a certificate: a sequence holding a sequence.
const DER: [u8; 7] = [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x01];
const PEM: &str = "-----BEGIN CERTIFICATE-----\nMAUwAwIBAQ==\n-----END CERTIFICATE-----\n";

const TEXT: &str = "[libdefaults]\n    default_realm = SGKTERM.TEST\n[realms]\n    \
SGKTERM.TEST = {\n        kdc = kdc.sgkterm.test\n        pkinit_anchors = @cert:root\n    }\n";

fn certificate(name: &str) -> Certificate {
    Certificate {
        name: name.into(),
        role: Role::Anchor,
        pem: PEM.into(),
    }
}

fn configuration(text: &str, names: &[&str]) -> Configuration {
    Configuration {
        text: text.into(),
        certificates: names.iter().map(|name| certificate(name)).collect(),
    }
}

#[test]
fn reads_certificates_written_both_ways() {
    assert_eq!(certificates_of(&DER).unwrap(), [PEM]);
    assert_eq!(certificates_of(PEM.as_bytes()).unwrap(), [PEM]);
    let two = format!(
        "Subject: invented\n{PEM}between\r\n{}",
        PEM.replace('\n', "\r\n")
    );
    assert_eq!(certificates_of(two.as_bytes()).unwrap(), [PEM, PEM]);
}

#[test]
fn refuses_what_is_not_a_certificate() {
    for bytes in [
        &b""[..],
        b"hello",
        b"<html></html>",
        &DER[..5],
        b"-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n",
        b"-----BEGIN CERTIFICATE-----\nMAUwAwIBAQ==\n",
    ] {
        assert_eq!(certificates_of(bytes), Err(Problem::NotACertificate));
    }
    let key = format!("{PEM}-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n");
    assert_eq!(certificates_of(key.as_bytes()), Err(Problem::PrivateKey));
    assert_eq!(
        certificates_of(&vec![0x30; 2_000_000]),
        Err(Problem::TooLarge)
    );
}

#[test]
fn a_certificate_is_told_by_the_fingerprint_of_what_it_holds() {
    // `printf '\x30\x05\x30\x03\x02\x01\x01' | shasum -a 256`
    let told = certificate("root").fingerprint();
    assert_eq!(told.len(), 95);
    assert!(told.chars().all(|c| c == ':' || c.is_ascii_hexdigit()));
}

#[test]
fn is_kept_and_read_again() {
    let kept = configuration(TEXT, &["root"]);
    assert_eq!(Configuration::parse(&kept.to_toml()).unwrap(), kept);
    assert_eq!(Configuration::parse("nonsense ="), Err(Problem::Damaged));
    assert_eq!(Configuration::parse("later = 1"), Err(Problem::Damaged));
    assert_ne!(kept.revision(), configuration(TEXT, &[]).revision());
}

#[test]
fn a_marker_becomes_the_file_of_the_certificate() {
    let resolved = configuration(TEXT, &["root"])
        .resolve(Path::new("/home/alice/with space/certs"))
        .unwrap();
    assert!(
        resolved.contains("pkinit_anchors = FILE:/home/alice/with space/certs/root.pem\n"),
        "{resolved}"
    );
    assert_eq!(
        configuration("x = @cert:other\n", &["root"]).resolve(Path::new("/c")),
        Err(Problem::UnknownMarker("other".into()))
    );
}

#[test]
fn refuses_names_and_texts_that_cannot_be_used() {
    for name in ["", "../x", "a b", "é", "a.pem"] {
        assert_eq!(
            configuration("", &[name]).check(),
            Err(Problem::BadName(name.into()))
        );
    }
    assert_eq!(
        configuration("", &["a", "A"]).check(),
        Err(Problem::Twice("A".into()))
    );
    assert_eq!(
        configuration("# first\n\nmodule /tmp/x.so:y\n", &[]).check(),
        Err(Problem::Module(3))
    );
    let long = format!("a\n{}\n", "x".repeat(2_001));
    assert_eq!(
        configuration(&long, &[]).check(),
        Err(Problem::LineTooLong(2))
    );
    assert_eq!(
        configuration(&"x\n".repeat(40_000), &[]).check(),
        Err(Problem::TooLarge)
    );
}

#[test]
fn warns_of_what_loads_code_or_other_files() {
    let warned = |text: &str| configuration(text, &[]).check().unwrap();
    assert_eq!(warned(TEXT), []);
    assert_eq!(warned("include /tmp/a\n"), [Warning::Includes]);
    assert_eq!(warned("includedir /tmp/a\n"), [Warning::Includes]);
    assert_eq!(warned("[plugins]\n"), [Warning::Plugins]);
    assert_eq!(warned("plugin_base_dir = /tmp\n"), [Warning::Plugins]);
    assert_eq!(warned("x = PKCS11:/tmp/a.so\n"), [Warning::Plugins]);
    assert_eq!(warned("x = FILE:/tmp/a.pem\n"), [Warning::LocalFile]);
    assert_eq!(warned("# include /tmp/a\n"), []);
    assert_eq!(
        warned("default_ccache_name = FILE:/tmp/krb5cc_%{uid}\n"),
        [Warning::TicketCache]
    );
    // A certificate of SGKterm follows: nothing to warn of.
    assert_eq!(
        configuration("pkinit_anchors = @cert:root\n", &["root"])
            .check()
            .unwrap(),
        []
    );
}

#[test]
fn knows_whether_an_anchor_is_named() {
    assert!(configuration(TEXT, &["root"]).names_an_anchor());
    assert!(!configuration("# pkinit_anchors = x\n", &["root"]).names_an_anchor());
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn saving_writes_what_kerberos_reads_for_its_owner_only() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    store.save(&configuration(TEXT, &["root"])).unwrap();
    let produced = fs::read_to_string(store.produced()).unwrap();
    let file = folder.path().join("krb5/certs/root.pem");
    assert!(produced.contains(&format!("FILE:{}", file.display())));
    assert_eq!(fs::read_to_string(&file).unwrap(), PEM);
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&store.produced()), 0o600);
    assert_eq!(store.load().unwrap(), configuration(TEXT, &["root"]));
    assert!(!store.pending());
    assert!(store.names_an_anchor());
    store.use_computer_only(true).unwrap();
    assert!(!store.names_an_anchor());
    store.use_computer_only(false).unwrap();
    // A certificate removed leaves no file.
    store.save(&configuration("", &[])).unwrap();
    assert!(!file.exists());
}

#[test]
fn a_text_the_library_cannot_read_is_not_saved() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    store.save(&configuration(TEXT, &["root"])).unwrap();
    let broken = configuration("[realms]\n    }\n", &[]);
    assert!(matches!(store.save(&broken), Err(Problem::Unreadable(_))));
    assert_eq!(store.load().unwrap(), configuration(TEXT, &["root"]));
    assert!(
        fs::read_to_string(store.produced())
            .unwrap()
            .contains("SGKTERM.TEST")
    );
}

#[test]
fn what_was_received_waits_for_the_user_on_this_computer() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    store.save(&configuration(TEXT, &["root"])).unwrap();
    let received = configuration("[libdefaults]\n    default_realm = OTHER.TEST\n", &[]);
    fs::write(folder.path().join("kerberos.toml"), received.to_toml()).unwrap();
    assert!(store.pending());
    assert!(
        fs::read_to_string(store.produced())
            .unwrap()
            .contains("SGKTERM.TEST")
    );
    // Choosing the computer's own must not accept it.
    store.use_computer_only(true).unwrap();
    assert!(store.pending());
    assert_eq!(fs::read_to_string(store.produced()).unwrap(), "");
    store.use_computer_only(false).unwrap();
    assert_eq!(
        fs::read_to_string(store.produced()).unwrap(),
        "",
        "still not accepted"
    );
    store.accept(&received.revision()).unwrap();
    assert!(!store.pending());
    assert!(
        fs::read_to_string(store.produced())
            .unwrap()
            .contains("OTHER.TEST")
    );
}

#[test]
fn only_what_was_shown_can_be_accepted() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    fs::write(
        folder.path().join("kerberos.toml"),
        configuration(TEXT, &["root"]).to_toml(),
    )
    .unwrap();
    assert_eq!(store.accept("another"), Err(Problem::Changed));
    assert!(store.pending());
}

#[test]
fn the_computer_alone_leaves_an_empty_file_and_keeps_what_was_written() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::new(folder.path());
    store.save(&configuration(TEXT, &["root"])).unwrap();
    store.use_computer_only(true).unwrap();
    assert!(store.computer_only());
    assert_eq!(fs::read_to_string(store.produced()).unwrap(), "");
    store.use_computer_only(false).unwrap();
    assert!(
        fs::read_to_string(store.produced())
            .unwrap()
            .contains("SGKTERM.TEST")
    );
}

#[test]
fn says_when_a_text_calls_for_warnings_not_yet_shown() {
    let plain = configuration(TEXT, &[]);
    let local = configuration("x = FILE:/etc/a.pem\n", &[]);
    assert!(local.warns_more_than(&plain));
    assert!(!local.warns_more_than(&local));
    assert!(!plain.warns_more_than(&local));
    // What cannot be used is refused instead.
    assert!(!configuration("module /tmp/a.so\n", &[]).warns_more_than(&plain));
}
