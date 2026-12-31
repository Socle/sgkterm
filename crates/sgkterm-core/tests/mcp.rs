// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What an MCP client is answered.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sgkterm_core::{
    agent::proposals::{Proposals, State, What},
    mcp::{Allowed, Host, MAX_BYTES, Outcome, PaneInfo, Session, answer, poll},
    terminal::{Terminal, TerminalSize},
    theme::Theme,
};

struct Fake {
    allowed: Allowed,
    terminals: Vec<(u32, Terminal)>,
    proposals: Proposals,
    selection: Option<String>,
    covered: bool,
}

impl Host for Fake {
    fn allowed(&mut self, _client: &str) -> Allowed {
        self.allowed
    }

    fn panes(&self) -> Vec<PaneInfo> {
        self.terminals
            .iter()
            .map(|(number, _)| PaneInfo {
                number: *number,
                title: "web".into(),
                server: Some("web1.sgkterm.test".into()),
                tab: 1,
            })
            .collect()
    }

    fn with_terminal(&mut self, pane: u32, act: &mut dyn FnMut(&mut Terminal)) -> bool {
        match self
            .terminals
            .iter_mut()
            .find(|(number, _)| *number == pane)
        {
            Some((_, terminal)) => {
                act(terminal);
                true
            }
            None => false,
        }
    }

    fn selection(&self) -> Option<String> {
        self.selection.clone()
    }

    fn diagnosis(&self) -> Option<String> {
        None
    }

    fn proposals(&mut self) -> &mut Proposals {
        &mut self.proposals
    }

    fn unattended(&mut self, id: u64) -> bool {
        self.proposals
            .get(id)
            .is_some_and(|proposal| proposal.what.leaves())
    }

    fn covers(&self, _panes: &[u32]) -> bool {
        self.covered
    }

    fn file_read(&self, _id: u64) -> Option<String> {
        Some("port=80\npassword=hunter2\n".into())
    }
}

fn host() -> Fake {
    let mut terminal = Terminal::new(TerminalSize::new(60, 10), 100, Theme::dark());
    terminal.advance(
        b"\x1b]133;A\x07$ \x1b]133;B\x07ls /x\r\n\x1b]133;C\x07token=abc\r\nmissing\r\n\x1b]133;D;2\x07\
          \x1b]133;A\x07$ \x1b]133;B\x07",
    );
    Fake {
        allowed: Allowed::Yes,
        terminals: vec![(3, terminal)],
        proposals: Proposals::default(),
        selection: None,
        covered: false,
    }
}

fn request(method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string()
}

fn parsed(reply: &str) -> Value {
    assert!(!reply.contains('\n'), "one message a line");
    serde_json::from_str(reply).expect("JSON")
}

fn reply(outcome: Outcome) -> Value {
    match outcome {
        Outcome::Reply(reply) => parsed(&reply),
        other => panic!("no reply: {other:?}"),
    }
}

fn text(value: &Value) -> (bool, String) {
    let result = &value["result"];
    let text = result["content"][0]["text"].as_str().expect("a text");
    (result["isError"] == true, text.to_owned())
}

fn call(host: &mut Fake, name: &str, arguments: Value) -> (bool, String) {
    let line = request("tools/call", json!({"name": name, "arguments": arguments}));
    let mut session = Session::default();
    text(&reply(answer(&line, &mut session, host, Instant::now())))
}

#[test]
fn a_client_is_greeted_and_told_the_tools() {
    let mut host = host();
    let mut session = Session::default();
    let now = Instant::now();
    let hello = request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "tester"}}),
    );
    let hello = reply(answer(&hello, &mut session, &mut host, now));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(session.client(), "tester");
    let tools = reply(answer(
        &request("tools/list", json!({})),
        &mut session,
        &mut host,
        now,
    ));
    let names: Vec<_> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(
        names,
        [
            "list_terminals",
            "read_terminal",
            "search_terminal",
            "follow_terminal",
            "wait_for_command",
            "read_selection",
            "read_diagnosis",
            "propose_command",
            "propose_plan",
            "propose_group_command",
            "propose_interrupt",
            "request_file",
            "propose_file_change",
            "request_connection",
            "proposal_status",
        ]
    );
}

