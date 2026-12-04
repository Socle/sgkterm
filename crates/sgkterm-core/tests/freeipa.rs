// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Against the disposable FreeIPA of `tests/containers/freeipa`.
//!
//! These tests need that server: `tests/containers/freeipa/test.sh` installs it
//! and runs them, ignored otherwise. Installing it takes minutes and memory, so
//! the CI does it.

#![cfg(unix)]

mod support;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{PoisonError, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};

use hmac::{Hmac, KeyInit, Mac};
use sgkterm_core::{
    ServerAddress,
    discovery::{self, Access, DiscoveredServer, DiscoveryRequest, Gap, Part},
    kerberos::{self, LoginError, TicketRequest},
    session::SessionEnd,
    ssh::{Hop, KnownHosts, Method, Secret, SshError, SshRequest, connect},
    terminal::TerminalSize,
};
use sha1::Sha1;
use support::{Client, new_key, no_question};

/// Held to read while a test reads the directory, and to write while one takes
/// rights away from it.
static RIGHTS: RwLock<()> = RwLock::new(());

/// What `up.sh` wrote for clients of this machine.
struct FreeIpa {
    state: PathBuf,
    scratch: tempfile::TempDir,
}

impl FreeIpa {
    fn new() -> Self {
        let state =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/containers/freeipa/.state");
        assert!(
            state.join("env").is_file(),
            "start FreeIPA with tests/containers/freeipa/up.sh"
        );
        assert!(
            env::var_os("KRB5_CONFIG").is_some(),
            "KRB5_CONFIG must name the krb5.conf of the test realm"
        );
        Self {
            state,
            scratch: tempfile::tempdir().unwrap(),
        }
    }

    fn value(&self, name: &str) -> String {
        let environment = fs::read_to_string(self.state.join("env")).unwrap();
        environment
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("no {name} in the environment of the server"))
            .to_owned()
    }

    /// A request for the ticket of an account, kept in a scratch cache.
    fn sign_in(&self, account: &str, password: &str) -> TicketRequest {
        TicketRequest {
            principal: format!("{account}@IPA.SGKTERM.TEST"),
            password: Secret::from(self.value(password).as_str()),
            code: None,
            cache: Some(format!(
                "FILE:{}",
                self.scratch.path().join(account).display()
            )),
            authority: None,
        }
    }

    /// The code the token of omar shows now (RFC 6238).
    fn code(&self) -> Secret {
        let secret = fs::read_to_string(self.state.join("otp-secret")).unwrap();
        let key = data_encoding::BASE32_NOPAD
            .decode(secret.trim().as_bytes())
            .unwrap();
        let step = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            / 30;
        let mut mac = Hmac::<Sha1>::new_from_slice(&key).unwrap();
        mac.update(&step.to_be_bytes());
        let digest = mac.finalize().into_bytes();
        let offset = usize::from(digest[digest.len() - 1] & 0x0f);
        let four: [u8; 4] = digest[offset..offset + 4].try_into().unwrap();
        let number = (u32::from_be_bytes(four) & 0x7fff_ffff) % 1_000_000;
        Secret::from(format!("{number:06}").as_str())
    }
}

#[test]
#[ignore = "needs FreeIPA"]
fn a_password_obtains_a_ticket() {
    let ipa = FreeIpa::new();
    let cache = kerberos::obtain(&ipa.sign_in("carol", "CAROL_PASSWORD")).unwrap();
    assert_eq!(cache.principal, "carol@IPA.SGKTERM.TEST");
    assert!(cache.ticket.unwrap().is_valid(SystemTime::now()));
}

#[test]
#[ignore = "needs FreeIPA"]
fn a_one_time_code_obtains_a_ticket_and_its_absence_does_not() {
    let ipa = FreeIpa::new();
    let without = ipa.sign_in("omar", "OMAR_PASSWORD");
    let refusal = kerberos::obtain(&without).unwrap_err();
    assert!(
        matches!(
            refusal,
            LoginError::CodeRequired | LoginError::WrongPassword
        ),
        "{refusal:?}"
    );
    let with = TicketRequest {
        code: Some(ipa.code()),
        ..without
    };
    let cache = kerberos::obtain(&with).unwrap();
    assert_eq!(cache.principal, "omar@IPA.SGKTERM.TEST");
    assert!(cache.ticket.unwrap().is_valid(SystemTime::now()));
}

