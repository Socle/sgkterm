// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reaching a server through a proxy: SOCKS 5 (RFC 1928, with the account and
//! password of RFC 1929) or HTTP `CONNECT`. Only the opening of the tunnel is
//! done here, on any stream; what follows is the SSH of the server. The name of
//! the server is given to the proxy to resolve, never looked up here, so that a
//! network which hides its names keeps them hidden. The password of the proxy is
//! never part of its address.

use std::{fmt, net::IpAddr, str::FromStr};

use tokio::io::{self, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The longest answer of an HTTP proxy read, in bytes.
const LONGEST_HEAD: usize = 8 * 1024;
/// What an address, a name or an account may take at most.
const LONGEST_NAME: usize = 255;
const SOCKS: u8 = 5;

/// What a proxy speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    /// SOCKS 5.
    Socks5,
    /// HTTP, asked to `CONNECT`.
    Http,
}

/// A proxy: what it speaks, the account it asks for if any, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySpec {
    /// What it speaks.
    pub kind: ProxyKind,
    /// The account it asks for. Its password is in the vault, never here.
    pub user: Option<String>,
    /// Its name or address.
    pub host: String,
    /// Its port.
    pub port: u16,
}

impl ProxySpec {
    /// `account@proxy:port`, as the vault names what belongs to the account.
    pub fn account(&self) -> String {
        format!(
            "{}@{}",
            self.user.as_deref().unwrap_or_default(),
            self.authority()
        )
    }

    fn authority(&self) -> String {
        authority(&self.host, self.port)
    }
}

/// `host:port`, an address of the sixth kind in brackets.
fn authority(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

impl fmt::Display for ProxySpec {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match self.kind {
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Http => "http",
        };
        match &self.user {
            Some(user) => write!(out, "{scheme}://{user}@{}", self.authority()),
            None => write!(out, "{scheme}://{}", self.authority()),
        }
    }
}

/// Why an address is not that of a proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadProxy(pub &'static str);

impl fmt::Display for BadProxy {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.0)
    }
}

impl std::error::Error for BadProxy {}

impl FromStr for ProxySpec {
    type Err = BadProxy;

    /// Reads `socks5://[account@]host[:port]` or `http://[account@]host[:port]`.
    fn from_str(text: &str) -> Result<Self, BadProxy> {
        if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(BadProxy(
                "a proxy address has no space nor control character",
            ));
        }
        let (kind, port, rest) = if let Some(rest) = text.strip_prefix("socks5://") {
            (ProxyKind::Socks5, 1080, rest)
        } else if let Some(rest) = text.strip_prefix("http://") {
            (ProxyKind::Http, 3128, rest)
        } else {
            return Err(BadProxy("a proxy address begins with socks5:// or http://"));
        };
        let (user, place) = match rest.rsplit_once('@') {
            Some((user, place)) => (Some(user), place),
            None => (None, rest),
        };
        if let Some(user) = user
            && (user.is_empty() || user.len() > LONGEST_NAME || user.contains([':', '@', '/']))
        {
            return Err(BadProxy(
                "the account of a proxy is a name; its password is kept in the vault",
            ));
        }
        if place.contains('/') {
            return Err(BadProxy("a proxy address has no path"));
        }
        let (host, given) = if let Some(inner) = place.strip_prefix('[') {
            let (host, after) = inner
                .split_once(']')
                .ok_or(BadProxy("an address in brackets is not closed"))?;
            let given = match after {
                "" => None,
                after => Some(after.strip_prefix(':').ok_or(BadProxy("bad proxy port"))?),
            };
            (host, given)
        } else {
            match place.split_once(':') {
                Some((host, given)) => (host, Some(given)),
                None => (place, None),
            }
        };
        if host.is_empty()
            || host.len() > LONGEST_NAME
            || (host.contains(':') && host.parse::<IpAddr>().is_err())
        {
            return Err(BadProxy("a proxy address names its machine"));
        }
        let port = match given {
            None => port,
            Some(given) => given
                .parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or(BadProxy("the port of a proxy is from 1 to 65535"))?,
        };
        Ok(Self {
            kind,
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
        })
    }
}

/// Why a tunnel could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyError {
    /// The server named is not a name a proxy can be given.
    BadTarget,
    /// The proxy wants an account and none was given.
    NeedsAccount,
    /// The proxy refused the password.
    PasswordRefused,
    /// The proxy refused to reach the server, and said why.
    Refused(String),
    /// The proxy answered something this does not understand.
    Protocol(String),
    /// The connection to the proxy failed.
    Io(String),
}

impl fmt::Display for ProxyError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadTarget => out.write_str("the server has no name a proxy can take"),
            Self::NeedsAccount => out.write_str("the proxy asks for an account"),
            Self::PasswordRefused => out.write_str("the proxy refused the password"),
            Self::Refused(why) => write!(out, "the proxy refused: {why}"),
            Self::Protocol(why) => write!(out, "the proxy answered something unexpected: {why}"),
            Self::Io(why) => write!(out, "the proxy: {why}"),
        }
    }
}

impl std::error::Error for ProxyError {}

impl From<io::Error> for ProxyError {
    fn from(error: io::Error) -> Self {
        Self::Io(if error.kind() == io::ErrorKind::UnexpectedEof {
            "it closed the connection".to_owned()
        } else {
            error.to_string()
        })
    }
}

