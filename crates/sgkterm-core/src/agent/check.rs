// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a proposed command must be, and what of it destroys.

/// Longest command taken, in bytes.
pub const LONGEST: usize = 4096;

/// Why a text is not taken as a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadCommand {
    /// Nothing but blanks.
    Empty,
    /// Over [`LONGEST`].
    TooLong,
    /// It holds what would not show as it acts: a line break, a control, an
    /// invisible character or one turning the reading around.
    Hidden,
}

/// Whether what the user reads of a command is all there is of it.
pub fn check(command: &str) -> Result<(), BadCommand> {
    if command.trim().is_empty() {
        return Err(BadCommand::Empty);
    }
    if command.len() > LONGEST {
        return Err(BadCommand::TooLong);
    }
    if command.chars().any(hides) {
        return Err(BadCommand::Hidden);
    }
    Ok(())
}

/// Whether a character shows nothing, or something else than what it does.
pub fn hides(character: char) -> bool {
    character.is_control()
        || (character != ' ' && character.is_whitespace())
        || matches!(
            u32::from(character),
            0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x3164 | 0xFEFF | 0xFFA0
                | 0x180B..=0x180F
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x206F
                | 0xE000..=0xF8FF
                | 0xFE00..=0xFE0F
                | 0xFFF0..=0xFFFB
                | 0x1D173..=0x1D17A
                | 0xE0000..=0x10FFFF
        )
}

/// The harm a command may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// Removes files.
    Deletes,
    /// Writes over a disk.
    Disk,
    /// Stops the machine, a service or a process.
    Stops,
    /// Runs what it downloads.
    RunsDownload,
    /// Changes the rights of many files.
    Rights,
    /// Removes data of a database.
    Data,
    /// Changes what the network lets through.
    Network,
}

