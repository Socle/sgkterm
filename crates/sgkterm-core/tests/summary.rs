// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The summary of a machine: the command that reads it, and what its answer says.
//! Every answer here is invented; a server is not trusted.

use std::time::Duration;

use sgkterm_core::{
    i18n::{Language, Text},
    summary::{COMMAND, LARGEST, Summary, Used, banner, read},
};

const ANSWER: &str = "sgkterm-summary=1
PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"
kernel=Linux 6.1.0-18-amd64
uptime=1048210.52 4000000.10
load=0.12 0.08 1.50 2/345 6789
cpus=4
MemTotal:        8000000 kB
MemAvailable:    6000000 kB
disk=/dev/sda1 51474912 20000000 28800000 41% /
";

fn summary() -> Summary {
    Summary {
        system: "Debian GNU/Linux 12 (bookworm)".to_owned(),
        uptime: Some(Duration::from_secs(1_048_210)),
        load: Some([12, 8, 150]),
        cpus: Some(4),
        memory: Some(Used {
            used: 2_000_000,
            total: 8_000_000,
            percent: 25,
        }),
        disk: Some(Used {
            used: 20_000_000,
            total: 51_474_912,
            percent: 41,
        }),
    }
}

#[test]
fn an_answer_of_a_linux_machine_is_read() {
    assert_eq!(read(ANSWER.as_bytes()), Some(summary()));
    // What a shell says before the command ran is passed over.
    let greeted = format!("Welcome!\nlast login: never\n{ANSWER}");
    assert_eq!(read(greeted.as_bytes()), Some(summary()));
    // Lines ending as on a terminal read the same.
    assert_eq!(
        read(ANSWER.replace('\n', "\r\n").as_bytes()),
        Some(summary())
    );
}

#[test]
fn what_a_machine_does_not_say_is_left_out() {
    let bare = "sgkterm-summary=1\nkernel=Linux 5.10.0\n";
    let read = read(bare.as_bytes()).expect("a Linux machine");
    assert_eq!(read.system, "Linux 5.10.0");
    assert_eq!(
        (read.uptime, read.load, read.cpus, read.memory, read.disk),
        (None, None, None, None, None)
    );
}

#[test]
fn another_system_or_another_answer_gives_nothing() {
    for answer in [
        "",
        "kernel=Linux 6.1\n",
        "sgkterm-summary=1\n",
        "sgkterm-summary=1\nkernel=Darwin 25.0.0\n",
        "sgkterm-summary=2\nkernel=Linux 6.1\n",
        "This account is limited to backups.\n",
        // The marker alone on its line.
        "echo sgkterm-summary=1; kernel=Linux 6.1\n",
    ] {
        assert_eq!(read(answer.as_bytes()), None, "{answer:?}");
    }
}

#[test]
fn a_cut_answer_gives_what_its_whole_lines_say() {
    for end in 0..ANSWER.len() {
        // Whatever is cut off, nothing is read in part.
        if let Some(read) = read(&ANSWER.as_bytes()[..end]) {
            let whole = summary();
            assert!(
                read.uptime.is_none_or(|up| Some(up) == whole.uptime),
                "{end}"
            );
            assert!(
                read.load.is_none_or(|load| Some(load) == whole.load),
                "{end}"
            );
            assert!(
                read.memory.is_none_or(|used| Some(used) == whole.memory),
                "{end}"
            );
            assert!(
                read.disk.is_none_or(|used| Some(used) == whole.disk),
                "{end}"
            );
        }
    }
}