/// Asks the proxy on `stream` to open a connection to `host:port`; once this
/// returns, `stream` is that connection.
pub async fn proxy_tunnel<S>(
    stream: &mut S,
    proxy: &ProxySpec,
    password: Option<&str>,
    host: &str,
    port: u16,
) -> Result<(), ProxyError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if host.is_empty()
        || host.len() > LONGEST_NAME
        || host.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(ProxyError::BadTarget);
    }
    match proxy.kind {
        ProxyKind::Socks5 => socks(stream, proxy, password, host, port).await,
        ProxyKind::Http => http(stream, proxy, password, host, port).await,
    }
}

async fn socks<S>(
    stream: &mut S,
    proxy: &ProxySpec,
    password: Option<&str>,
    host: &str,
    port: u16,
) -> Result<(), ProxyError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let methods: &[u8] = if proxy.user.is_some() { &[0, 2] } else { &[0] };
    let mut greeting = vec![SOCKS, methods.len() as u8];
    greeting.extend_from_slice(methods);
    stream.write_all(&greeting).await?;
    let mut choice = [0; 2];
    stream.read_exact(&mut choice).await?;
    if choice[0] != SOCKS {
        return Err(ProxyError::Protocol("not SOCKS 5".to_owned()));
    }
    match choice[1] {
        0 => {}
        2 if proxy.user.is_some() => {
            let user = proxy.user.as_deref().unwrap_or_default();
            let password = password.unwrap_or_default();
            if password.len() > LONGEST_NAME {
                return Err(ProxyError::Protocol(
                    "SOCKS 5 takes passwords of 255 bytes at most".to_owned(),
                ));
            }
            let mut request = vec![1, user.len() as u8];
            request.extend_from_slice(user.as_bytes());
            request.push(password.len() as u8);
            request.extend_from_slice(password.as_bytes());
            stream.write_all(&request).await?;
            let mut status = [0; 2];
            stream.read_exact(&mut status).await?;
            if status[0] != 1 {
                return Err(ProxyError::Protocol(
                    "not the answer to an account".to_owned(),
                ));
            }
            if status[1] != 0 {
                return Err(ProxyError::PasswordRefused);
            }
        }
        0xff if proxy.user.is_none() => return Err(ProxyError::NeedsAccount),
        0xff => {
            return Err(ProxyError::Refused(
                "no method of signing in accepted".to_owned(),
            ));
        }
        other => {
            return Err(ProxyError::Protocol(format!(
                "method {other} was not offered"
            )));
        }
    }

    let mut request = vec![SOCKS, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            request.push(1);
            request.extend_from_slice(&address.octets());
        }
        Ok(IpAddr::V6(address)) => {
            request.push(4);
            request.extend_from_slice(&address.octets());
        }
        Err(_) => {
            request.push(3);
            request.push(host.len() as u8);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await?;

    let mut head = [0; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != SOCKS {
        return Err(ProxyError::Protocol("not SOCKS 5".to_owned()));
    }
    if head[1] != 0 {
        return Err(ProxyError::Refused(
            match head[1] {
                1 => "general failure",
                2 => "not allowed by its rules",
                3 => "network unreachable",
                4 => "host unreachable",
                5 => "connection refused",
                6 => "time to live expired",
                7 => "command not supported",
                8 => "address type not supported",
                _ => "unknown reason",
            }
            .to_owned(),
        ));
    }
    // The address it bound is of no use, but is not left in the stream.
    let rest = match head[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await?),
        other => return Err(ProxyError::Protocol(format!("address type {other}"))),
    };
    let mut bound = vec![0; rest + 2];
    stream.read_exact(&mut bound).await?;
    Ok(())
}

async fn http<S>(
    stream: &mut S,
    proxy: &ProxySpec,
    password: Option<&str>,
    host: &str,
    port: u16,
) -> Result<(), ProxyError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let target = authority(host, port);
    let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if let Some(user) = &proxy.user {
        let credentials = format!("{user}:{}", password.unwrap_or_default());
        request.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            base64(credentials.as_bytes())
        ));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    // One byte at a time: what follows the head is the server's.
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= LONGEST_HEAD {
            return Err(ProxyError::Protocol(
                "an answer that does not end".to_owned(),
            ));
        }
        head.push(stream.read_u8().await?);
    }
    let line = head.split(|&byte| byte == b'\r').next().unwrap_or_default();
    let line = String::from_utf8_lossy(line);
    let mut words = line.splitn(3, ' ');
    let (version, code) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    );
    let code: u16 = code
        .parse()
        .ok()
        .filter(|_| version.starts_with("HTTP/1."))
        .ok_or_else(|| ProxyError::Protocol("not an HTTP answer".to_owned()))?;
    match code {
        200..=299 => Ok(()),
        407 if proxy.user.is_some() => Err(ProxyError::PasswordRefused),
        407 => Err(ProxyError::NeedsAccount),
        _ => {
            let reason: String = words
                .next()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect();
            Err(ProxyError::Refused(
                format!("{code} {reason}").trim_end().to_owned(),
            ))
        }
    }
}

/// Bytes in base64, as `Proxy-Authorization` takes them.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |value, (place, &byte)| {
                value | u32::from(byte) << (16 - 8 * place)
            });
        for place in 0..4 {
            if place <= chunk.len() {
                out.push(char::from(
                    DIGITS[(value >> (18 - 6 * place) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}
