// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Discovery and sessions against the Active Directory domain Samba serves in
//! `tests/containers`.
//!
//! They need it: `tests/containers/samba-test.sh` starts it and runs these
//! tests, ignored otherwise.

#![cfg(unix)]

mod support;

use std::{env, fs, path::PathBuf, time::Duration};

use sgkterm_core::{
    ServerAddress,
    discovery::{self, Access, DirectoryError, DirectoryKind, Discovery, DiscoveryRequest},
    kerberos::{self, TicketRequest},
    session::SessionEnd,
    ssh::{Hop, KnownHosts, Method, Secret, SshRequest, connect},
    terminal::TerminalSize,
};
use support::{Client, no_question};

const REALM: &str = "AD.SGKTERM.TEST";
const PRINCIPAL: &str = "alice@AD.SGKTERM.TEST";

/// A file `samba-test.sh` wrote for clients of this machine.
fn state(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/containers/.state")
        .join(name)
}

fn port(variable: &str, default: u16) -> u16 {
    env::var(variable).map_or(default, |port| port.parse().unwrap())
}

/// A ticket of alice, kept in a folder of the test.
fn signed_in(scratch: &tempfile::TempDir) -> String {
    let environment = fs::read_to_string(state("env"))
        .expect("start the domain with tests/containers/samba-test.sh");
    let password = environment
        .lines()
        .find_map(|line| line.strip_prefix("ALICE_PASSWORD="))
        .expect("the password of alice");
    let cache = format!("FILE:{}", scratch.path().join("ticket").display());
    let obtained = kerberos::obtain(&TicketRequest {
        principal: PRINCIPAL.to_owned(),
        password: Secret::from(password),
        code: None,
        cache: Some(cache.clone()),
        authority: None,
    })
    .unwrap();
    assert_eq!(obtained.principal, PRINCIPAL);
    cache
}

fn request(cache: String) -> DiscoveryRequest {
    DiscoveryRequest {
        principal: PRINCIPAL.to_owned(),
        realm: None,
        directory: Some(format!("localhost:{}", port("AD_LDAP_PORT", 18391))),
        cache: Some(cache),
        kind: None,
        windows: false,
    }
}

fn read(request: &DiscoveryRequest) -> Discovery {
    let (realm, found) = discovery::discover(request).unwrap();
    assert_eq!(realm, REALM);
    found
}

/// The names of the servers found, without the domain.
fn names(found: &Discovery) -> Vec<&str> {
    found
        .servers
        .iter()
        .map(|server| server.name.trim_end_matches(".ad.sgkterm.test"))
        .collect()
}

#[test]
#[ignore = "needs the test domain"]
fn a_domain_is_recognised_and_its_computers_listed() {
    let scratch = tempfile::tempdir().unwrap();
    let found = read(&request(signed_in(&scratch)));
    assert_eq!(found.kind, DirectoryKind::ActiveDirectory);
    assert!(found.is_complete(), "{:?}", found.gaps);
    assert!(
        found
            .servers
            .iter()
            .all(|server| server.access == Access::Unverified && server.keys.is_empty())
    );
    let names = names(&found);
    for listed in ["member", "web01"] {
        assert!(names.contains(&listed), "{listed}");
    }
    // Disabled, running Windows, and not joined yet.
    for left in ["old", "desk", "soon"] {
        assert!(!names.contains(&left), "{left}");
    }
    // Past the thousand entries a domain gives at once.
    let bulk = names.iter().filter(|name| name.starts_with("bulk")).count();
    assert_eq!(bulk, 1100);
    let web = found
        .servers
        .iter()
        .find(|server| server.name == "web01.ad.sgkterm.test")
        .unwrap();
    assert_eq!(web.groups, ["Linux Servers", "Web, front"]);
}

#[test]
#[ignore = "needs the test domain"]
fn windows_computers_of_a_domain_are_listed_on_request() {
    let scratch = tempfile::tempdir().unwrap();
    let found = read(&DiscoveryRequest {
        windows: true,
        ..request(signed_in(&scratch))
    });
    let names = names(&found);
    assert!(names.contains(&"desk"));
    assert!(!names.contains(&"old"));
}

#[test]
#[ignore = "needs the test domain"]
fn a_domain_read_as_freeipa_removes_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let found = read(&DiscoveryRequest {
        kind: Some(DirectoryKind::FreeIpa),
        ..request(signed_in(&scratch))
    });
    assert!(found.servers.is_empty() && !found.is_complete());
}

#[test]
#[ignore = "needs the test domain"]
fn a_domain_refuses_whoever_holds_no_ticket() {
    let scratch = tempfile::tempdir().unwrap();
    let none = format!("FILE:{}", scratch.path().join("none").display());
    let refused = discovery::discover(&request(none));
    assert!(
        matches!(refused, Err(DirectoryError::Refused { .. })),
        "{refused:?}"
    );
}

#[test]
#[ignore = "needs the test domain"]
fn a_ticket_of_the_domain_opens_a_server_joined_to_it() {
    let scratch = tempfile::tempdir().unwrap();
    let address: ServerAddress = format!("localhost:{}", port("MEMBER_PORT", 18027))
        .parse()
        .unwrap();
    let mut hop = Hop::new("alice", address);
    hop.methods = vec![Method::Kerberos];
    let mut request = SshRequest::new(
        vec![hop],
        KnownHosts {
            read: vec![state("samba.known_hosts")],
            write: scratch.path().join("known_hosts"),
        },
    );
    request.connect_timeout = Duration::from_secs(20);
    request.ticket_cache = Some(signed_in(&scratch));
    let mut client = Client::new(connect(request, TerminalSize::new(80, 24)));
    client.type_line("echo \"on $(id -un)-$((6 * 7))\"; exit 3");
    client.expect("on alice-42", no_question);
    assert_eq!(client.end(no_question), SessionEnd::Exited(Some(3)));
}
