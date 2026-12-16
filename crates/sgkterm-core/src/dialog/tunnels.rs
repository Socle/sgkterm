// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dialogs of tunnels: writing one, and confirming that it listens beyond
//! the computer it listens on.

use super::{Choice, Dialog, Kind, Role, Target, forms::Key};
use crate::{
    i18n::{Language, Text},
    origin::Origin,
    recent::Destination,
    ssh::{Defaults, Forward, destination, printable, split_port},
    tunnels::{NewTunnel, TunnelError, Tunnels, exposed_address},
};

/// The ranks of the fields.
const NAME: usize = 0;
const SERVER: usize = 1;
const PORT: usize = 2;
const DESTINATION: usize = 3;
const LISTEN: usize = 4;
const JUMPS: usize = 5;
const KEY_FILE: usize = 6;
/// The ranks of the kinds, in the order offered.
const LOCAL: usize = 0;
const REMOTE: usize = 1;
const DYNAMIC: usize = 2;

fn written(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

impl Dialog {
    /// Writes a new tunnel, or one of `tunnels` anew.
    pub fn tunnel_form(language: Language, id: Option<u64>, tunnels: &Tunnels) -> Self {
        let edited = id.and_then(|id| tunnels.get(id));
        let title = match edited {
            Some(_) => Text::EditTunnelTitle,
            None => Text::NewTunnelTitle,
        };
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::TunnelForm, language.text(title))
            .field(label(Text::TunnelNameField), false)
            .field(label(Text::TunnelServerField), false)
            .field(label(Text::TunnelPortField), false)
            .field(label(Text::TunnelDestinationField), false)
            .field(label(Text::TunnelListenField), false)
            .field(label(Text::JumpHostsField), false)
            .field(label(Text::KeyFileField), false)
            .buttons(
                language,
                &[(Text::Save, Role::Accept), (Text::Cancel, Role::Cancel)],
            );
        dialog.choices.push(Choice {
            label: label(Text::TunnelKindField),
            options: [Text::LocalKind, Text::RemoteKind, Text::DynamicKind]
                .map(label)
                .to_vec(),
            chosen: LOCAL,
            several: None,
            hint: Some(label(Text::TunnelKindHint)),
            key: Key::Kind,
            inherited: None,
            searchable: false,
        });
        dialog.edited_tunnel = edited.map(|tunnel| tunnel.id);
        if let Some(tunnel) = edited {
            dialog.write_field(NAME, &tunnel.name);
            if let Origin::Remote { typed, .. } = &tunnel.origin {
                dialog.write_field(SERVER, &typed.server);
                dialog.write_field(JUMPS, &typed.jumps);
                dialog.write_field(KEY_FILE, &typed.key);
            }
            let (kind, bind, port, to) = match &tunnel.forward {
                Forward::Local {
                    bind,
                    port,
                    host,
                    host_port,
                } => (LOCAL, bind.clone(), *port, written(host, *host_port)),
                Forward::Remote {
                    bind,
                    port,
                    host,
                    host_port,
                } => (REMOTE, bind.clone(), *port, written(host, *host_port)),
                Forward::Dynamic { port } => (DYNAMIC, None, *port, String::new()),
            };
            dialog.choices[0].chosen = kind;
            dialog.write_field(PORT, &port.to_string());
            dialog.write_field(DESTINATION, &to);
            dialog.write_field(LISTEN, &bind.unwrap_or_default());
        }
        dialog.focus(Target::Field(NAME));
        dialog
    }

    /// The tunnel the form describes, its server resolved as a connection would.
    fn described(&self, language: Language, defaults: &Defaults) -> Result<NewTunnel, String> {
        let wrong = |error| language.tunnel_error(error).to_owned();
        let typed = |rank: usize| {
            self.fields
                .get(rank)
                .map_or("", |field| field.input.text())
                .trim()
        };
        let port: u16 = match typed(PORT) {
            "" => 0,
            port => port.parse().map_err(|_| wrong(TunnelError::BadPort))?,
        };
        let bind = Some(typed(LISTEN).to_owned()).filter(|bind| !bind.is_empty());
        let kind = self.choices.first().map_or(LOCAL, |choice| choice.chosen);
        let forward = if kind == DYNAMIC {
            let forward = Forward::Dynamic { port };
            // A proxy only listens on this computer.
            let elsewhere = Forward::Local {
                bind,
                port,
                host: String::new(),
                host_port: 0,
            };
            if exposed_address(&elsewhere).is_some() {
                return Err(wrong(TunnelError::BadAddress));
            }
            forward
        } else {
            let (host, host_port) = split_port(typed(DESTINATION));
            let host_port = host_port
                .and_then(|port| port.parse().ok())
                .ok_or_else(|| wrong(TunnelError::BadDestination))?;
            let host = host.to_owned();
            if kind == REMOTE {
                Forward::Remote {
                    bind,
                    port,
                    host,
                    host_port,
                }
            } else {
                Forward::Local {
                    bind,
                    port,
                    host,
                    host_port,
                }
            }
        };
        let server = Destination::new(typed(SERVER), typed(JUMPS), typed(KEY_FILE));
        let opening = destination(&server.server, &server.jumps, &server.key, defaults)
            .map_err(|error| language.route_error(&error))?;
        Ok(NewTunnel {
            name: typed(NAME).to_owned(),
            origin: Origin::Remote {
                typed: server,
                server: opening.server,
            },
            forward,
        })
    }

    /// Keeps what the form of a tunnel holds. When it cannot, nothing changes,
    /// the form says why and `false` is given.
    pub fn save_tunnel(
        &mut self,
        language: Language,
        tunnels: &mut Tunnels,
        defaults: &Defaults,
    ) -> bool {
        let done = self.described(language, defaults).and_then(|new| {
            let done = match self.edited_tunnel {
                Some(id) => tunnels.update(id, new),
                None => tunnels.add(new).map(|_| ()),
            };
            done.map_err(|error| language.tunnel_error(error).to_owned())
        });
        match done {
            Ok(()) => true,
            Err(problem) => {
                self.error = Some(problem);
                false
            }
        }
    }

    /// Asks before a tunnel listens beyond the computer it listens on.
    pub fn expose_tunnel(language: Language, address: &str) -> Self {
        let mut dialog = Self::new(Kind::ExposeTunnel, language.text(Text::ExposeTitle)).buttons(
            language,
            &[
                (Text::StartButton, Role::Accept),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body.push(language.exposes(&printable(address)));
        // A stray Return opens nothing.
        dialog.focus(Target::Button(1));
        dialog
    }
}