/// The name of the server holding the directory.
fn directory() -> String {
    "ipa.ipa.sgkterm.test".to_owned()
}

fn port(variable: &str, default: u16) -> u16 {
    env::var(variable).map_or(default, |port| port.parse().unwrap())
}

impl FreeIpa {
    /// Signs carol in and reads what the directory lets them reach, with every
    /// right they usually have.
    fn discovered_by_carol(&self) -> (TicketRequest, discovery::Discovery) {
        let _unchanged = RIGHTS.read().unwrap_or_else(PoisonError::into_inner);
        self.read_as_carol()
    }

    /// The same, whatever the rights are at that moment. The name of the server
    /// is only known inside its container.
    fn read_as_carol(&self) -> (TicketRequest, discovery::Discovery) {
        let request = self.sign_in("carol", "CAROL_PASSWORD");
        kerberos::obtain(&request).unwrap();
        let chosen = discovery::Directory {
            address: Some("127.0.0.1".to_owned()),
            port: port("IPA_LDAP_PORT", 18389),
            ..discovery::Directory::new(directory())
        };
        let records =
            discovery::read(&chosen, &request.principal, request.cache.as_deref()).unwrap();
        (request, discovery::evaluate(&records))
    }

    /// A session of carol on a discovered server, trusting the directory alone.
    fn open(&self, server: &DiscoveredServer, cache: Option<String>) -> Client {
        let address: ServerAddress = format!("{}:{}", server.name, port("IPA_WEB1_PORT", 18222))
            .parse()
            .unwrap();
        let mut hop = Hop::new("carol", address);
        hop.methods = vec![Method::Kerberos];
        hop.directory_keys.clone_from(&server.keys);
        let known_hosts = KnownHosts {
            read: Vec::new(),
            write: self.scratch.path().join("known_hosts"),
        };
        let mut request = SshRequest::new(vec![hop], known_hosts);
        request.ticket_cache = cache;
        Client::new(connect(request, TerminalSize::new(80, 24)))
    }
}

#[test]
#[ignore = "needs FreeIPA"]
fn a_discovery_finds_exactly_the_authorized_servers() {
    let ipa = FreeIpa::new();
    let (_, found) = ipa.discovered_by_carol();
    assert!(found.is_complete(), "{:?}", found.gaps);
    // carol administers the web servers: web1, and not db1 nor the server.
    let servers: Vec<_> = found.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(servers, ["web1.ipa.sgkterm.test"]);
    assert_eq!(found.servers[0].access, Access::Verified);
    assert_eq!(found.servers[0].groups, ["web"]);
    assert!(
        found.servers[0].keys[0].starts_with("ssh-ed25519 "),
        "{:?}",
        found.servers[0].keys
    );
}

#[test]
#[ignore = "needs FreeIPA"]
fn a_discovered_server_opens_without_a_question_and_only_with_its_key() {
    let ipa = FreeIpa::new();
    let (request, found) = ipa.discovered_by_carol();
    let web1 = found.servers[0].clone();

    let mut client = ipa.open(&web1, request.cache.clone());
    client.type_line("echo \"on $(uname -n)\"; exit");
    assert_eq!(client.end(no_question), SessionEnd::Exited(Some(0)));
    assert!(
        client.text().contains("on web1.ipa.sgkterm.test"),
        "{}",
        client.text()
    );

    // A key the directory does not record: that of no server at all.
    let mut forged = web1;
    forged.keys = vec![new_key().public_key().to_openssh().unwrap()];
    let mut refused = ipa.open(&forged, request.cache);
    let end = refused.end(no_question);
    assert!(
        matches!(
            end,
            SessionEnd::Failed(SshError::HostKeyNotInDirectory { .. })
        ),
        "{end:?}"
    );
}

