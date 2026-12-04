// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The few messages of SOCKS 5 a dynamic tunnel understands: no
//! authentication, outgoing connections only, names left to the server to
//! resolve (RFC 1928).

use std::net::{Ipv4Addr, Ipv6Addr};

use tokio::io::{self, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const VERSION: u8 = 5;
const NO_AUTHENTICATION: u8 = 0;
const NO_METHOD: u8 = 0xff;
const CONNECT: u8 = 1;

/// What a reply says of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Done = 0,
    Failed = 1,
    Forbidden = 2,
    Refused = 5,
    UnknownCommand = 7,
    UnknownAddress = 8,
}

/// Answers a request.
pub(super) async fn reply<S: AsyncWrite + Unpin>(stream: &mut S, status: Status) -> io::Result<()> {
    // The address bound on the far side is not known, nor needed.
    let reply = [VERSION, status as u8, 0, 1, 0, 0, 0, 0, 0, 0];
    stream.write_all(&reply).await
}

/// Greets a client and reads where it wants to connect. `None` once it was told
/// why not, or when it does not speak this protocol.
pub(super) async fn accept<S>(stream: &mut S) -> io::Result<Option<(String, u16)>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut greeting = [0; 2];
    stream.read_exact(&mut greeting).await?;
    if greeting[0] != VERSION {
        return Ok(None);
    }
    let mut methods = vec![0; usize::from(greeting[1])];
    stream.read_exact(&mut methods).await?;
    if !methods.contains(&NO_AUTHENTICATION) {
        stream.write_all(&[VERSION, NO_METHOD]).await?;
        return Ok(None);
    }
    stream.write_all(&[VERSION, NO_AUTHENTICATION]).await?;

    let mut request = [0; 4];
    stream.read_exact(&mut request).await?;
    let [version, command, _, kind] = request;
    if version != VERSION {
        return Ok(None);
    }
    if command != CONNECT {
        reply(stream, Status::UnknownCommand).await?;
        return Ok(None);
    }
    let host = match kind {
        1 => {
            let mut address = [0; 4];
            stream.read_exact(&mut address).await?;
            Some(Ipv4Addr::from(address).to_string())
        }
        3 => {
            let length = stream.read_u8().await?;
            let mut name = vec![0; usize::from(length)];
            stream.read_exact(&mut name).await?;
            // A name goes to the server as it is: it must be one.
            String::from_utf8(name).ok().filter(|name| {
                !name.is_empty() && !name.chars().any(|c| c.is_control() || c.is_whitespace())
            })
        }
        4 => {
            let mut address = [0; 16];
            stream.read_exact(&mut address).await?;
            Some(Ipv6Addr::from(address).to_string())
        }
        _ => {
            reply(stream, Status::UnknownAddress).await?;
            return Ok(None);
        }
    };
    let port = stream.read_u16().await?;
    let Some(host) = host else {
        reply(stream, Status::Failed).await?;
        return Ok(None);
    };
    Ok(Some((host, port)))
}
