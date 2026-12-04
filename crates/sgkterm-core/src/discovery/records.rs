// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a directory answers, entry by entry.

use std::collections::{BTreeMap, BTreeSet};

/// An entry of the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its distinguished name.
    pub dn: String,
    /// Its attributes, by name in lower case.
    attributes: BTreeMap<String, Vec<String>>,
}

impl Entry {
    /// An entry from pairs of a name and a value; a name may come back.
    pub fn new(dn: String, values: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut attributes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, value) in values {
            attributes
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(value);
        }
        Self { dn, attributes }
    }

    /// The values of an attribute, whatever the case of its name.
    pub fn values(&self, name: &str) -> &[String] {
        self.attributes
            .get(&name.to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// The first value of an attribute.
    pub fn first(&self, name: &str) -> Option<&str> {
        self.values(name).first().map(String::as_str)
    }
}

/// A kind of entries a discovery reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The user.
    User,
    /// The hosts.
    Hosts,
    /// The groups of hosts.
    HostGroups,
    /// The access rules.
    Rules,
    /// The services the rules name.
    Services,
    /// The groups of services.
    ServiceGroups,
}

impl Part {
    /// Every kind.
    pub const ALL: [Self; 6] = [
        Self::User,
        Self::Hosts,
        Self::HostGroups,
        Self::Rules,
        Self::Services,
        Self::ServiceGroups,
    ];
}

/// One of the three things a rule names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// Whom it lets in.
    Users,
    /// The hosts it opens.
    Hosts,
    /// The services it allows.
    Services,
}

impl Side {
    /// Every one.
    pub const ALL: [Self; 3] = [Self::Users, Self::Hosts, Self::Services];

    /// The attributes of a rule that fill it: the one naming entries, then the
    /// one naming a whole category.
    pub fn attributes(self) -> [&'static str; 2] {
        match self {
            Self::Users => ["memberUser", "userCategory"],
            Self::Hosts => ["memberHost", "hostCategory"],
            Self::Services => ["memberService", "serviceCategory"],
        }
    }
}

/// Everything read for one discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Records {
    /// The entry of the user, if it can be read.
    pub user: Option<Entry>,
    /// The hosts.
    pub hosts: Vec<Entry>,
    /// The groups of hosts.
    pub host_groups: Vec<Entry>,
    /// The access rules.
    pub rules: Vec<Entry>,
    /// The services.
    pub services: Vec<Entry>,
    /// The groups of services.
    pub service_groups: Vec<Entry>,
    /// What the directory did not give whole.
    pub cut: Vec<Part>,
    /// The sides of rules, by the name of the rule, that show nothing and that
    /// the directory says the user may read: they are empty, not hidden.
    pub empty: BTreeSet<(String, Side)>,
}