/// The harm recognised in a command. The list never is complete: no answer is
/// not a promise that it does none.
pub fn risk(command: &str) -> Option<Risk> {
    let lower = command.to_lowercase();
    // Each command of the line: its words, without what only raises rights.
    for part in lower.split(['|', ';', '&']) {
        let mut words = part
            .split_whitespace()
            .skip_while(|word| matches!(*word, "sudo" | "doas" | "nohup" | "env"));
        let Some(first) = words.next() else {
            continue;
        };
        let name = first.rsplit('/').next().unwrap_or(first);
        let rest: Vec<_> = words.collect();
        let has = |word: &str| rest.contains(&word);
        let flag = |letter: char| {
            rest.iter().any(|word| {
                word.starts_with('-') && !word.starts_with("--") && word.contains(letter)
            })
        };
        let found = match name {
            "rm" | "rmdir" | "shred" => Some(Risk::Deletes),
            "find" if has("-delete") => Some(Risk::Deletes),
            "dd" | "fdisk" | "parted" | "wipefs" => Some(Risk::Disk),
            _ if name.starts_with("mkfs") => Some(Risk::Disk),
            "shutdown" | "reboot" | "halt" | "poweroff" | "kill" | "killall" | "pkill" => {
                Some(Risk::Stops)
            }
            "systemctl" | "service"
                if ["stop", "disable", "mask", "restart"]
                    .iter()
                    .any(|word| has(word)) =>
            {
                Some(Risk::Stops)
            }
            "chmod" | "chown" | "chgrp" if flag('r') => Some(Risk::Rights),
            "iptables" | "nft" | "ufw" | "firewall-cmd" => Some(Risk::Network),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    let downloads = lower.contains("curl ") || lower.contains("wget ");
    let into_a_shell = lower.split('|').skip(1).any(|part| {
        matches!(
            part.split_whitespace().find(|word| *word != "sudo"),
            Some("sh" | "bash" | "zsh")
        )
    });
    if downloads && into_a_shell {
        return Some(Risk::RunsDownload);
    }
    if ["> /dev/sd", ">/dev/sd", "> /dev/nvme", ">/dev/nvme"]
        .iter()
        .any(|target| lower.contains(target))
    {
        return Some(Risk::Disk);
    }
    [
        "drop table",
        "drop database",
        "truncate table",
        "delete from",
    ]
    .iter()
    .any(|words| lower.contains(words))
    .then_some(Risk::Data)
}

/// Longest command that may run without a click: one that is read at a glance.
const UNATTENDED: usize = 1200;

/// Whether a command may run without a click where the user said so: none that
/// raises rights, that is recognised as destroying, or that writes a file.
/// The list never is complete.
pub fn unattended(command: &str) -> bool {
    if check(command).is_err() || command.len() > UNATTENDED || risk(command).is_some() {
        return false;
    }
    let lower = command.to_lowercase();
    // Wherever they are written: after `xargs`, between quotes, in `$(…)`.
    let words: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || ";|&()<>$`'\"{}=".contains(c))
        .map(|word| word.trim_start_matches('\\'))
        .map(|word| word.rsplit('/').next().unwrap_or(word))
        .collect();
    // `-i` rewrites files for these alone: `df -i` and `grep -i` only read.
    let rewrites = words
        .iter()
        .any(|word| matches!(*word, "sed" | "perl" | "ruby" | "awk" | "gawk"))
        && words.iter().any(|word| {
            word.starts_with("--in-place")
                || word
                    .strip_prefix('-')
                    .is_some_and(|flags| !flags.starts_with('-') && flags.contains('i'))
        });
    let asked = rewrites
        || words.iter().any(|&word| {
            matches!(
                word,
                "sudo"
                    | "su"
                    | "doas"
                    | "pkexec"
                    | "eval"
                    | "rm"
                    | "rmdir"
                    | "shred"
                    | "dd"
                    | "mv"
                    | "tee"
                    | "truncate"
                    | "crontab"
                    | "userdel"
                    | "groupdel"
                    | "shutdown"
                    | "reboot"
                    | "halt"
                    | "poweroff"
                    | "kill"
                    | "killall"
                    | "pkill"
                    | "-delete"
                    | "base64"
                    | "sh"
                    | "bash"
                    | "zsh"
            ) || word.starts_with("mkfs")
        });
    // A redirection that writes, the streams joined or thrown away aside.
    let written = lower
        .replace(">&1", "")
        .replace(">&2", "")
        .replace(">/dev/null", "")
        .replace("> /dev/null", "");
    !asked && !changes_the_machine(&words, &written) && !written.contains('>')
}

/// Whether an ordinary command changes the machine: what an agent may well
/// propose in good faith, to repair or to tidy up. `written` is the command
/// without the redirections that throw away.
fn changes_the_machine(words: &[&str], written: &str) -> bool {
    let words: Vec<&str> = words.iter().copied().filter(|w| !w.is_empty()).collect();
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(word));
    let flag = |letter: char| {
        words.iter().any(|word| {
            word.strip_prefix('-')
                .is_some_and(|flags| !flags.starts_with('-') && flags.contains(letter))
        })
    };
    let starts = |prefix: &str| words.iter().any(|word| word.starts_with(prefix));
    let packages = has(&["apt", "apt-get", "aptitude", "dnf", "yum", "zypper", "apk"])
        && has(&["remove", "purge", "autoremove", "autopurge", "erase", "del"]);
    let git = has(&["git"])
        && (has(&["clean"])
            || has(&["reset"]) && has(&["--hard"])
            || has(&["push"]) && (flag('f') || starts("--force")));
    // Not `rsplit` at `/`: `/etc/passwd` is a file, `passwd` a program.
    let password = written.split_whitespace().any(|word| word == "passwd");
    has(&["umount", "swapoff", "unlink", "telinit"])
        || words
            .windows(2)
            .any(|pair| pair[0] == "init" && matches!(pair[1], "0" | "6"))
        || packages
        || has(&["pacman"]) && flag('r')
        || has(&["kubectl"]) && has(&["delete", "drain"])
        || has(&["docker", "podman"]) && has(&["prune"])
        || git
        || has(&["rsync"]) && (starts("--delete") || has(&["--remove-source-files"]))
        || has(&["cp"]) && written.contains("/dev/null")
        || has(&["ln"]) && (flag('f') || has(&["--force"]))
        || has(&["sort"]) && (starts("-o") || starts("--output"))
        || has(&["ip"])
            && (has(&["set"]) && has(&["down"])
                || has(&["addr", "address", "route", "link", "a", "r", "l"])
                    && has(&["del", "delete", "flush"]))
        || password
}
