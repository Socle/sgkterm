// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which servers a directory lets its user reach, from records as FreeIPA holds
//! them. Invented records, without any directory.

use sgkterm_core::discovery::{
    Access, Directory, DirectoryError, DirectoryKind, DiscoveredServer, DiscoveryRequest, Entry,
    Gap, Part, Records, Service, Side, candidates, computers, discover, evaluate, recognise,
    rights_cover, service_name,
};

const BASE: &str = "dc=ipa,dc=sgkterm,dc=test";

fn user_dn(name: &str) -> String {
    format!("uid={name},cn=users,cn=accounts,{BASE}")
}

fn group_dn(name: &str) -> String {
    format!("cn={name},cn=groups,cn=accounts,{BASE}")
}

fn host_dn(name: &str) -> String {
    format!("fqdn={name}.ipa.sgkterm.test,cn=computers,cn=accounts,{BASE}")
}

fn hostgroup_dn(name: &str) -> String {
    format!("cn={name},cn=hostgroups,cn=accounts,{BASE}")
}

fn service_dn(name: &str) -> String {
    format!("cn={name},cn=hbacservices,cn=hbac,{BASE}")
}

fn servicegroup_dn(name: &str) -> String {
    format!("cn={name},cn=hbacservicegroups,cn=hbac,{BASE}")
}

fn entry(dn: String, attributes: &[(&str, &str)]) -> Entry {
    Entry::new(
        dn,
        attributes
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    )
}

fn host(name: &str, groups: &[&str]) -> Entry {
    let fqdn = format!("{name}.ipa.sgkterm.test");
    let mut attributes = vec![("fqdn", fqdn.clone())];
    attributes.extend(groups.iter().map(|g| ("memberOf", hostgroup_dn(g))));
    let attributes: Vec<_> = attributes
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    entry(host_dn(name), &attributes)
}

/// An enabled rule letting the web administrators open SSH on the web servers.
fn rule(name: &str, attributes: &[(&str, String)]) -> Entry {
    let mut all = vec![
        ("cn", name.to_owned()),
        ("ipaEnabledFlag", "TRUE".to_owned()),
        ("accessRuleType", "allow".to_owned()),
    ];
    all.extend(attributes.iter().cloned());
    let all: Vec<_> = all.iter().map(|(n, v)| (*n, v.as_str())).collect();
    entry(format!("ipaUniqueID={name},cn=hbac,{BASE}"), &all)
}

fn web_rule() -> Entry {
    rule(
        "web",
        &[
            ("memberUser", group_dn("webadmins")),
            ("memberHost", hostgroup_dn("web")),
            ("memberService", service_dn("sshd")),
        ],
    )
}

/// carol, of the web administrators, and three servers.
fn records(rules: Vec<Entry>) -> Records {
    Records {
        user: Some(entry(
            user_dn("carol"),
            &[
                ("uid", "carol"),
                ("memberOf", &group_dn("webadmins")),
                ("memberOf", &group_dn("ipausers")),
            ],
        )),
        hosts: vec![
            host("web1", &["web"]),
            host("db1", &["databases"]),
            host("mail1", &[]),
        ],
        host_groups: vec![
            entry(
                hostgroup_dn("web"),
                &[("cn", "web"), ("member", &host_dn("web1"))],
            ),
            entry(
                hostgroup_dn("databases"),
                &[("cn", "databases"), ("member", &host_dn("db1"))],
            ),
        ],
        rules,
        services: vec![
            entry(service_dn("sshd"), &[("cn", "sshd")]),
            entry(service_dn("ftp"), &[("cn", "ftp")]),
        ],
        service_groups: Vec::new(),
        cut: Vec::new(),
        empty: Default::default(),
    }
}

/// The short names of the servers found.
fn names(servers: &[DiscoveredServer]) -> Vec<&str> {
    servers
        .iter()
        .map(|server| server.name.split('.').next().unwrap())
        .collect()
}

#[test]
fn a_rule_authorizes_the_hosts_of_its_group_for_the_members_of_the_user_group() {
    let found = evaluate(&records(vec![web_rule()]));
    assert_eq!(names(&found.servers), ["web1"]);
    assert_eq!(found.servers[0].name, "web1.ipa.sgkterm.test");
    assert_eq!(found.servers[0].access, Access::Verified);
    assert_eq!(found.servers[0].groups, ["web"]);
    assert!(found.is_complete(), "{:?}", found.gaps);
}