#[test]
#[ignore = "needs FreeIPA"]
fn a_discovery_without_a_ticket_is_refused() {
    let request = DiscoveryRequest {
        principal: "carol@IPA.SGKTERM.TEST".to_owned(),
        realm: None,
        directory: Some(directory()),
        cache: Some("FILE:/nonexistent/ticket".to_owned()),
        kind: None,
        windows: false,
    };
    // Reached by its name only inside the container, or refused: never read.
    assert!(discovery::discover(&request).is_err());
}

/// Runs `rights.sh` inside the container of the directory.
fn rights(case: &str) -> bool {
    let compose =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/containers/freeipa/compose.sh");
    Command::new(compose)
        .args(["exec", "-T", "ipa", "/scripts/rights.sh", case])
        .status()
        .is_ok_and(|status| status.success())
}

/// One right or limit taken away, given back however the test ends.
struct Withheld;

impl Withheld {
    fn new(case: &str) -> Self {
        let given_back = Self;
        assert!(rights(case), "{case}");
        given_back
    }
}

impl Drop for Withheld {
    fn drop(&mut self) {
        if !rights("restore") {
            eprintln!("the rights of the directory were not restored");
        }
    }
}

fn names(found: &discovery::Discovery) -> Vec<&str> {
    found.servers.iter().map(|s| s.name.as_str()).collect()
}

/// Whatever the directory hides or cuts short, a discovery
/// that may have missed something says so, and so removes no server.
#[test]
#[ignore = "needs FreeIPA"]
fn a_discovery_tells_what_the_directory_withholds() {
    let ipa = FreeIpa::new();
    let _alone = RIGHTS.write().unwrap_or_else(PoisonError::into_inner);
    let read = || ipa.read_as_carol().1;
    let web1 = "web1.ipa.sgkterm.test";

    {
        let _withheld = Withheld::new("rules-hidden");
        let found = read();
        assert!(!found.rules_read);
        assert!(found.gaps.contains(&Gap::NoRules), "{:?}", found.gaps);
        // Every server is then listed, as not verified.
        assert!(found.servers.len() > 1, "{:?}", names(&found));
        let unverified = found.servers.iter().all(|s| s.access == Access::Unverified);
        assert!(unverified);
    }
    {
        let _withheld = Withheld::new("host-keys-hidden");
        let found = read();
        // Nothing is missed: the key will be asked about by hand.
        assert!(found.is_complete(), "{:?}", found.gaps);
        assert_eq!(names(&found), [web1]);
        assert!(found.servers[0].keys.is_empty());
    }
    {
        let _withheld = Withheld::new("host-groups-hidden");
        let found = read();
        assert!(!found.is_complete());
        let named = |gap: &Gap| matches!(gap, Gap::HiddenReference(_));
        assert!(found.gaps.iter().any(named), "{:?}", found.gaps);
    }
    {
        let _withheld = Withheld::new("answers-cut-short");
        let found = read();
        assert!(!found.is_complete());
        assert!(
            found.gaps.contains(&Gap::Cut(Part::Hosts)),
            "{:?}",
            found.gaps
        );
    }
    {
        let _withheld = Withheld::new("rule-without-user");
        let found = read();
        // An empty rule is no gap.
        assert!(found.is_complete(), "{:?}", found.gaps);
        assert_eq!(names(&found), [web1]);
    }
    // A rule that hides one of its sides must not pass for an empty one.
    for case in ["user-side-hidden", "host-side-hidden"] {
        let _withheld = Withheld::new(case);
        let found = read();
        let rule = Gap::HiddenRule("webadmins_ssh".to_owned());
        assert!(found.gaps.contains(&rule), "{case}: {:?}", found.gaps);
    }
    let restored = read();
    assert!(restored.is_complete(), "{:?}", restored.gaps);
    assert_eq!(names(&restored), [web1]);
}
