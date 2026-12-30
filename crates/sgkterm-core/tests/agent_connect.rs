// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writing SGKterm in the configuration of an agent, and taking it out, without
//! touching anything else.

use std::fs;

use sgkterm_core::agent::connect::{Agent, Server, State, connect, disconnect, state};

fn server() -> Server {
    Server {
        command: "/opt/sgkterm".into(),
        args: vec!["--mcp".into(), "/tmp/a sock".into()],
    }
}

#[test]
fn a_json_configuration_keeps_all_it_had() {
    let home = tempfile::tempdir().expect("a home");
    let path = Agent::ClaudeCode.file(home.path());
    let before = r#"{"zeta": 1, "mcpServers": {"other": {"command": "x"}}, "alpha": {"n": 12.5}}"#;
    fs::write(&path, before).expect("written");
    assert_eq!(
        state(Agent::ClaudeCode, home.path(), &server()),
        State::Absent
    );
    connect(Agent::ClaudeCode, home.path(), &server()).expect("connected");
    assert_eq!(
        state(Agent::ClaudeCode, home.path(), &server()),
        State::Connected
    );
    let after = fs::read_to_string(&path).expect("read");
    let zeta = after.find("zeta").expect("kept");
    assert!(
        zeta < after.find("alpha").expect("kept"),
        "the order is kept"
    );
    assert!(after.contains("\"other\""));
    assert_eq!(
        fs::read_to_string(home.path().join(".claude.json.sgkterm-backup")).expect("copy"),
        before
    );
    let moved = Server {
        command: "/elsewhere".into(),
        args: Vec::new(),
    };
    assert_eq!(
        state(Agent::ClaudeCode, home.path(), &moved),
        State::Outdated
    );
    disconnect(Agent::ClaudeCode, home.path()).expect("removed");
    let removed = fs::read_to_string(&path).expect("read");
    assert!(!removed.contains("sgkterm") && removed.contains("\"other\""));
}

#[test]
fn a_toml_configuration_keeps_all_it_had() {
    let home = tempfile::tempdir().expect("a home");
    let path = Agent::Codex.file(home.path());
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let before = "# mine\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = \"y\"\n";
    fs::write(&path, before).expect("written");
    connect(Agent::Codex, home.path(), &server()).expect("connected");
    connect(Agent::Codex, home.path(), &server()).expect("again, once");
    let after = fs::read_to_string(&path).expect("read");
    assert!(after.starts_with(before));
    assert_eq!(after.matches("[mcp_servers.sgkterm]").count(), 1);
    assert_eq!(
        state(Agent::Codex, home.path(), &server()),
        State::Connected
    );
    disconnect(Agent::Codex, home.path()).expect("removed");
    assert_eq!(
        fs::read_to_string(&path).expect("read").trim_end(),
        before.trim_end()
    );
}

#[test]
fn an_agent_not_installed_or_a_file_not_understood_is_left_alone() {
    let home = tempfile::tempdir().expect("a home");
    assert_eq!(
        state(Agent::Cursor, home.path(), &server()),
        State::NotFound
    );
    assert!(connect(Agent::Cursor, home.path(), &server()).is_err());
    let path = Agent::Cursor.file(home.path());
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    // Its folder is there, its file not yet.
    assert_eq!(state(Agent::Cursor, home.path(), &server()), State::Absent);
    fs::write(&path, "{ // comment\n").expect("written");
    assert_eq!(
        state(Agent::Cursor, home.path(), &server()),
        State::Unreadable
    );
    assert!(connect(Agent::Cursor, home.path(), &server()).is_err());
    assert_eq!(fs::read_to_string(&path).expect("read"), "{ // comment\n");
}