#[test]
fn categories_and_direct_members_count() {
    let all = rule(
        "all",
        &[
            ("userCategory", "all".to_owned()),
            ("hostCategory", "all".to_owned()),
            ("serviceCategory", "all".to_owned()),
        ],
    );
    let found = evaluate(&records(vec![all]));
    assert_eq!(names(&found.servers), ["db1", "mail1", "web1"]);

    let direct = rule(
        "direct",
        &[
            ("memberUser", user_dn("carol")),
            ("memberHost", host_dn("mail1")),
            ("serviceCategory", "all".to_owned()),
        ],
    );
    let found = evaluate(&records(vec![direct]));
    assert_eq!(names(&found.servers), ["mail1"]);
}

#[test]
fn rules_of_others_other_services_and_disabled_rules_authorize_nothing() {
    let mut disabled = web_rule();
    disabled = entry(
        disabled.dn.clone(),
        &[
            ("cn", "disabled"),
            ("ipaEnabledFlag", "FALSE"),
            ("accessRuleType", "allow"),
            ("userCategory", "all"),
            ("hostCategory", "all"),
            ("serviceCategory", "all"),
        ],
    );
    let someone = rule(
        "someone",
        &[
            ("memberUser", user_dn("dave")),
            ("hostCategory", "all".to_owned()),
            ("serviceCategory", "all".to_owned()),
        ],
    );
    let transfer = rule(
        "transfer",
        &[
            ("userCategory", "all".to_owned()),
            ("hostCategory", "all".to_owned()),
            ("memberService", service_dn("ftp")),
        ],
    );
    // A rule left empty, as after the removal of a group, is no gap once the
    // directory says that its sides may be read.
    let empty = rule("empty", &[]);
    let mut records = records(vec![disabled, someone, transfer, empty.clone()]);
    records
        .empty
        .extend(Side::ALL.map(|side| (empty.dn.clone(), side)));
    let found = evaluate(&records);
    assert_eq!(names(&found.servers), [""; 0]);
    assert!(found.is_complete(), "{:?}", found.gaps);
}

/// A rule naming carol, the web servers and SSH, but for one of the three.
fn rule_without(side: Side) -> Entry {
    let filled = [
        (Side::Users, "memberUser", group_dn("webadmins")),
        (Side::Hosts, "memberHost", hostgroup_dn("web")),
        (Side::Services, "memberService", service_dn("sshd")),
    ];
    let attributes: Vec<_> = filled
        .into_iter()
        .filter(|(of, ..)| *of != side)
        .map(|(_, name, value)| (name, value))
        .collect();
    rule("partial", &attributes)
}

#[test]
fn a_side_that_shows_nothing_may_be_hidden() {
    for side in Side::ALL {
        let partial = rule_without(side);
        let mut records = records(vec![web_rule(), partial.clone()]);
        // Nothing says that the side is empty: it may hold carol, or servers.
        let found = evaluate(&records);
        assert!(!found.is_complete(), "{side:?}");
        let hidden = Gap::HiddenRule("partial".to_owned());
        assert_eq!(found.gaps, [hidden], "{side:?}");
        assert_eq!(names(&found.servers), ["web1"]);
        // The directory says it may be read: it is empty.
        records.empty.insert((partial.dn, side));
        let found = evaluate(&records);
        assert!(found.is_complete(), "{side:?}: {:?}", found.gaps);
    }
}

#[test]
fn a_category_fills_a_side() {
    let everyone = rule(
        "everyone",
        &[
            ("userCategory", "all".to_owned()),
            ("hostCategory", "all".to_owned()),
            ("serviceCategory", "all".to_owned()),
        ],
    );
    assert!(evaluate(&records(vec![everyone])).is_complete());
}

#[test]
fn what_a_rule_that_cannot_apply_hides_does_not_matter() {
    // Of someone else: whom it lets in is read.
    let theirs = rule("theirs", &[("memberUser", user_dn("dave"))]);
    // Disabled, and refusing: neither lets anyone in.
    let disabled = entry(
        format!("ipaUniqueID=off,cn=hbac,{BASE}"),
        &[
            ("cn", "off"),
            ("ipaEnabledFlag", "FALSE"),
            ("accessRuleType", "allow"),
        ],
    );
    let refusing = entry(
        format!("ipaUniqueID=no,cn=hbac,{BASE}"),
        &[
            ("cn", "no"),
            ("ipaEnabledFlag", "TRUE"),
            ("accessRuleType", "deny"),
        ],
    );
    let found = evaluate(&records(vec![web_rule(), theirs, disabled, refusing]));
    assert!(found.is_complete(), "{:?}", found.gaps);
}

