// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One command run on several servers, the results gathered.

use sgkterm_core::{
    group_run::{GroupRun, LARGEST_OUTPUT, MOST_AT_ONCE, Member, Refusal, Status},
    i18n::Language,
};

fn member(name: &str, sensitive: bool) -> Member {
    Member {
        name: name.to_owned(),
        sensitive,
    }
}

fn run(names: &[&str]) -> GroupRun {
    let members = names.iter().map(|name| member(name, false)).collect();
    GroupRun::new("uptime", members).unwrap()
}

#[test]
fn a_command_is_one_line_of_text_and_there_must_be_servers() {
    let one = || vec![member("a", false)];
    assert_eq!(GroupRun::new("", one()).unwrap_err(), Refusal::NoCommand);
    assert_eq!(GroupRun::new("  ", one()).unwrap_err(), Refusal::NoCommand);
    for bad in ["ls\nrm x", "ls\r", "a\u{1b}[2J", "a\u{0}b"] {
        assert_eq!(
            GroupRun::new(bad, one()).unwrap_err(),
            Refusal::BadCommand,
            "{bad:?}"
        );
    }
    assert_eq!(
        GroupRun::new("ls", Vec::new()).unwrap_err(),
        Refusal::NoServer
    );
    let many = (0..=MOST_AT_ONCE)
        .map(|rank| member(&rank.to_string(), false))
        .collect();
    assert_eq!(GroupRun::new("ls", many).unwrap_err(), Refusal::TooMany);
    assert!(GroupRun::new("ls -l /srv", one()).is_ok());
}

#[test]
fn only_a_few_servers_run_at_once_and_the_others_follow() {
    let mut run = run(&["a", "b", "c", "d", "e", "f"]);
    let first = run.to_start();
    assert_eq!(first, [0, 1, 2, 3]);
    // Nothing more while those run.
    assert!(run.to_start().is_empty());
    run.ended(1, Ok(Some(0)));
    assert_eq!(run.to_start(), [4]);
    run.ended(0, Ok(Some(0)));
    assert_eq!(run.to_start(), [5]);
    assert!(!run.finished());
    for rank in [2, 3, 4, 5] {
        run.ended(rank, Ok(Some(0)));
    }
    assert!(run.finished());
    assert!(run.to_start().is_empty());
}

#[test]
fn a_sensitive_server_waits_for_a_confirmation_that_names_it() {
    let members = vec![member("a", false), member("prod", true), member("db", true)];
    let mut run = GroupRun::new("reboot", members).unwrap();
    assert_eq!(run.to_confirm(), ["prod", "db"]);
    // Nothing starts before.
    assert!(run.to_start().is_empty());
    run.confirm();
    assert!(run.to_confirm().is_empty());
    assert_eq!(run.to_start(), [0, 1, 2]);
}

#[test]
fn nothing_to_confirm_starts_at_once() {
    let mut run = run(&["a"]);
    assert!(run.to_confirm().is_empty());
    assert_eq!(run.to_start(), [0]);
}

#[test]
fn the_output_is_kept_up_to_a_limit_and_says_it_was_cut() {
    let mut run = run(&["a"]);
    run.to_start();
    run.output(0, b"hello\n");
    run.output(0, &vec![b'x'; LARGEST_OUTPUT]);
    run.ended(0, Ok(Some(0)));
    let rows = run.rows(Language::English);
    assert!(rows[0].output.starts_with("hello\n"));
    assert!(
        rows[0].output.len() <= LARGEST_OUTPUT + 200,
        "{}",
        rows[0].output.len()
    );
    assert!(rows[0].cut);
}

#[test]
fn what_a_server_writes_cannot_speak_to_the_terminal_or_the_reader() {
    let mut run = run(&["a"]);
    run.to_start();
    run.output(
        0,
        b"ok\x1b[2J\x1b]0;title\x07 \xe2\x80\xae evil\r\nline\ttab\n",
    );
    run.ended(0, Ok(Some(0)));
    let output = &run.rows(Language::English)[0].output;
    assert!(!output.contains('\u{1b}'), "{output:?}");
    assert!(!output.contains('\u{7}'), "{output:?}");
    assert!(!output.contains('\r'), "{output:?}");
    assert!(!output.contains('\u{202e}'), "{output:?}");
    assert!(output.contains("line\ttab\n"), "{output:?}");
}

#[test]
fn a_split_character_is_kept_whole_across_chunks() {
    let mut run = run(&["a"]);
    run.to_start();
    let word = "é".as_bytes();
    run.output(0, &word[..1]);
    run.output(0, &word[1..]);
    run.ended(0, Ok(Some(0)));
    assert_eq!(run.rows(Language::English)[0].output, "é");
}

#[test]
fn each_row_says_how_its_server_ended() {
    let mut run = run(&["ok", "bad", "lost", "signal"]);
    run.to_start();
    run.ended(0, Ok(Some(0)));
    run.ended(1, Ok(Some(2)));
    run.ended(2, Err("connection lost".to_owned()));
    run.ended(3, Ok(None));
    let rows = run.rows(Language::English);
    assert_eq!(rows[0].status, Status::Done { code: Some(0) });
    assert!(!rows[0].problem);
    assert_eq!(rows[1].status, Status::Done { code: Some(2) });
    assert!(rows[1].problem);
    assert!(rows[2].problem && rows[2].said.contains("connection lost"));
    assert!(rows[3].problem);
    assert_eq!(rows[0].name, "ok");
}

#[test]
fn stopping_leaves_the_waiting_ones_unstarted_and_names_the_running_ones() {
    let mut run = run(&["a", "b", "c", "d", "e"]);
    run.to_start();
    let running = run.stop();
    assert_eq!(running, [0, 1, 2, 3]);
    // The one waiting never starts.
    assert!(run.to_start().is_empty());
    let rows = run.rows(Language::English);
    assert_eq!(rows[4].status, Status::Stopped);
    // The running ones end as the session says.
    for rank in 0..4 {
        run.ended(rank, Err("stopped".to_owned()));
    }
    assert!(run.finished());
}

#[test]
fn the_results_are_gathered_in_one_text() {
    let mut run = run(&["web", "db"]);
    run.to_start();
    run.output(0, b"up 3 days\n");
    run.ended(0, Ok(Some(0)));
    run.ended(1, Err("refused".to_owned()));
    let report = run.report(Language::English);
    assert!(report.contains("uptime"), "{report}");
    let web = report.find("web").unwrap();
    let db = report.find("db").unwrap();
    assert!(web < db);
    assert!(report.contains("up 3 days"), "{report}");
    assert!(report.contains("refused"), "{report}");
}

#[test]
fn a_question_of_a_server_is_no_answer_so_the_server_is_not_run() {
    let mut run = run(&["a"]);
    run.to_start();
    run.asked(0, "The authenticity of host a is not known".to_owned());
    run.ended(0, Err("closed".to_owned()));
    let row = &run.rows(Language::English)[0];
    assert!(row.problem);
    assert!(row.said.contains("not known"), "{}", row.said);
}

#[test]
fn only_french_puts_a_space_before_the_colon_of_a_failure() {
    let failed = Status::Failed("why".into());
    let said = |language: Language| language.group_status(&failed, None);
    assert_eq!(said(Language::English), "could not run: why");
    assert_eq!(said(Language::French), "n’a pas pu l’exécuter\u{a0}: why");
    assert_eq!(said(Language::Spanish), "no pudo ejecutarlo: why");
}
