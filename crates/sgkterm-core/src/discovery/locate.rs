// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which directory to ask, then asking it.

use std::{net::IpAddr, time::Duration};

use sgkterm_dns::Service;
use sgkterm_krb5::Context;

use super::{Directory, DirectoryError, DirectoryKind, Discovery, computers, evaluate};
use crate::discovery::ldap::{read_any, read_authorities};

/// Time allowed to the DNS.
const PATIENCE: Duration = Duration::from_secs(5);

/// What a discovery starts from. What is absent is found from the account and
/// the configuration of the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryRequest {
    /// The account whose ticket opens the directory, with its realm.
    pub principal: String,
    /// The realm, instead of that of the account.
    pub realm: Option<String>,
    /// The directory server, written `name[:port]`.
    pub directory: Option<String>,
    /// The ticket cache, instead of that of the computer.
    pub cache: Option<String>,
    /// The kind of the directory, instead of the one it shows itself to be.
    pub kind: Option<DirectoryKind>,
    /// Whether the computers of an Active Directory that run Windows are listed.
    pub windows: bool,
}

/// The name under which the domain of a realm announces its directory.
pub fn service_name(realm: &str) -> String {
    format!("_ldap._tcp.{}", realm.to_ascii_lowercase())
}

/// A server written `name[:port]`, unless it is an address or something else.
fn written(text: &str, port: Option<u16>) -> Option<Directory> {
    let text = text.trim();
    let (name, given) = match text.split_once(':') {
        Some((name, port)) => (name, Some(port.parse::<u16>().ok()?)),
        None => (text, None),
    };
    let named = !name.is_empty()
        && name.parse::<IpAddr>().is_err()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte));
    named.then(|| Directory {
        port: port.or(given).unwrap_or(389),
        ..Directory::new(name.trim_end_matches('.'))
    })
}

/// The directories to ask, in order: the one the user named if any; otherwise
/// those the DNS announces, then the servers of the realm the configuration of
/// the computer lists, which in FreeIPA and Active Directory hold the directory
/// too.
pub fn candidates(
    chosen: Option<&str>,
    announced: &[Service],
    configured: &[String],
) -> Vec<Directory> {
    if let Some(chosen) = chosen.filter(|chosen| !chosen.trim().is_empty()) {
        return written(chosen, None).into_iter().collect();
    }
    let announced = announced.iter().map(|service| Directory {
        port: service.port,
        ..Directory::new(service.target.clone())
    });
    // The port written there is that of Kerberos.
    let configured = configured
        .iter()
        .filter_map(|server| written(server, Some(389)));
    let mut found: Vec<Directory> = Vec::new();
    for directory in announced.chain(configured) {
        if !found.contains(&directory) {
            found.push(directory);
        }
    }
    found
}

/// The realm asked about.
fn realm_of(request: &DiscoveryRequest) -> String {
    request
        .realm
        .as_deref()
        .or_else(|| request.principal.rsplit_once('@').map(|(_, realm)| realm))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// The directories to ask for a request.
fn found(request: &DiscoveryRequest, realm: &str) -> Vec<Directory> {
    let chosen = request.directory.as_deref();
    let unnamed = chosen.is_none_or(|chosen| chosen.trim().is_empty());
    let (mut announced, mut configured) = (Vec::new(), Vec::new());
    if unnamed && !realm.is_empty() {
        // Either source may be silent: the other one may do.
        announced = sgkterm_dns::services(&service_name(realm), PATIENCE).unwrap_or_default();
        if let Ok(mut context) = Context::new() {
            configured = context.configured_servers(realm);
        }
    }
    candidates(chosen, &announced, &configured)
}

/// Finds the directory of the realm and reads the certificates of its
/// authorities, in DER. Blocks while it does.
pub fn authorities(request: &DiscoveryRequest) -> Result<Vec<Vec<u8>>, DirectoryError> {
    let realm = realm_of(request);
    let mut failure = DirectoryError::NotFound {
        realm: realm.clone(),
    };
    for directory in found(request, &realm) {
        match read_authorities(&directory, &request.principal, request.cache.as_deref()) {
            Err(error @ DirectoryError::Unreachable { .. }) => failure = error,
            answer => return answer,
        }
    }
    Err(failure)
}

/// Finds the directory of the realm and reads which servers the account may
/// reach. Gives the realm with them. Blocks while it does.
pub fn discover(request: &DiscoveryRequest) -> Result<(String, Discovery), DirectoryError> {
    let realm = realm_of(request);
    let mut failure = DirectoryError::NotFound {
        realm: realm.clone(),
    };
    for directory in found(request, &realm) {
        let cache = request.cache.as_deref();
        match read_any(&directory, &request.principal, cache, request.kind) {
            Ok((kind, records)) => {
                let discovery = match kind {
                    DirectoryKind::FreeIpa => evaluate(&records),
                    DirectoryKind::ActiveDirectory => computers(&records, request.windows),
                };
                return Ok((realm, discovery));
            }
            // Another server of the realm may answer.
            Err(error @ DirectoryError::Unreachable { .. }) => failure = error,
            Err(error) => return Err(error),
        }
    }
    Err(failure)
}