#[test]
fn commands_are_read_with_their_status_and_masked() {
    let mut host = host();
    let (failed, listed) = call(&mut host, "list_terminals", json!({}));
    assert!(!failed && listed.contains("web1.sgkterm.test") && listed.starts_with('3'));
    let (failed, read) = call(&mut host, "read_terminal", json!({"terminal": 3}));
    assert!(!failed, "{read}");
    assert!(
        read.contains("$ ls /x\ntoken=***\nmissing\n[exit 2]"),
        "{read}"
    );
    let (_, found) = call(
        &mut host,
        "search_terminal",
        json!({"terminal": 3, "words": "MISS"}),
    );
    assert_eq!(found, "missing");
    assert!(call(&mut host, "read_terminal", json!({"terminal": 4})).0);
    assert!(call(&mut host, "run_command", json!({})).0);
}

#[test]
fn nothing_is_given_before_the_user_accepts_the_client() {
    let mut host = host();
    host.allowed = Allowed::Asking;
    let line = request(
        "tools/call",
        json!({"name": "list_terminals", "arguments": {}}),
    );
    let mut session = Session::default();
    let now = Instant::now();
    let Outcome::Wait(wait) = answer(&line, &mut session, &mut host, now) else {
        panic!("it waits");
    };
    assert_eq!(poll(&wait, &mut session, &mut host, now), None);
    host.allowed = Allowed::Yes;
    let given = parsed(&poll(&wait, &mut session, &mut host, now).expect("given"));
    assert!(!text(&given).0);
    host.allowed = Allowed::No;
    assert!(call(&mut host, "list_terminals", json!({})).0);
}

#[test]
fn a_command_waits_for_the_user() {
    let mut host = host();
    let asked = json!({"terminal": 3, "command": "df -h", "reason": "disk"});
    let (failed, said) = call(&mut host, "propose_command", asked.clone());
    assert!(!failed && said.contains("1"), "{said}");
    // The user is in another window: the agent is to say where to answer.
    assert!(said.contains("Tell the user"), "{said}");
    assert!(!call(&mut host, "propose_command", asked).0);
    let (_, former) = call(&mut host, "proposal_status", json!({"id": 1}));
    assert!(former.contains("replaced"), "{former}");
    let hidden = json!({"terminal": 3, "command": "df\nrm x", "reason": "r"});
    host.proposals.settle(2, State::Refused);
    assert!(call(&mut host, "propose_command", hidden).0);
    let (_, status) = call(&mut host, "proposal_status", json!({"id": 2, "seconds": 0}));
    assert!(status.contains("refused"), "{status}");
    let plan = json!({"terminal": 3, "commands": ["ls", "df"], "reason": "r"});
    assert!(!call(&mut host, "propose_plan", plan).0);
    assert!(matches!(
        host.proposals.pending(3).map(|found| &found.what),
        Some(What::Commands { commands, .. }) if commands.len() == 2
    ));
}

#[test]
fn a_file_is_read_and_changed_only_masked_values_kept_out() {
    let mut host = host();
    let asked = json!({"terminal": 3, "path": "/etc/app.conf", "reason": "r"});
    let (failed, _) = call(&mut host, "request_file", asked);
    assert!(!failed);
    host.proposals.settle(1, State::Accepted);
    let (_, content) = call(&mut host, "proposal_status", json!({"id": 1}));
    assert!(content.contains("password=***"), "{content}");
    let masked = json!({"terminal": 3, "path": "/etc/app.conf",
        "content": "port=81\npassword=***\n", "reason": "r"});
    let (failed, why) = call(&mut host, "propose_file_change", masked);
    assert!(failed && why.contains("masked"), "{why}");
}

#[test]
fn an_awaited_pattern_is_answered_when_it_shows() {
    let mut host = host();
    let mut session = Session::default();
    let start = Instant::now();
    let line = request(
        "tools/call",
        json!({"name": "follow_terminal",
            "arguments": {"terminal": 3, "pattern": "boom", "seconds": 30}}),
    );
    let Outcome::Wait(wait) = answer(&line, &mut session, &mut host, start) else {
        panic!("it waits");
    };
    assert_eq!(poll(&wait, &mut session, &mut host, start), None);
    host.with_terminal(3, &mut |terminal| {
        terminal.advance(b"\r\nquiet\r\nboom now\r\n");
    });
    let found = parsed(&poll(&wait, &mut session, &mut host, start).expect("found"));
    assert!(text(&found).1.contains("boom now"));
    // Without it, the time runs out.
    let Outcome::Wait(wait) = answer(&line, &mut session, &mut host, start) else {
        panic!("it waits");
    };
    let late = start + Duration::from_secs(31);
    assert!(poll(&wait, &mut session, &mut host, late).is_some());
}

