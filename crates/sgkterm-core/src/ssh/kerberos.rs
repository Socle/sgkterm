// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `gssapi-with-mic`: proving who the user is with a Kerberos ticket.

use libgssapi::{
    context::{ClientCtx, CtxFlags, SecurityContext},
    error::{Error as GssError, MajorFlags},
    name::Name,
    oid::{GSS_MECH_KRB5, GSS_NT_HOSTBASED_SERVICE},
};
use russh::{GssapiAuthenticator, GssapiStep, SendError};
use sgkterm_krb5::{Reason, ThreadCache};

use super::printable;

/// The Kerberos 5 mechanism, 1.2.840.113554.1.2.2, as SSH names it: in DER.
pub(super) const MECHANISM: [u8; 11] = [
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x12, 0x01, 0x02, 0x02,
];

/// The part of a GSSAPI status naming what went wrong.
const ROUTINE: u32 = 0x00ff_0000;

/// Which servers receive the ticket of the user, and may then act in their name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Delegation {
    /// None.
    #[default]
    Never,
    /// Those the realm marks as safe for it.
    IfTrusted,
    /// Any server asking for it, as an SSH configuration may require.
    Always,
}

/// Why Kerberos did not open an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KerberosFailure {
    /// There is no ticket to show.
    NoTicket,
    /// The ticket is past its end.
    Expired,
    /// The realm knows no server by this name.
    UnknownService {
        /// The name that was asked for.
        service: String,
    },
    /// No server of the realm answered.
    NoKdc,
    /// The server did not accept the ticket for this account.
    Refused,
    /// Anything else, in the words of Kerberos.
    Other {
        /// What went wrong.
        reason: String,
    },
}

/// Why an exchange stopped.
#[derive(Debug)]
pub(super) enum Abort {
    Kerberos(KerberosFailure),
    /// The connection is gone.
    Lost,
}

impl From<SendError> for Abort {
    fn from(_: SendError) -> Self {
        Self::Lost
    }
}

fn failure(error: GssError, service: &str) -> KerberosFailure {
    let status = error.major.bits() & ROUTINE;
    if status == MajorFlags::GSS_S_CREDENTIALS_EXPIRED.bits() {
        return KerberosFailure::Expired;
    }
    match sgkterm_krb5::reason(error.minor) {
        Reason::NoTicket => KerberosFailure::NoTicket,
        Reason::Expired => KerberosFailure::Expired,
        Reason::UnknownService => KerberosFailure::UnknownService {
            service: service.to_owned(),
        },
        Reason::NoKdc => KerberosFailure::NoKdc,
        Reason::Other if status == MajorFlags::GSS_S_NO_CRED.bits() => KerberosFailure::NoTicket,
        Reason::Other => KerberosFailure::Other {
            reason: printable(&error.to_string()),
        },
    }
}

/// One authentication with a server.
pub(super) struct Exchange {
    context: ClientCtx,
    service: String,
    /// Obtained before the server is told of the method.
    first: Option<Vec<u8>>,
}

impl Exchange {
    /// Prepares the proof for a server, with the tickets of `cache`, or of the
    /// cache the computer designates. Blocks while the realm is asked for the
    /// ticket of that server.
    pub(super) fn start(
        host: &str,
        delegation: Delegation,
        cache: Option<&str>,
    ) -> Result<Self, KerberosFailure> {
        // Kerberos completes a short name as the computer is configured to.
        let service = format!("host@{host}");
        let other = |reason: String| KerberosFailure::Other { reason };
        let _cache = ThreadCache::set(cache).map_err(|error| other(error.to_string()))?;
        let target = Name::new(service.as_bytes(), Some(GSS_NT_HOSTBASED_SERVICE))
            .map_err(|error| failure(error, &service))?;
        let delegation = match delegation {
            Delegation::Never => CtxFlags::empty(),
            Delegation::IfTrusted => CtxFlags::GSS_C_DELEG_POLICY_FLAG,
            Delegation::Always => CtxFlags::GSS_C_DELEG_FLAG,
        };
        let flags = CtxFlags::GSS_C_MUTUAL_FLAG | CtxFlags::GSS_C_INTEG_FLAG | delegation;
        let mut context = ClientCtx::new(None, target, flags, Some(GSS_MECH_KRB5));
        let first = context
            .step(None, None)
            .map_err(|error| failure(error, &service))?
            .map(|token| token.to_vec());
        Ok(Self {
            context,
            service,
            first,
        })
    }

    fn advance(
        &mut self,
        selected: Option<Vec<u8>>,
        input: Option<Vec<u8>>,
        signed: &[u8],
    ) -> Result<GssapiStep, KerberosFailure> {
        let other = |reason: &str| KerberosFailure::Other {
            reason: reason.to_owned(),
        };
        if selected.is_some_and(|mechanism| mechanism != MECHANISM) {
            return Err(other("the server chose another mechanism"));
        }
        let token = match input {
            None => self.first.take(),
            // Reading the answer of the server asks nothing of the realm.
            Some(input) => self
                .context
                .step(Some(&input), None)
                .map_err(|error| failure(error, &self.service))?
                .map(|token| token.to_vec()),
        };
        if !self.context.is_complete() {
            let token = token.ok_or_else(|| other("nothing to answer the server with"))?;
            return Ok(GssapiStep::Continue { token });
        }
        // Ties the proof to this very SSH connection.
        let mic = self
            .context
            .get_mic(signed)
            .map_err(|error| failure(error, &self.service))?;
        Ok(GssapiStep::Complete {
            token,
            mic: Some(mic.to_vec()),
        })
    }
}

impl GssapiAuthenticator for Exchange {
    type Error = Abort;

    async fn gssapi_step(
        &mut self,
        selected: Option<Vec<u8>>,
        input: Option<Vec<u8>>,
        signed: Vec<u8>,
    ) -> Result<GssapiStep, Abort> {
        self.advance(selected, input, &signed)
            .map_err(Abort::Kerberos)
    }
}
