// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Applying the access rules of FreeIPA to what was read.

use std::collections::{BTreeMap, BTreeSet};

use super::{Access, DirectoryKind, DiscoveredServer, Discovery, Entry, Gap, Records, Side};

/// The service a rule must allow for a server to be opened.
const SSH: &str = "sshd";

/// A distinguished name made comparable: case and spacing between its parts do
/// not distinguish entries.
fn key(dn: &str) -> String {
    dn.split(',')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(",")
        .to_lowercase()
}

fn keys(entry: &Entry, attribute: &str) -> BTreeSet<String> {
    entry.values(attribute).iter().map(|dn| key(dn)).collect()
}

/// What each entry belongs to, directly or through other groups, from its own
/// `memberOf` and from the member lists of the groups.
struct Memberships {
    /// The groups listing each entry.
    listed: BTreeMap<String, BTreeSet<String>>,
}

impl Memberships {
    fn new(groups: &[Entry]) -> Self {
        let mut listed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for group in groups {
            for member in group.values("member") {
                listed
                    .entry(key(member))
                    .or_default()
                    .insert(key(&group.dn));
            }
        }
        Self { listed }
    }

    /// The entry and every group holding it.
    fn of(&self, entry: &Entry) -> BTreeSet<String> {
        let mut found: BTreeSet<String> = keys(entry, "memberOf");
        found.insert(key(&entry.dn));
        let mut pending: Vec<String> = found.iter().cloned().collect();
        while let Some(member) = pending.pop() {
            for group in self.listed.get(&member).into_iter().flatten() {
                if found.insert(group.clone()) {
                    pending.push(group.clone());
                }
            }
        }
        found
    }
}

/// Whether a rule names one of `these`, or all of its kind.
fn covers(rule: &Entry, category: &str, members: &str, these: &BTreeSet<String>) -> bool {
    rule.first(category)
        .is_some_and(|value| value.eq_ignore_ascii_case("all"))
        || !keys(rule, members).is_disjoint(these)
}

/// Whether a rule shows nothing on one side.
fn shows_nothing(rule: &Entry, side: Side) -> bool {
    side.attributes()
        .iter()
        .all(|attribute| rule.values(attribute).is_empty())
}

/// Whether a rule says it is enabled and lets in; none when it hides it.
fn lets_in(rule: &Entry) -> Option<bool> {
    let enabled = rule.first("ipaEnabledFlag")?;
    let kind = rule.first("accessRuleType")?;
    Some(enabled.eq_ignore_ascii_case("TRUE") && kind.eq_ignore_ascii_case("allow"))
}

/// The sides that show nothing in the rules that may let someone in: the
/// directory is to be asked whether they can be read.
pub(super) fn bare_sides(records: &Records) -> Vec<(String, Side)> {
    records
        .rules
        .iter()
        .filter(|rule| lets_in(rule) == Some(true))
        .flat_map(|rule| {
            Side::ALL
                .into_iter()
                .filter(|&side| shows_nothing(rule, side))
                .map(|side| (rule.dn.clone(), side))
        })
        .collect()
}

/// Whether the rights a directory tells over an entry, written as
/// `attribute:rights, …`, let all these attributes be read.
pub fn rights_cover(told: &[String], attributes: &[&str]) -> bool {
    let readable: BTreeSet<String> = told
        .iter()
        .flat_map(|value| value.split(','))
        .filter_map(|item| item.trim().split_once(':'))
        .filter(|(_, rights)| rights.contains('r'))
        .map(|(name, _)| name.trim().to_lowercase())
        .collect();
    // "none" holds no "r": nothing else to leave out.
    attributes
        .iter()
        .all(|attribute| readable.contains(&attribute.to_lowercase()))
}

