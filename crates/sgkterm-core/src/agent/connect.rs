// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes SGKterm in the configuration of an agent, and takes it out. Nothing
//! else of the file changes, a copy of what it was is kept, and a file not
//! understood is left alone.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use crate::files;

/// The name SGKterm bears in a configuration.
const NAME: &str = "sgkterm";
/// The suffix of the copy kept.
const BACKUP: &str = ".sgkterm-backup";

/// The agents SGKterm knows how to be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    /// Claude Code, of Anthropic.
    ClaudeCode,
    /// Codex, of OpenAI.
    Codex,
    /// The Cursor editor.
    Cursor,
}

/// Every one of them.
pub const AGENTS: [Agent; 3] = [Agent::ClaudeCode, Agent::Codex, Agent::Cursor];

impl Agent {
    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
        }
    }

    /// Its configuration file.
    pub fn file(self, home: &Path) -> PathBuf {
        match self {
            Self::ClaudeCode => home.join(".claude.json"),
            Self::Codex => home.join(".codex/config.toml"),
            Self::Cursor => home.join(".cursor/mcp.json"),
        }
    }

    /// Whether it seems installed for this user.
    fn found(self, home: &Path) -> bool {
        let file = self.file(home);
        file.exists()
            || match self {
                Self::ClaudeCode => home.join(".claude").is_dir(),
                Self::Codex | Self::Cursor => file.parent().is_some_and(Path::is_dir),
            }
    }

    /// The block to copy by hand.
    pub fn block(self, server: &Server) -> String {
        match self {
            Self::Codex => toml_block(server),
            _ => serde_json::to_string_pretty(&json!({"mcpServers": {NAME: entry(server)}}))
                .unwrap_or_default(),
        }
    }
}

/// What an agent runs to reach SGKterm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// The program.
    pub command: String,
    /// What it is given.
    pub args: Vec<String>,
}

/// Where an agent stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It is not installed.
    NotFound,
    /// SGKterm is not in its configuration.
    Absent,
    /// It is, as it should be.
    Connected,
    /// It is, with another command: to connect again.
    Outdated,
    /// Its file is not understood.
    Unreadable,
}

/// Where an agent stands for the user whose home this is.
pub fn state(agent: Agent, home: &Path, server: &Server) -> State {
    if !agent.found(home) {
        return State::NotFound;
    }
    let Ok(text) = read(&agent.file(home)) else {
        return State::Unreadable;
    };
    let written = match agent {
        Agent::Codex => text.parse::<toml::Table>().ok().map(|table| {
            table
                .get("mcp_servers")
                .and_then(|servers| servers.get(NAME))
                .map(|found| {
                    let command = found.get("command").and_then(|value| value.as_str());
                    let args = found.get("args").and_then(|value| value.as_array());
                    command == Some(&server.command)
                        && args.is_some_and(|args| {
                            args.iter()
                                .map(|arg| arg.as_str())
                                .eq(server.args.iter().map(|arg| Some(arg.as_str())))
                        })
                })
        }),
        _ => object(&text).map(|root| {
            root.get("mcpServers")
                .and_then(|servers| servers.get(NAME))
                .map(|found| {
                    found["command"] == server.command && found["args"] == json!(server.args)
                })
        }),
    };
    match written {
        None => State::Unreadable,
        Some(None) => State::Absent,
        Some(Some(true)) => State::Connected,
        Some(Some(false)) => State::Outdated,
    }
}

/// Writes SGKterm in the configuration of an installed agent.
pub fn connect(agent: Agent, home: &Path, server: &Server) -> io::Result<()> {
    if !agent.found(home) {
        return Err(io::ErrorKind::NotFound.into());
    }
    change(agent, home, Some(server))
}

/// Takes SGKterm out of it.
pub fn disconnect(agent: Agent, home: &Path) -> io::Result<()> {
    change(agent, home, None)
}

fn change(agent: Agent, home: &Path, server: Option<&Server>) -> io::Result<()> {
    let file = agent.file(home);
    let before = read(&file)?;
    let after = match agent {
        Agent::Codex => toml_with(&before, server)?,
        _ => json_with(&before, server)?,
    };
    if after != before {
        write(&file, &before, &after)?;
    }
    Ok(())
}

/// The content of a file, empty when it is not there yet.
fn read(file: &Path) -> io::Result<String> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

fn object(text: &str) -> Option<Map<String, Value>> {
    if text.trim().is_empty() {
        return Some(Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(root)) => Some(root),
        _ => None,
    }
}

fn entry(server: &Server) -> Value {
    json!({"command": server.command, "args": server.args})
}

fn not_understood() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the file is not understood")
}

fn json_with(before: &str, server: Option<&Server>) -> io::Result<String> {
    let mut root = object(before).ok_or_else(not_understood)?;
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(not_understood)?;
    match server {
        Some(server) => {
            servers.insert(NAME.into(), entry(server));
        }
        None => {
            if servers.shift_remove(NAME).is_none() {
                return Ok(before.to_owned());
            }
        }
    }
    let mut text = serde_json::to_string_pretty(&root)?;
    text.push('\n');
    Ok(text)
}

fn toml_block(server: &Server) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let args: Vec<_> = server.args.iter().map(|arg| quoted(arg)).collect();
    format!(
        "[mcp_servers.{NAME}]\ncommand = {}\nargs = [{}]\n",
        quoted(&server.command),
        args.join(", ")
    )
}

/// Edited in place, comments and order kept.
fn toml_with(before: &str, server: Option<&Server>) -> io::Result<String> {
    let mut document: toml_edit::DocumentMut = before.parse().map_err(|_| not_understood())?;
    if let Some(servers) = document.get_mut("mcp_servers") {
        servers
            .as_table_like_mut()
            .ok_or_else(not_understood)?
            .remove(NAME);
    }
    let mut text = document.to_string();
    if let Some(server) = server {
        if !text.is_empty() {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            text.push('\n');
        }
        text.push_str(&toml_block(server));
        // Written another way, the table may not take one more.
        text.parse::<toml_edit::DocumentMut>()
            .map_err(|_| not_understood())?;
    }
    Ok(text)
}

/// Replaces a file in one move, after copying what it was.
fn write(file: &Path, before: &str, after: &str) -> io::Result<()> {
    if file.exists() {
        let mut copy = file.as_os_str().to_owned();
        copy.push(BACKUP);
        fs::copy(file, PathBuf::from(copy))?;
    }
    // The agent may have rewritten it meanwhile: then nothing is changed.
    if read(file)? != before {
        return Err(io::Error::other("the file changed while being written"));
    }
    files::rewrite(file, after.as_bytes())
}