#[test]
fn a_hostile_answer_shows_nothing_but_plain_words_and_sound_numbers() {
    let name = format!(
        "PRETTY_NAME=\"\u{1b}[31mred\u{7}\u{202e}{}\"",
        "x".repeat(500)
    );
    let answer = format!(
        "sgkterm-summary=1\n{name}\nkernel=Linux 6.1\nuptime=inf 1\nload=-1 nan 3\ncpus=0\n\
         MemTotal: 10 kB\nMemAvailable: 20 kB\n\
         disk=x 18446744073709551615999 1 1 4000% /\n"
    );
    let read = read(answer.as_bytes()).expect("still a Linux machine");
    assert!(
        read.system
            .chars()
            .all(|c| !c.is_control() && c != '\u{202e}'),
        "{:?}",
        read.system
    );
    assert!(read.system.chars().count() <= 64);
    assert_eq!(
        (read.uptime, read.load, read.cpus, read.memory, read.disk),
        (None, None, None, None, None)
    );
    // What is no text at all, and what never ends.
}

#[test]
fn what_is_no_text_or_never_ends_gives_nothing() {
    assert_eq!(read(&[0xff; 100]), None);
    // Only so much of an answer is looked at.
    let long = format!("{}{ANSWER}", "noise\n".repeat(LARGEST));
    assert_eq!(read(long.as_bytes()), None);
}

#[test]
fn the_command_only_reads_and_stays_on_one_line() {
    assert!(COMMAND.starts_with("/bin/sh -c '"));
    assert!(COMMAND.ends_with('\''));
    // Whatever shell the account has, it only hands the script to `sh`.
    assert_eq!(COMMAND.matches('\'').count(), 2);
    assert!(!COMMAND.contains('\n') && !COMMAND.contains('!') && !COMMAND.contains('\\'));
    // Its only redirection throws the errors away.
    assert_eq!(COMMAND.matches('>').count(), 1);
    assert!(COMMAND.contains("2>/dev/null"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_linux_machine_answers_the_command() {
    let answered = std::process::Command::new("/bin/sh")
        .args(["-c", COMMAND])
        .output()
        .expect("cannot run sh");
    let read = read(&answered.stdout).expect("this machine runs Linux");
    assert!(!read.system.is_empty());
    assert!(read.uptime.is_some() && read.load.is_some() && read.cpus.is_some());
    assert!(read.memory.is_some() && read.disk.is_some(), "{read:?}");
}

#[test]
fn the_summary_is_said_in_a_few_words() {
    let said = Language::English.summary(&summary());
    assert_eq!(
        said,
        [
            "Debian GNU/Linux 12 (bookworm)",
            "up 12 d 3 h",
            "load 0.12 0.08 1.50 (4 CPUs)",
            "memory 25% of 7.6 GB",
            "/ 41% of 49.1 GB",
        ]
    );
    let french = Language::French.summary(&summary());
    assert_eq!(french[1], "allumé depuis 12 j 3 h");
    assert_eq!(french[2], "charge 0,12 0,08 1,50 (4 processeurs)");
    assert_eq!(french[3], "mémoire 25 % de 7,6 Go");
    for (seconds, said) in [
        (30, "up 0 min"),
        (3_660, "up 1 h 1 min"),
        (90_000, "up 1 d 1 h"),
    ] {
        let brief = Summary {
            uptime: Some(Duration::from_secs(seconds)),
            ..summary()
        };
        assert_eq!(Language::English.summary(&brief)[1], said);
    }
    let bare = Summary {
        system: "Linux 6.1".to_owned(),
        uptime: None,
        load: None,
        cpus: None,
        memory: None,
        disk: None,
    };
    assert_eq!(Language::Spanish.summary(&bare), ["Linux 6.1"]);
}

#[test]
fn the_line_above_a_terminal_says_the_summary_and_a_refusal_only_when_asked() {
    for asked in [true, false] {
        let said = banner(Language::English, Some(&summary()), asked);
        assert_eq!(said, Some(Language::English.summary(&summary())));
    }
    // Asked for and not given, it is said; unasked, nothing shows.
    let refused = Language::French.text(Text::NoSummary).to_owned();
    assert_eq!(banner(Language::French, None, true), Some(vec![refused]));
    assert_eq!(banner(Language::French, None, false), None);
}
