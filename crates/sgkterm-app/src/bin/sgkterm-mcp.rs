// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an MCP client runs: it carries the lines of the client to the socket of
//! SGKterm and back. It holds nothing and decides nothing.

use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Instant,
};

use sgkterm_core::mcp::{MAX_BYTES, Session, offline};

/// Tells a client to read the list of tools again.
const CHANGED: &str = r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#;

struct Link {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Link {
    fn to(socket: &str) -> Option<Self> {
        let writer = UnixStream::connect(socket).ok()?;
        let reader = BufReader::new(writer.try_clone().ok()?);
        Some(Self { reader, writer })
    }

    fn send(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.writer, "{line}")
    }

    fn receive(&mut self) -> io::Result<String> {
        let mut reply = String::new();
        if self.reader.read_line(&mut reply)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(reply)
    }
}

/// Whether a line is answered: notifications bear no number.
fn answered(line: &str) -> bool {
    line.len() > MAX_BYTES
        || serde_json::from_str::<serde_json::Value>(line)
            .map_or(true, |request| request.get("id").is_some())
}

fn main() -> io::Result<()> {
    let Some(socket) = env::args().nth(1) else {
        eprintln!("usage: sgkterm-mcp <socket of SGKterm>");
        return Ok(());
    };
    let mut link: Option<Link> = None;
    // The greeting, given again to an application started or restarted since.
    let mut greeting: Option<String> = None;
    let mut session = Session::default();
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.contains("\"initialize\"") {
            greeting = Some(line.clone());
        }
        let expects = answered(&line);
        let mut reply = None;
        // A link gone stale is opened once more.
        for _ in 0..2 {
            if link.is_none() {
                link = Link::to(&socket);
                if let (Some(link), Some(greeting)) = (&mut link, &greeting)
                    && *greeting != line
                    && link.send(greeting).is_ok()
                    && link.receive().is_ok()
                {
                    // It may not be the version the client read the tools of.
                    writeln!(out, "{CHANGED}")?;
                }
            }
            let Some(open) = &mut link else { break };
            let done = open.send(&line).and_then(|()| {
                if expects {
                    open.receive().map(Some)
                } else {
                    Ok(None)
                }
            });
            match done {
                Ok(found) => {
                    reply = found;
                    break;
                }
                Err(_) => link = None,
            }
        }
        let reply = reply.or_else(|| {
            link.is_none()
                .then(|| offline(&line, &mut session, Instant::now()))
                .flatten()
        });
        if let Some(reply) = reply {
            writeln!(out, "{}", reply.trim_end())?;
            out.flush()?;
        }
    }
    Ok(())
}
