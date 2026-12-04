// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The services a domain announces in the DNS (SRV records, RFC 2782), asked to
//! the resolver of the system: it alone knows which server answers for the
//! domains of a VPN.

use std::{fmt, time::Duration};

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "unix.rs")]
mod system;
mod wire;

/// A server announced for a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// Lower goes first.
    pub priority: u16,
    /// Share of the load among equal priorities.
    pub weight: u16,
    /// Its port.
    pub port: u16,
    /// Its name, without the final dot.
    pub target: String,
}

/// Why the resolver gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The servers of a service such as `_ldap._tcp.example.org`, preferred first;
/// none when the domain announces none. Blocks while the resolver answers, for
/// `patience` at most on macOS.
pub fn services(name: &str, patience: Duration) -> Result<Vec<Service>, Error> {
    let mut found = system::query(name, patience)?;
    // A lone "." means that the service is not offered (RFC 2782).
    found.retain(|service| !service.target.is_empty());
    found.sort_by(|a, b| {
        (a.priority, u16::MAX - a.weight, &a.target).cmp(&(
            b.priority,
            u16::MAX - b.weight,
            &b.target,
        ))
    });
    found.dedup();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_that_cannot_exist_announces_nothing() {
        // Reserved for names that never resolve (RFC 6761); no answer at all is
        // accepted too, for machines without a resolver.
        match services("_ldap._tcp.sgkterm.invalid", Duration::from_secs(5)) {
            Ok(found) => assert_eq!(found, []),
            Err(error) => assert!(!error.to_string().is_empty()),
        }
        assert!(services("a\0b", Duration::from_secs(1)).is_err());
    }
}