#[test]
fn the_rights_a_directory_tells_are_read() {
    let told = |values: &[&str]| {
        let values: Vec<String> = values.iter().map(|&v| v.to_owned()).collect();
        rights_cover(&values, &["memberUser", "userCategory"])
    };
    assert!(told(&["cn:rsc, memberuser:rsc, usercategory:rsc"]));
    // Whatever the case of the names, and over several values.
    assert!(told(&["MemberUser:r", " userCategory : rsc "]));
    assert!(!told(&["memberuser:none, usercategory:rsc"]));
    assert!(!told(&["memberuser:sc, usercategory:rsc"]));
    // An attribute not spoken of is not known to be readable.
    assert!(!told(&["usercategory:rsc"]));
    assert!(!told(&[]));
}

#[test]
fn groups_within_groups_count_for_hosts_and_services() {
    let mut records = records(vec![rule(
        "nested",
        &[
            ("userCategory", "all".to_owned()),
            ("memberHost", hostgroup_dn("production")),
            ("memberService", servicegroup_dn("remote")),
        ],
    )]);
    // production holds databases, which holds db1: only the lists of members
    // say so here.
    records.host_groups.push(entry(
        hostgroup_dn("production"),
        &[("cn", "production"), ("member", &hostgroup_dn("databases"))],
    ));
    records.service_groups.push(entry(
        servicegroup_dn("remote"),
        &[("cn", "remote"), ("member", &service_dn("sshd"))],
    ));
    let found = evaluate(&records);
    assert_eq!(names(&found.servers), ["db1"]);
    assert_eq!(found.servers[0].groups, ["databases", "production"]);
}

#[test]
fn names_are_compared_without_case_nor_spacing() {
    let shouting = rule(
        "shouting",
        &[
            ("memberUser", group_dn("webadmins").to_uppercase()),
            ("memberHost", hostgroup_dn("web").replace(',', ", ")),
            ("memberService", service_dn("sshd")),
        ],
    );
    assert_eq!(names(&evaluate(&records(vec![shouting])).servers), ["web1"]);
}

#[test]
fn the_keys_of_a_host_are_carried() {
    let mut records = records(vec![web_rule()]);
    records.hosts[0] = entry(
        host_dn("web1"),
        &[
            ("fqdn", "web1.ipa.sgkterm.test"),
            ("memberOf", &hostgroup_dn("web")),
            ("ipaSshPubKey", "ssh-ed25519 AAAA one"),
            ("ipasshpubkey", "ssh-rsa BBBB two"),
        ],
    );
    assert_eq!(
        evaluate(&records).servers[0].keys,
        ["ssh-ed25519 AAAA one", "ssh-rsa BBBB two"]
    );
}

#[test]
fn rules_never_read_leave_every_host_unverified() {
    let mut without_user = records(vec![web_rule()]);
    without_user.user = None;
    for (records, gap) in [
        (records(Vec::new()), Gap::NoRules),
        (without_user, Gap::NoUser),
    ] {
        let found = evaluate(&records);
        assert_eq!(names(&found.servers), ["db1", "mail1", "web1"]);
        assert!(
            found
                .servers
                .iter()
                .all(|server| server.access == Access::Unverified)
        );
        assert!(!found.rules_read && !found.is_complete());
        assert!(found.gaps.contains(&gap), "{:?}", found.gaps);
    }
}

#[test]
fn a_search_cut_short_makes_the_discovery_incomplete() {
    for part in Part::ALL {
        let mut records = records(vec![web_rule()]);
        records.cut.push(part);
        let found = evaluate(&records);
        assert!(!found.is_complete(), "{part:?}");
        assert!(found.gaps.contains(&Gap::Cut(part)));
    }
}

#[test]
fn what_cannot_be_read_makes_the_discovery_incomplete() {
    // The group a rule names cannot be seen: it may hold servers.
    let mut hidden_group = records(vec![web_rule()]);
    hidden_group.host_groups.remove(0);
    // Neither can the service.
    let mut hidden_service = records(vec![web_rule()]);
    hidden_service.services.clear();
    // A rule whose state is hidden may authorize anything.
    let blind = entry(
        format!("ipaUniqueID=blind,cn=hbac,{BASE}"),
        &[("cn", "blind")],
    );
    let hidden_state = records(vec![web_rule(), blind]);
    // The groups of the user are hidden.
    let mut hidden_memberships = records(vec![web_rule()]);
    hidden_memberships.user = Some(entry(user_dn("carol"), &[("uid", "carol")]));
    // A host without a name cannot be offered.
    let mut nameless = records(vec![web_rule()]);
    nameless
        .hosts
        .push(entry(host_dn("ghost"), &[("description", "hidden")]));
    for records in [
        hidden_group,
        hidden_service,
        hidden_state,
        hidden_memberships,
        nameless,
    ] {
        let found = evaluate(&records);
        assert!(!found.is_complete(), "{records:?}");
    }
}

