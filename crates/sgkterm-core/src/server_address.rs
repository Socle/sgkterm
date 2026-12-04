// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::{fmt, net::Ipv6Addr, str::FromStr};

const SSH_PORT: u16 = 22;

/// Network address of a server: a name or IP address, and an SSH port.
///
/// Written `host`, `host:port`, or `[ipv6]:port`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    host: String,
    port: u16,
}

impl ServerAddress {
    /// Name or IP address, without brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// TCP port.
    pub fn port(&self) -> u16 {
        self.port
    }
}

/// Why a text is not a server address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// Nothing but blanks.
    Empty,
    /// The host part is neither a name nor an IP address.
    InvalidHost,
    /// The port part is not between 1 and 65535.
    InvalidPort,
}

impl fmt::Display for AddressError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "the address is empty",
            Self::InvalidHost => "the host is not a valid name or IP address",
            Self::InvalidPort => "the port is not a number between 1 and 65535",
        })
    }
}

impl std::error::Error for AddressError {}

impl FromStr for ServerAddress {
    type Err = AddressError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.is_empty() {
            return Err(AddressError::Empty);
        }

        let (host, port) = if let Some(bracketed) = input.strip_prefix('[') {
            split_bracketed(bracketed)?
        } else if let Ok(ip) = input.parse::<Ipv6Addr>() {
            (ip.to_string(), None)
        } else {
            split_plain(input)?
        };

        let port = port.map_or(Ok(SSH_PORT), parse_port)?;
        Ok(Self { host, port })
    }
}

/// Splits what follows the opening bracket of `[ipv6]:port`.
fn split_bracketed(input: &str) -> Result<(String, Option<&str>), AddressError> {
    let (host, rest) = input.split_once(']').ok_or(AddressError::InvalidHost)?;
    let ip: Ipv6Addr = host.parse().map_err(|_| AddressError::InvalidHost)?;
    let port = match rest {
        "" => None,
        _ => Some(rest.strip_prefix(':').ok_or(AddressError::InvalidPort)?),
    };
    Ok((ip.to_string(), port))
}

/// Splits `name:port`, where the name may also be an IPv4 address.
fn split_plain(input: &str) -> Result<(String, Option<&str>), AddressError> {
    let (host, port) = match input.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (input, None),
    };
    if !is_name(host) {
        return Err(AddressError::InvalidHost);
    }
    Ok((host.to_owned(), port))
}

/// A leading dash is refused so that a name is never read as a command option.
fn is_name(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn parse_port(text: &str) -> Result<u16, AddressError> {
    // `u16::from_str` alone would accept a leading `+`.
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AddressError::InvalidPort);
    }
    match text.parse() {
        Ok(0) | Err(_) => Err(AddressError::InvalidPort),
        Ok(port) => Ok(port),
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { host, port } = self;
        match *port {
            SSH_PORT => formatter.write_str(host),
            _ if host.contains(':') => write!(formatter, "[{host}]:{port}"),
            _ => write!(formatter, "{host}:{port}"),
        }
    }
}
