// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an MCP client is answered about the panes shared with it.

use serde_json::{Value, json};
use sgkterm_core::{
    mcp::{MAX_BYTES, MAX_LINES, Panes, answer},
    terminal::{Terminal, TerminalSize},
    theme::Theme,
};

struct Two;

impl Panes for Two {
    fn shared(&self) -> Vec<(u32, String)> {
        vec![(3, "web1.sgkterm.test".into())]
    }

    fn read(&self, pane: u32, lines: usize) -> Option<String> {
        assert!(lines <= MAX_LINES);
        (pane == 3).then(|| format!("{lines} lines"))
    }
}

fn ask(method: &str, params: Value) -> Value {
    let request = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let reply = answer(&request.to_string(), &Two).expect("a reply");
    assert!(!reply.contains('\n'), "one message a line");
    serde_json::from_str(&reply).expect("JSON")
}

fn call(name: &str, arguments: Value) -> (bool, String) {
    let reply = ask("tools/call", json!({"name": name, "arguments": arguments}));
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().expect("a text");
    (result["isError"] == true, text.to_owned())
}

#[test]
fn a_client_is_greeted_and_told_the_two_tools() {
    let hello = ask("initialize", json!({"protocolVersion": "2025-06-18"}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["serverInfo"]["name"], "sgkterm");
    let tools = ask("tools/list", json!({}));
    let names: Vec<_> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(names, ["list_terminals", "read_terminal"]);
    assert_eq!(ask("ping", json!({}))["result"], json!({}));
}

#[test]
fn only_shared_panes_are_read_within_bounds() {
    let (failed, listed) = call("list_terminals", json!({}));
    assert!(!failed && listed.contains("web1.sgkterm.test") && listed.contains('3'));
    assert_eq!(
        call("read_terminal", json!({"terminal": 3})),
        (false, "200 lines".into())
    );
    let many = json!({"terminal": 3, "lines": 1_000_000});
    assert_eq!(
        call("read_terminal", many),
        (false, format!("{MAX_LINES} lines"))
    );
    assert!(call("read_terminal", json!({"terminal": 4})).0);
    assert!(call("read_terminal", json!({})).0);
    assert!(call("run_command", json!({})).0);
}

#[test]
fn what_is_not_a_request_is_not_obeyed() {
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(answer(&note.to_string(), &Two), None);
    let garbled = answer("{oops", &Two).expect("a reply");
    assert!(garbled.contains("-32700"));
    assert_eq!(ask("resources/list", json!({}))["error"]["code"], -32601);
    let huge = "x".repeat(MAX_BYTES + 1);
    assert!(answer(&huge, &Two).expect("a reply").contains("-32600"));
}

#[test]
fn the_last_lines_of_a_terminal_are_given_history_included() {
    let mut terminal = Terminal::new(TerminalSize::new(20, 3), 100, Theme::dark());
    for number in 1..=10 {
        terminal.advance(format!("line {number}\r\n").as_bytes());
    }
    assert_eq!(terminal.last_lines(4), "line 7\nline 8\nline 9\nline 10");
    assert!(terminal.last_lines(500).starts_with("line 1\n"));
}

#[test]
fn what_the_shell_signals_is_not_read_with_the_lines() {
    let mut terminal = Terminal::new(TerminalSize::new(40, 6), 100, Theme::dark());
    // A prompt, a command whose text the shell also says, and its output.
    terminal.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n");
    terminal.advance(b"\x1b]133;C;cmdline_url=told%20apart\x07out\r\n\x1b]133;D;0\x07");
    terminal.advance(b"\x1b]133;A\x07$ ");
    assert_eq!(terminal.last_lines(10), "$ ls\nout\n$");
}

#[test]
fn what_is_shown_hidden_is_not_read_either() {
    let mut terminal = Terminal::new(TerminalSize::new(10, 4), 100, Theme::dark());
    terminal.advance(b"seen \x1b[8msecret\x1b[28m end\r\n");
    // Wrapped lines are one, the hidden cells blank.
    assert_eq!(terminal.last_lines(10), "seen        end");
}