#[test]
fn what_a_rule_of_someone_else_names_does_not_matter() {
    let theirs = rule(
        "theirs",
        &[
            ("memberUser", user_dn("dave")),
            ("memberHost", hostgroup_dn("hidden")),
            ("serviceCategory", "all".to_owned()),
        ],
    );
    assert!(evaluate(&records(vec![web_rule(), theirs])).is_complete());
}

fn announced(target: &str, port: u16) -> Service {
    Service {
        priority: 0,
        weight: 100,
        port,
        target: target.to_owned(),
    }
}

fn server(name: &str, port: u16) -> Directory {
    Directory {
        port,
        ..Directory::new(name)
    }
}

#[test]
fn the_domain_of_a_realm_announces_its_directory() {
    assert_eq!(
        service_name("IPA.SGKterm.Test"),
        "_ldap._tcp.ipa.sgkterm.test"
    );
}

#[test]
fn a_directory_named_by_the_user_is_the_only_one_asked() {
    let found = |chosen| {
        candidates(
            Some(chosen),
            &[announced("dns.sgkterm.test", 389)],
            &["kdc.sgkterm.test".to_owned()],
        )
    };
    assert_eq!(
        found("ldap.sgkterm.test"),
        [server("ldap.sgkterm.test", 389)]
    );
    assert_eq!(
        found(" ldap.sgkterm.test:1389 "),
        [server("ldap.sgkterm.test", 1389)]
    );
    assert_eq!(found("ldap.sgkterm.test:port"), []);
}

#[test]
fn announced_directories_come_before_the_servers_the_configuration_names() {
    let configured = [
        "ipa2.sgkterm.test:88",
        "ipa1.sgkterm.test",
        // Kerberos knows a directory by its name: an address will not do.
        "192.0.2.7:88",
        "[2001:db8::7]:88",
        // A proxy of the realm is no directory.
        "https://proxy.sgkterm.test/KdcProxy",
    ]
    .map(str::to_owned);
    assert_eq!(
        candidates(None, &[announced("ipa1.sgkterm.test", 389)], &configured),
        [
            server("ipa1.sgkterm.test", 389),
            server("ipa2.sgkterm.test", 389),
        ]
    );
    assert_eq!(candidates(Some("  "), &[], &[]), []);
}

#[test]
fn a_realm_without_any_directory_is_said_so() {
    let request = DiscoveryRequest {
        principal: "carol@NOWHERE.SGKTERM.INVALID".to_owned(),
        realm: None,
        directory: Some("not a server".to_owned()),
        cache: None,
        kind: None,
        windows: false,
    };
    assert_eq!(
        discover(&request),
        Err(DirectoryError::NotFound {
            realm: "NOWHERE.SGKTERM.INVALID".to_owned()
        })
    );
}

#[test]
fn a_directory_says_what_it_is_at_its_root() {
    let capability = |oid: &str| ("supportedCapabilities", oid.to_owned());
    let root = |attributes: &[(&str, String)]| {
        let attributes: Vec<_> = attributes.iter().map(|(n, v)| (*n, v.as_str())).collect();
        entry(String::new(), &attributes)
    };
    let active = root(&[
        capability("1.2.840.113556.1.4.1670"),
        capability("1.2.840.113556.1.4.800"),
    ]);
    let plain = root(&[("namingContexts", BASE.to_owned())]);
    // The accounts of FreeIPA are in a container of their own.
    assert_eq!(recognise(&plain, true), Some(DirectoryKind::FreeIpa));
    assert_eq!(recognise(&plain, false), None);
    for accounts in [false, true] {
        assert_eq!(
            recognise(&active, accounts),
            Some(DirectoryKind::ActiveDirectory)
        );
    }
    // Directory services that hold no domain hold no computer either.
    let lightweight = root(&[capability("1.2.840.113556.1.4.1851")]);
    assert_eq!(recognise(&lightweight, false), None);
}

#[test]
fn freeipa_is_told_apart_in_what_it_answers() {
    let found = evaluate(&records(vec![web_rule()]));
    assert_eq!(found.kind, DirectoryKind::FreeIpa);
}

