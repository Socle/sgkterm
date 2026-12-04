// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A summary of the machine a session is on: the command that reads it, on a
//! channel of its own, and what its answer says. The answer comes from the
//! server and is not trusted.

use std::time::Duration;

use crate::{
    i18n::{Language, Text},
    ssh::printable,
};

/// What is run on the server: a script of one line that only reads, handed to
/// `sh` whatever the shell of the account is.
pub const COMMAND: &str = concat!(
    "/bin/sh -c '",
    "exec 2>/dev/null; export LC_ALL=C; ",
    "echo sgkterm-summary=1; ",
    "grep \"^PRETTY_NAME=\" /etc/os-release; ",
    "echo \"kernel=$(uname -sr)\"; ",
    "echo \"uptime=$(cat /proc/uptime)\"; ",
    "echo \"load=$(cat /proc/loadavg)\"; ",
    "echo \"cpus=$(getconf _NPROCESSORS_ONLN)\"; ",
    "grep -E \"^(MemTotal|MemAvailable):\" /proc/meminfo; ",
    "echo \"disk=$(df -Pk / | tail -n 1)\"",
    "'"
);

/// No more of an answer is looked at.
pub const LARGEST: usize = 4096;
/// A longer name of a system is cut.
const NAME: usize = 64;
/// No machine has been up for longer, in seconds.
const AGES: u64 = 100 * 366 * 86_400;
/// No volume is larger, in kibibytes: a million tebibytes.
const VAST: u64 = 1 << 50;

/// How much of something is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Used {
    /// In kibibytes.
    pub used: u64,
    /// In kibibytes.
    pub total: u64,
    /// Of the whole.
    pub percent: u8,
}

/// What a machine said of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Its system and version.
    pub system: String,
    /// For how long it has been up.
    pub uptime: Option<Duration>,
    /// Its load over one, five and fifteen minutes, in hundredths.
    pub load: Option<[u32; 3]>,
    /// Its processors.
    pub cpus: Option<u32>,
    /// Its memory.
    pub memory: Option<Used>,
    /// The disk of `/`.
    pub disk: Option<Used>,
}

/// What the line above a terminal says, part by part, of what a server
/// answered: nothing when it gave no summary and none was asked for.
pub fn banner(language: Language, found: Option<&Summary>, asked: bool) -> Option<Vec<String>> {
    match found {
        Some(summary) => Some(language.summary(summary)),
        None => asked.then(|| vec![language.text(Text::NoSummary).to_owned()]),
    }
}

/// A number written `12` or `12.34`, in hundredths.
fn hundredths(text: &str) -> Option<u64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return None;
    }
    let mut after = fraction
        .bytes()
        .chain(*b"00")
        .map(|byte| u64::from(byte - b'0'));
    let fraction = after.next()? * 10 + after.next()?;
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(fraction)
}

fn load(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split_whitespace();
    let mut one = || {
        let value = u32::try_from(hundredths(parts.next()?)?).ok()?;
        (value <= 10_000_000).then_some(value)
    };
    Some([one()?, one()?, one()?])
}

/// The size in kibibytes of a line of `/proc/meminfo`.
fn kibibytes(text: &str) -> Option<u64> {
    let size = text.trim().strip_suffix("kB")?.trim().parse().ok()?;
    (size <= VAST).then_some(size)
}

fn memory(total: u64, available: u64) -> Option<Used> {
    let used = total.checked_sub(available)?;
    let percent = (used * 100 + total / 2).checked_div(total)?;
    Some(Used {
        used,
        total,
        percent: u8::try_from(percent).ok()?,
    })
}

/// The last line of `df -Pk /`, read from its end: the name of a volume may
/// hold spaces.
fn disk(text: &str) -> Option<Used> {
    let mut parts = text.split_whitespace().rev();
    if parts.next()? != "/" {
        return None;
    }
    let percent: u8 = parts.next()?.strip_suffix('%')?.parse().ok()?;
    let _available = parts.next()?;
    let used: u64 = parts.next()?.parse().ok()?;
    let total: u64 = parts.next()?.parse().ok()?;
    (percent <= 100 && used <= total && total <= VAST).then_some(Used {
        used,
        total,
        percent,
    })
}

/// A name fit to be shown.
fn name(text: &str) -> Option<String> {
    let unquoted = text.trim().trim_matches(['"', '\'']);
    let plain: String = printable(unquoted).chars().take(NAME).collect();
    Some(plain.trim().to_owned()).filter(|name| !name.is_empty())
}

/// What the answer of a server says, when it is that of a Linux machine to the
/// command. Only whole lines are read.
pub fn read(answer: &[u8]) -> Option<Summary> {
    let answer = &answer[..answer.len().min(LARGEST)];
    let text = String::from_utf8_lossy(answer);
    let mut lines = text
        .split_inclusive('\n')
        .filter_map(|line| line.strip_suffix('\n'))
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    lines.find(|&line| line == "sgkterm-summary=1")?;
    let (mut pretty, mut kernel) = (None, None);
    let (mut uptime, mut loads, mut cpus) = (None, None, None);
    let (mut total, mut available, mut volume) = (None, None, None);
    for line in lines {
        if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
            pretty = name(value);
        } else if let Some(value) = line.strip_prefix("kernel=") {
            kernel = name(value);
        } else if let Some(value) = line.strip_prefix("uptime=") {
            uptime = value
                .split_whitespace()
                .next()
                .and_then(hundredths)
                .map(|value| value / 100)
                .filter(|&seconds| seconds <= AGES)
                .map(Duration::from_secs);
        } else if let Some(value) = line.strip_prefix("load=") {
            loads = load(value);
        } else if let Some(value) = line.strip_prefix("cpus=") {
            cpus = value
                .parse()
                .ok()
                .filter(|&count| (1..=65_536).contains(&count));
        } else if let Some(value) = line.strip_prefix("MemTotal:") {
            total = kibibytes(value);
        } else if let Some(value) = line.strip_prefix("MemAvailable:") {
            available = kibibytes(value);
        } else if let Some(value) = line.strip_prefix("disk=") {
            volume = disk(value);
        }
    }
    let kernel = kernel.filter(|kernel| kernel.starts_with("Linux "))?;
    Some(Summary {
        system: pretty.unwrap_or(kernel),
        uptime,
        load: loads,
        cpus,
        memory: total
            .zip(available)
            .and_then(|(total, available)| memory(total, available)),
        disk: volume,
    })
}