#[test]
fn what_is_not_a_request_is_not_obeyed_and_floods_are_cut() {
    let mut host = host();
    let mut session = Session::default();
    let now = Instant::now();
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    assert_eq!(answer(&note, &mut session, &mut host, now), Outcome::Silent);
    let error = |outcome| reply(outcome)["error"]["code"].clone();
    assert_eq!(error(answer("{oops", &mut session, &mut host, now)), -32700);
    let huge = "x".repeat(MAX_BYTES + 1);
    assert_eq!(error(answer(&huge, &mut session, &mut host, now)), -32600);
    let ping = request("ping", json!({}));
    let mut refused = 0;
    for _ in 0..100 {
        if reply(answer(&ping, &mut session, &mut host, now))["error"].is_object() {
            refused += 1;
        }
    }
    assert!(refused >= 70);
}

#[test]
fn without_the_application_a_client_is_told_why() {
    let mut session = Session::default();
    let now = Instant::now();
    let tools = sgkterm_core::mcp::offline(&request("tools/list", json!({})), &mut session, now);
    assert!(parsed(&tools.expect("answered"))["result"]["tools"].is_array());
    let call = request("tools/call", json!({"name": "list_terminals"}));
    let answered = sgkterm_core::mcp::offline(&call, &mut session, now).expect("answered");
    let (failed, why) = text(&parsed(&answered));
    assert!(failed && why.contains("SGKterm"), "{why}");
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    assert_eq!(sgkterm_core::mcp::offline(&note, &mut session, now), None);
}

#[test]
fn a_server_that_could_not_be_opened_is_not_said_refused() {
    let mut host = host();
    let asked = json!({"server": "web front", "reason": "look"});
    assert!(!call(&mut host, "request_connection", asked).0);
    host.proposals.settle(1, State::Failed);
    let (_, status) = call(&mut host, "proposal_status", json!({"id": 1}));
    assert!(status.contains("could not open"), "{status}");
    assert!(status.contains("exact name"), "{status}");
}

#[test]
fn several_servers_are_asked_in_one_request() {
    let mut host = host();
    let asked = json!({"servers": ["web front", "db"], "reason": "look"});
    assert!(!call(&mut host, "request_connection", asked).0);
    host.proposals.settle(1, State::Accepted);
    let (_, status) = call(&mut host, "proposal_status", json!({"id": 1}));
    assert!(status.contains("list_terminals"), "{status}");
    let none = json!({"servers": [], "reason": "look"});
    assert!(call(&mut host, "request_connection", none).0);
}

#[test]
fn stopping_what_runs_is_asked_and_waits_for_the_user() {
    let mut host = host();
    let asked = json!({"terminals": [3], "reason": "the follow is over"});
    let (failed, said) = call(&mut host, "propose_interrupt", asked);
    assert!(!failed, "{said}");
    assert!(matches!(
        host.proposals.pending(3).map(|found| &found.what),
        Some(What::Interrupt { panes }) if panes == &[3]
    ));
    let none = json!({"terminals": [], "reason": "r"});
    assert!(call(&mut host, "propose_interrupt", none).0);
}

#[test]
fn an_agent_is_told_that_a_shell_is_not_left_while_something_runs() {
    let leave = json!({"terminal": 3, "command": "exit", "reason": "done"});
    let mut host = host();
    let (failed, said) = call(&mut host, "propose_command", leave.clone());
    assert!(!failed && said.contains("without a click"), "{said}");

    let running = b"sleep 9\r\n\x1b]133;C\x07";
    host.terminals[0].1.advance(running);
    host.proposals = Proposals::default();
    let (failed, said) = call(&mut host, "propose_command", leave.clone());
    assert!(failed && said.contains("running in terminal 3"), "{said}");
    assert_eq!(host.proposals.all().count(), 0, "nothing waits");

    // Where the user lets commands run, what runs is stopped first, as for any.
    host.covered = true;
    let (failed, said) = call(&mut host, "propose_command", leave);
    assert!(!failed, "{said}");
}

#[test]
fn leaving_is_not_announced_where_commands_are_not_followed() {
    let mut host = host();
    host.terminals[0].1 = Terminal::new(TerminalSize::new(60, 10), 100, Theme::dark());
    let leave = json!({"terminal": 3, "command": "exit", "reason": "done"});
    let (failed, said) = call(&mut host, "propose_command", leave);
    assert!(!failed && said.contains("only copy it"), "{said}");
}
