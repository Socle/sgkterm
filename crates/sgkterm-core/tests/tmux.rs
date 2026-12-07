// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `tmux` session a server is resumed in, and whether another client is
//! already attached to it.

use sgkterm_core::{
    i18n::{Language, Text},
    tmux::{clients_command, is_attached, resume_line, session_name},
};

#[test]
fn the_session_is_named_after_the_server_with_what_a_shell_takes_unquoted() {
    assert_eq!(session_name("web"), "sgkterm-web");
    assert_eq!(session_name("web.sgkterm.test"), "sgkterm-web-sgkterm-test");
    assert_eq!(session_name("a b'c;d$e"), "sgkterm-a-b-c-d-e");
    assert_eq!(session_name("web_1"), "sgkterm-web_1");
}

#[test]
fn the_line_that_resumes_names_that_session_and_keeps_the_shell_without_tmux() {
    assert_eq!(
        resume_line("web"),
        "command -v tmux >/dev/null 2>&1 && exec tmux new-session -A -s 'sgkterm-web' \
         || echo 'SGKterm: tmux is not installed on this server.'"
    );
    // A name that tries to leave its quotes does not.
    assert!(resume_line("x'; rm -rf ~; '").contains("-s 'sgkterm-x---rm--rf-----'"));
}

#[test]
fn the_clients_are_asked_of_the_session_alone_and_nothing_is_said_when_it_fails() {
    assert_eq!(
        clients_command("web"),
        "command -v tmux >/dev/null 2>&1 && tmux list-clients -t 'sgkterm-web' 2>/dev/null"
    );
    assert!(!clients_command("x'; rm -rf ~; '").contains("rm -rf ~"));
}

#[test]
fn a_client_is_attached_when_tmux_lists_one() {
    assert!(!is_attached(""));
    assert!(!is_attached("\n  \n"));
    assert!(is_attached(
        "/dev/pts/3: sgkterm-web [80x24 xterm] (utf8)\n"
    ));
    assert!(is_attached(
        "/dev/pts/3: sgkterm-web [80x24 xterm] (utf8)\n/dev/pts/4: sgkterm-web [60x20 xterm] (utf8)\n"
    ));
}

#[test]
fn the_warning_is_said_in_every_language_and_says_tmux() {
    for language in [Language::English, Language::French, Language::Spanish] {
        let said = language.text(Text::TmuxShared);
        assert!(said.contains("tmux"), "{said}");
    }
}
