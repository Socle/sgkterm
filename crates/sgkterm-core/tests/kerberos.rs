// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ticket caches, on invented files in the format of MIT Kerberos.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::kerberos::{self, Ticket, TicketCache};

const REALM: &str = "SGKTERM.TEST";

/// A text preceded by its length.
fn counted(bytes: &mut Vec<u8>, text: &[u8]) {
    bytes.extend_from_slice(&u32::try_from(text.len()).unwrap().to_be_bytes());
    bytes.extend_from_slice(text);
}

fn principal(bytes: &mut Vec<u8>, realm: &str, components: &[&str]) {
    bytes.extend_from_slice(&1_u32.to_be_bytes());
    let count = u32::try_from(components.len()).unwrap();
    bytes.extend_from_slice(&count.to_be_bytes());
    counted(bytes, realm.as_bytes());
    for component in components {
        counted(bytes, component.as_bytes());
    }
}

/// A ticket of `alice` for a service, with made-up content.
fn credential(bytes: &mut Vec<u8>, service: &[&str], ends: u32, renewable: u32) {
    principal(bytes, REALM, &["alice"]);
    principal(bytes, REALM, service);
    // A key of the AES-256 type, all zeros.
    bytes.extend_from_slice(&18_u16.to_be_bytes());
    counted(bytes, &[0; 32]);
    for time in [1_000_u32, 1_000, ends, renewable] {
        bytes.extend_from_slice(&time.to_be_bytes());
    }
    bytes.push(0);
    // No flag, address nor authorisation data.
    bytes.extend_from_slice(&[0; 12]);
    counted(bytes, b"ticket");
    counted(bytes, b"");
}

/// The tickets of a cache file of `alice`: their service, end and renewal limit.
type Tickets<'a> = &'a [(&'a [&'a str], u32, u32)];

struct Cache {
    folder: tempfile::TempDir,
}

impl Cache {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    /// The name Kerberos knows the file by: the only cache the tests look at.
    fn name(&self) -> String {
        format!("FILE:{}", self.folder.path().join("cc").display())
    }

    fn write(self, tickets: Tickets) -> Self {
        // Version 4 of the format, without header fields.
        let mut bytes = vec![5, 4, 0, 0];
        principal(&mut bytes, REALM, &["alice"]);
        for (service, ends, renewable) in tickets {
            credential(&mut bytes, service, *ends, *renewable);
        }
        fs::write(self.folder.path().join("cc"), bytes).unwrap();
        self
    }

    fn read(&self) -> Vec<TicketCache> {
        kerberos::caches(Some(&self.name())).unwrap()
    }
}

fn at(seconds: u32) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds.into())
}

const TGT: &[&str] = &["krbtgt", REALM];
const HOST: &[&str] = &["host", "web.sgkterm.test"];

#[test]
fn a_cache_that_does_not_exist_is_not_listed() {
    assert_eq!(Cache::new().read(), []);
}

#[test]
fn a_cache_says_who_it_is_for_and_until_when() {
    let cache = Cache::new().write(&[(HOST, 9_000, 0), (TGT, 5_000, 7_000)]);
    assert_eq!(
        cache.read(),
        [TicketCache {
            name: cache.name(),
            principal: format!("alice@{REALM}"),
            ticket: Some(Ticket {
                starts: at(1_000),
                ends: at(5_000),
                renewable_until: Some(at(7_000)),
            }),
        }]
    );
}

#[test]
fn only_a_ticket_of_the_realm_counts() {
    // A service ticket, and the ticket another realm would be reached with.
    let cache = Cache::new().write(&[(HOST, 9_000, 0), (&["krbtgt", "OTHER.TEST"], 9_000, 0)]);
    assert_eq!(cache.read().first().unwrap().ticket, None);
}

#[test]
fn the_ticket_lasting_longest_counts() {
    let cache = Cache::new().write(&[(TGT, 5_000, 0), (TGT, 6_000, 0), (TGT, 4_000, 0)]);
    assert_eq!(
        cache.read().first().unwrap().ticket,
        Some(Ticket {
            starts: at(1_000),
            ends: at(6_000),
            renewable_until: None,
        })
    );
}

#[test]
fn times_beyond_2038_stay_in_the_future() {
    let cache = Cache::new().write(&[(TGT, 3_000_000_000, 0)]);
    let ticket = cache.read().remove(0).ticket.unwrap();
    assert_eq!(ticket.ends, at(3_000_000_000));
}

#[test]
fn a_ticket_is_valid_until_its_end() {
    let ticket = Ticket {
        starts: at(1_000),
        ends: at(5_000),
        renewable_until: None,
    };
    assert!(ticket.is_valid(at(4_999)));
    assert!(!ticket.is_valid(at(5_000)));
}

#[test]
fn a_damaged_file_is_not_listed() {
    let cache = Cache::new();
    fs::write(cache.folder.path().join("cc"), "not a cache").unwrap();
    assert_eq!(cache.read(), []);
}

#[test]
fn a_name_kerberos_cannot_take_is_said_so() {
    let error = kerberos::caches(Some("FILE:with\0zero")).unwrap_err();
    assert!(!error.to_string().is_empty());
}

#[test]
fn an_unknown_type_of_cache_is_said_so() {
    let error = kerberos::caches(Some("NOSUCHTYPE:x"));
    // Kerberos lists nothing, or says why.
    assert!(error.map_or_else(
        |error| !error.to_string().is_empty(),
        |list| list.is_empty()
    ));
}