/// The rules that apply to the user and to SSH, and what could not be told.
fn applying<'a>(records: &'a Records, user: &Entry, gaps: &mut Vec<Gap>) -> Vec<&'a Entry> {
    let mut mine = keys(user, "memberOf");
    if mine.is_empty() {
        // Every account of FreeIPA belongs to a group.
        gaps.push(Gap::NoMemberships);
    }
    mine.insert(key(&user.dn));

    let service_groups = Memberships::new(&records.service_groups);
    let ssh: BTreeSet<String> = records
        .services
        .iter()
        .filter(|service| {
            service
                .values("cn")
                .iter()
                .any(|name| name.eq_ignore_ascii_case(SSH))
        })
        .flat_map(|service| service_groups.of(service))
        .collect();
    let services: BTreeSet<String> = records
        .services
        .iter()
        .chain(&records.service_groups)
        .map(|entry| key(&entry.dn))
        .collect();
    let hosts: BTreeSet<String> = records
        .hosts
        .iter()
        .chain(&records.host_groups)
        .map(|entry| key(&entry.dn))
        .collect();

    let mut applying = Vec::new();
    for rule in &records.rules {
        let hidden = || {
            let name = rule.first("cn").unwrap_or(&rule.dn);
            Gap::HiddenRule(name.to_owned())
        };
        // Nothing to see on a side, and nothing saying it may be read.
        let withheld =
            |side| shows_nothing(rule, side) && !records.empty.contains(&(rule.dn.clone(), side));
        match lets_in(rule) {
            None => {
                gaps.push(hidden());
                continue;
            }
            Some(false) => continue,
            Some(true) => {}
        }
        // Whom the rule lets in comes first: what a rule of someone else hides
        // does not matter.
        if withheld(Side::Users) {
            gaps.push(hidden());
            continue;
        }
        if !covers(rule, "userCategory", "memberUser", &mine) {
            continue;
        }
        if withheld(Side::Hosts) || withheld(Side::Services) {
            gaps.push(hidden());
            continue;
        }
        // What the rule names must be readable: it may hold servers, or SSH.
        for (members, known) in [("memberService", &services), ("memberHost", &hosts)] {
            for dn in rule.values(members) {
                if !known.contains(&key(dn)) {
                    gaps.push(Gap::HiddenReference(dn.clone()));
                }
            }
        }
        if covers(rule, "serviceCategory", "memberService", &ssh) {
            applying.push(rule);
        }
    }
    applying
}

/// Reads records into the servers the user may reach.
pub fn evaluate(records: &Records) -> Discovery {
    let mut gaps: Vec<Gap> = records.cut.iter().copied().map(Gap::Cut).collect();
    if records.user.is_none() {
        gaps.push(Gap::NoUser);
    }
    // FreeIPA starts with a rule: seeing none means they are hidden.
    if records.rules.is_empty() {
        gaps.push(Gap::NoRules);
    }
    let rules = match &records.user {
        Some(user) if !records.rules.is_empty() => Some(applying(records, user, &mut gaps)),
        _ => None,
    };

    let memberships = Memberships::new(&records.host_groups);
    let group_names: BTreeMap<String, &str> = records
        .host_groups
        .iter()
        .filter_map(|group| Some((key(&group.dn), group.first("cn")?)))
        .collect();
    let mut servers = Vec::new();
    for host in &records.hosts {
        let Some(name) = host.first("fqdn").filter(|name| !name.is_empty()) else {
            gaps.push(Gap::NamelessHost(host.dn.clone()));
            continue;
        };
        let belongs = memberships.of(host);
        let access = match &rules {
            None => Access::Unverified,
            Some(rules) => {
                let reached = rules
                    .iter()
                    .any(|rule| covers(rule, "hostCategory", "memberHost", &belongs));
                if !reached {
                    continue;
                }
                Access::Verified
            }
        };
        let mut groups: Vec<String> = belongs
            .iter()
            .filter_map(|dn| group_names.get(dn).map(|name| (*name).to_owned()))
            .collect();
        groups.sort();
        servers.push(DiscoveredServer {
            name: name.to_owned(),
            keys: host.values("ipaSshPubKey").to_vec(),
            groups,
            access,
        });
    }
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    Discovery {
        servers,
        rules_read: rules.is_some(),
        gaps,
        kind: DirectoryKind::FreeIpa,
    }
}
