// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `tmux` session of a server, where a session may resume, and the look at
//! the clients already attached to it.

/// The name of the session of a server: it keeps only what `tmux` and a shell
/// take without a second look.
pub fn session_name(server: &str) -> String {
    let name: String = server
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("sgkterm-{name}")
}

/// The line that joins the `tmux` session of a server, or makes it, replacing
/// the shell. A server without `tmux` says so and keeps its shell.
pub fn resume_line(server: &str) -> String {
    let name = session_name(server);
    format!(
        "command -v tmux >/dev/null 2>&1 && exec tmux new-session -A -s '{name}' \
         || echo 'SGKterm: tmux is not installed on this server.'"
    )
}

/// The command listing the clients attached to a session, run on a channel of
/// its own. It says nothing when the session or `tmux` is not there.
pub fn clients_command(server: &str) -> String {
    let name = session_name(server);
    format!("command -v tmux >/dev/null 2>&1 && tmux list-clients -t '{name}' 2>/dev/null")
}

/// Whether what `tmux list-clients` answered lists a client.
pub fn is_attached(answer: &str) -> bool {
    answer.lines().any(|line| !line.trim().is_empty())
}

/// The command ending the session of a server when no client but the one that
/// runs it is attached, so that what another tab, window or computer is using
/// stays. It is run by `sh`, whatever the shell of the account is; the name
/// needs no quote.
pub fn end_command(server: &str) -> String {
    let name = session_name(server);
    format!(
        "sh -c 'command -v tmux >/dev/null 2>&1 && \
         [ \"$(tmux list-clients -t {name} 2>/dev/null | wc -l)\" -le 1 ] && \
         tmux kill-session -t {name}'"
    )
}
