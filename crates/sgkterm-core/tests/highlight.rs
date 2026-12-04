// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colouring of commands: what each part of a snippet is. Only a display:
//! what is sent is what was written.

use sgkterm_core::highlight::{Token, highlight};

/// The parts of a text that are not plain, with what they are.
fn marked(text: &str) -> Vec<(Token, String)> {
    highlight(text)
        .into_iter()
        .flatten()
        .filter(|span| span.token != Token::Plain)
        .map(|span| (span.token, span.text))
        .collect()
}

fn expect(text: &str, parts: &[(Token, &str)]) {
    let parts: Vec<(Token, String)> = parts
        .iter()
        .map(|&(token, part)| (token, part.to_owned()))
        .collect();
    assert_eq!(marked(text), parts, "{text:?}");
}

#[test]
fn a_command_its_options_and_its_comment_are_told_apart() {
    use Token::{Command, Comment, Option};
    expect(
        "ls -l --color=auto /tmp # what is there",
        &[
            (Command, "ls"),
            (Option, "-l"),
            (Option, "--color=auto"),
            (Comment, "# what is there"),
        ],
    );
    // A `#` inside a word starts nothing, and a `-` alone is no option.
    expect("echo a#b -", &[(Command, "echo")]);
}

#[test]
fn every_command_of_a_line_is_found() {
    use Token::{Command, Option, Variable};
    expect(
        "ps aux | grep -v root && uptime; date || true &",
        &[
            (Command, "ps"),
            (Command, "grep"),
            (Option, "-v"),
            (Command, "uptime"),
            (Command, "date"),
            (Command, "true"),
        ],
    );
    expect(
        "sudo -u www systemctl status",
        &[(Command, "sudo"), (Option, "-u"), (Command, "systemctl")],
    );
    expect("LC_ALL=C sort file > out", &[(Command, "sort")]);
    expect(
        "if test -f x; then cat x; fi",
        &[
            (Command, "if"),
            (Command, "test"),
            (Option, "-f"),
            (Command, "then"),
            (Command, "cat"),
            (Command, "fi"),
        ],
    );
    expect(
        "echo $(hostname -f)",
        &[(Command, "echo"), (Command, "hostname"), (Option, "-f")],
    );
    expect("cd $HOME", &[(Command, "cd"), (Variable, "$HOME")]);
}

#[test]
fn strings_and_the_variables_in_them_are_told_apart() {
    use Token::{Command, Text, Variable};
    expect(
        r#"echo 'no $x # here' "to ${USER}, $1!" $?"#,
        &[
            (Command, "echo"),
            (Text, "'no $x # here'"),
            (Text, "\"to "),
            (Variable, "${USER}"),
            (Text, ", "),
            (Variable, "$1"),
            (Text, "!\""),
            (Variable, "$?"),
        ],
    );
    // An escaped quote does not close, an escaped dollar is no variable.
    expect(
        r#"printf "a \" \$b""#,
        &[(Command, "printf"), (Text, r#""a \" \$b""#)],
    );
    // A lone dollar is a dollar.
    expect("echo $ 5$", &[(Command, "echo")]);
}

#[test]
fn the_variables_of_a_snippet_stand_out_wherever_they_are() {
    use Token::{Command, Text, Variable};
    expect(
        "restart {{unit}} \"on {{host:here}}\"",
        &[
            (Command, "restart"),
            (Variable, "{{unit}}"),
            (Text, "\"on "),
            (Variable, "{{host:here}}"),
            (Text, "\""),
        ],
    );
    expect(
        "{{tool}} -h",
        &[(Variable, "{{tool}}"), (Token::Option, "-h")],
    );
    // Even where the shell would read nothing: it is filled before.
    expect(
        "echo 'on {{host}} now'",
        &[
            (Command, "echo"),
            (Text, "'on "),
            (Variable, "{{host}}"),
            (Text, " now'"),
        ],
    );
    // What names no variable stays as written.
    expect("echo {{ .Name }}", &[(Command, "echo")]);
}

#[test]
fn a_string_or_a_line_goes_on_over_the_next_one() {
    use Token::{Command, Option, Text};
    expect(
        "echo 'one\ntwo' x\nls",
        &[
            (Command, "echo"),
            (Text, "'one"),
            (Text, "two'"),
            (Command, "ls"),
        ],
    );
    expect(
        "tar \\\n  -czf a.tgz dir",
        &[(Command, "tar"), (Option, "-czf")],
    );
}

#[test]
fn colouring_changes_nothing_of_the_text() {
    for text in [
        "",
        "\n\n",
        "ls",
        "echo 'unclosed",
        "echo \"unclosed ${",
        "a$((1+2))b `c` >&2 2>/dev/null",
        "grep -E '^(a|b)$' <<EOF\n$x\nEOF",
        "é 漢字 \"ü $é\" {{ }} {{x",
        "\\",
        "x=\"a b\" y='c' cmd --o=\"$v\" # \"",
    ] {
        let lines: Vec<String> = highlight(text)
            .into_iter()
            .map(|line| line.into_iter().map(|span| span.text).collect())
            .collect();
        assert_eq!(lines, text.split('\n').collect::<Vec<_>>(), "{text:?}");
    }
}
