// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The forwardings of the configuration, offered as tunnels.

use std::net::IpAddr;

use super::words;
use crate::ssh::{Forward, printable, split_port};

/// `[address:]port`, `*` standing for every address.
fn listening(text: &str) -> Option<(Option<String>, u16)> {
    if let Ok(port) = text.parse() {
        return Some((None, port));
    }
    let (address, port) = split_port(text);
    let address = match address {
        "*" => "0.0.0.0",
        address => address,
    };
    Some((Some(host(address)?), port?.parse().ok()?))
}

/// A host that can be used as written: without tokens to be replaced, which are
/// not.
fn host(text: &str) -> Option<String> {
    let usable = !text.is_empty()
        && !text.contains(['%', '/', '$'])
        && !text.starts_with('-')
        && printable(text) == text;
    usable.then(|| text.to_owned())
}

/// `host:port`.
fn leading_to(text: &str) -> Option<(String, u16)> {
    let (name, port) = split_port(text);
    let port = port?.parse().ok().filter(|port| *port > 0)?;
    Some((host(name)?, port))
}

/// The forwarding of a line, when it is one SGKterm can open. A socket of the
/// computer, a proxy of the server and a proxy listening elsewhere are not.
pub(super) fn read(keyword: &str, rest: &str) -> Option<Forward> {
    let words = words(rest)?;
    match (keyword, words.as_slice()) {
        ("localforward" | "remoteforward", [from, to]) => {
            let (bind, port) = listening(from)?;
            let (host, host_port) = leading_to(to)?;
            Some(if keyword == "localforward" {
                Forward::Local {
                    bind,
                    port,
                    host,
                    host_port,
                }
            } else {
                Forward::Remote {
                    bind,
                    port,
                    host,
                    host_port,
                }
            })
        }
        ("dynamicforward", [from]) => {
            let (bind, port) = listening(from)?;
            let local = bind.is_none_or(|bind| {
                bind == "localhost"
                    || bind
                        .parse::<IpAddr>()
                        .is_ok_and(|address| address.is_loopback())
            });
            local.then_some(Forward::Dynamic { port })
        }
        _ => None,
    }
}