const DOMAIN: &str = "DC=ad,DC=sgkterm,DC=test";

/// A computer account as a joined machine leaves it.
fn computer(account: &str, system: &str, more: &[(&str, &str)]) -> Entry {
    let name = format!("{account}.AD.sgkterm.test");
    let mut attributes = vec![
        ("dNSHostName", name.as_str()),
        ("operatingSystem", system),
        ("userAccountControl", "4096"),
    ];
    // What is given replaces what a joined machine would have, empty to leave
    // it out.
    attributes.retain(|(known, _)| !more.iter().any(|(given, _)| given == known));
    attributes.extend(more.iter().filter(|(_, value)| !value.is_empty()));
    entry(format!("CN={account},CN=Computers,{DOMAIN}"), &attributes)
}

fn domain(hosts: Vec<Entry>) -> Records {
    Records {
        hosts,
        ..Records::default()
    }
}

#[test]
fn every_computer_of_a_domain_is_listed_unverified() {
    let escaped = format!("CN=Web\\, front,OU=Groups,{DOMAIN}");
    let linux = format!("CN=Linux Servers,OU=Groups,{DOMAIN}");
    let records = domain(vec![
        computer("WEB02", "linux-gnu", &[]),
        computer(
            "WEB01",
            "Debian GNU/Linux",
            &[("memberOf", &linux), ("memberOf", &escaped)],
        ),
    ]);
    let found = computers(&records, false);
    assert_eq!(found.kind, DirectoryKind::ActiveDirectory);
    // A domain has no rule to read: what was read whole may remove servers.
    assert!(!found.rules_read && found.is_complete(), "{:?}", found.gaps);
    assert_eq!(names(&found.servers), ["web01", "web02"]);
    let first = &found.servers[0];
    assert_eq!(first.name, "web01.ad.sgkterm.test");
    assert_eq!(first.access, Access::Unverified);
    assert_eq!(first.groups, ["Linux Servers", "Web, front"]);
    assert!(first.keys.is_empty());
}

#[test]
fn disabled_and_windows_computers_are_left_out() {
    let records = domain(vec![
        computer("web", "linux-gnu", &[]),
        // Disabled, which is the second bit.
        computer("old", "linux-gnu", &[("userAccountControl", "4098")]),
        computer("desk", "Windows 11 Pro", &[]),
        computer("files", "Windows Server 2025 Standard", &[]),
        // Nothing says it is disabled, nor what it runs.
        computer("bare", "", &[("userAccountControl", "")]),
    ]);
    let listed = |windows| {
        let found = computers(&records, windows);
        assert!(found.is_complete(), "{:?}", found.gaps);
        found
            .servers
            .iter()
            .map(|server| server.name.split('.').next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(listed(false), ["bare", "web"]);
    assert_eq!(listed(true), ["bare", "desk", "files", "web"]);
}

#[test]
fn a_computer_that_hides_its_name_makes_the_reading_incomplete() {
    // An account made ahead of its machine tells neither its name nor system.
    let waiting = computer("soon", "", &[("dNSHostName", "")]);
    let found = computers(&domain(vec![waiting]), false);
    assert!(
        found.servers.is_empty() && found.is_complete(),
        "{:?}",
        found.gaps
    );

    for name in ["", "two words", "-option", "a/b"] {
        let hidden = computer("web", "linux-gnu", &[("dNSHostName", name)]);
        let found = computers(&domain(vec![hidden]), false);
        assert!(found.servers.is_empty() && !found.is_complete(), "{name:?}");
        assert!(matches!(found.gaps[..], [Gap::NamelessHost(_)]), "{name:?}");
    }
}

#[test]
fn accounts_sharing_a_name_are_one_server() {
    let group = |name: &str| format!("CN={name},{DOMAIN}");
    let records = domain(vec![
        computer("web", "linux-gnu", &[("memberOf", &group("a"))]),
        computer("WEB", "linux-gnu", &[("memberOf", &group("b"))]),
    ]);
    let found = computers(&records, false);
    assert_eq!(names(&found.servers), ["web"]);
    assert_eq!(found.servers[0].groups, ["a", "b"]);
}

#[test]
fn a_domain_cut_short_removes_nothing() {
    let mut records = domain(vec![computer("web", "linux-gnu", &[])]);
    records.cut.push(Part::Hosts);
    let found = computers(&records, false);
    assert!(!found.is_complete());
    assert_eq!(found.gaps, [Gap::Cut(Part::Hosts)]);
}
