// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Kerberos tickets, as the caches of this computer hold them.

use std::time::Duration;

pub use sgkterm_krb5::{Cache as TicketCache, Error as KerberosError, LoginError, Ticket};
use sgkterm_krb5::{Context, Login};

/// Whether the Kerberos configuration in use designates a realm.
pub fn names_a_realm() -> bool {
    Context::new().is_ok_and(|mut context| context.default_realm().is_some())
}

use crate::ssh::Secret;

/// How long a ticket is asked to be renewable; the realm may grant less.
const RENEWABLE: Duration = Duration::from_secs(7 * 24 * 3600);

/// What it takes to obtain a ticket.
#[derive(Debug, Clone)]
pub struct TicketRequest {
    /// The account, with its realm unless it is that of the computer.
    pub principal: String,
    /// Its password.
    pub password: Secret,
    /// The one-time code of an account that needs one.
    pub code: Option<Secret>,
    /// The cache receiving the ticket, instead of that of the computer.
    pub cache: Option<String>,
    /// File of the authority of the realm, for a computer that does not know it;
    /// only a one-time code needs it.
    pub authority: Option<String>,
}

/// Obtains a ticket and keeps it. Blocks while the realm is asked.
pub fn obtain(request: &TicketRequest) -> Result<TicketCache, LoginError> {
    let authority = request
        .authority
        .as_ref()
        .map(|file| format!("FILE:{file}"));
    Context::new()?.login(&Login {
        principal: request.principal.trim(),
        password: request.password.expose().as_bytes(),
        code: request.code.as_ref().map(|code| code.expose().as_bytes()),
        cache: request.cache.as_deref(),
        anchors: authority.as_deref(),
        renewable_for: RENEWABLE,
    })
}

/// Renews the ticket of a cache, without any password. Blocks while the realm is
/// asked.
pub fn renew(cache: &str) -> Result<TicketCache, LoginError> {
    Context::new()?.renew(cache)
}

/// The ticket caches: those of the cache `default` names when given, otherwise
/// those the configuration of the computer designates.
pub fn caches(default: Option<&str>) -> Result<Vec<TicketCache>, KerberosError> {
    let mut context = Context::new()?;
    if let Some(name) = default {
        context.set_default_cache(name)?;
    }
    context.caches()
}
