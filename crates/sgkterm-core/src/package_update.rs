// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Telling that the package manager of a Linux system knows of a newer version.
//! What it answers is read here; asking it, and showing the notification, is the
//! application's.

use std::process::Command;

/// A question to a package manager, in the language its answer is read in: what
/// `apt-cache` writes is translated otherwise.
pub fn query(program: &str, arguments: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(arguments).env("LC_ALL", "C");
    command
}

/// Where the repository of the packages says which version it serves.
const PUBLISHED: &str = "https://packages.sgkterm.com/latest";

/// The question to the repository itself, which the cache of the system may not
/// have asked for long. The program of the system speaks HTTPS: the application
/// carries nothing for it.
pub fn published_query() -> Command {
    query(
        "curl",
        &[
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--max-time",
            "20",
            "--max-filesize",
            "100",
            PUBLISHED,
        ],
    )
}

/// The version in what the repository answered, if it is one and nothing else.
pub fn published_version(answer: &str) -> Option<String> {
    let version = answer.trim();
    numbers(version).map(|_| version.to_owned())
}

/// What a look for a newer version found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// This version is newer than the one running.
    Newer(String),
    /// The repository serves nothing newer.
    UpToDate,
    /// The repository could not be asked, and the system knows of nothing newer.
    Unknown,
}

/// What is to be said, from the version the repository serves and the one the
/// package manager offers, either of which may not be known.
pub fn found(current: &str, published: Option<&str>, cached: Option<&str>) -> Found {
    let newest = [published, cached]
        .into_iter()
        .flatten()
        .filter(|version| is_newer(version, current))
        .max_by_key(|version| numbers(version));
    match (newest, published) {
        (Some(version), _) => Found::Newer(version.to_owned()),
        (None, Some(_)) => Found::UpToDate,
        (None, None) => Found::Unknown,
    }
}

/// The version `apt-cache policy` offers, without its epoch and its revision.
pub fn candidate_from_apt(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let version = line.trim().strip_prefix("Candidate:")?.trim();
        (version != "(none)").then(|| bare(version)).flatten()
    })
}

/// The highest of the versions `dnf repoquery` lists, one per line.
pub fn candidate_from_dnf(output: &str) -> Option<String> {
    output
        .lines()
        .filter_map(|line| bare(line.trim()))
        .filter(|version| numbers(version).is_some())
        .max_by(|one, other| numbers(one).cmp(&numbers(other)))
}

/// Whether `candidate` is a newer version than `current`; false for what cannot
/// be read as a version.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (numbers(candidate), numbers(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

/// Whether `candidate` is to be told of: newer than the one running, and not
/// told already, `told` being the latest version said.
pub fn should_tell(candidate: &str, current: &str, told: Option<&str>) -> bool {
    is_newer(candidate, current) && told.is_none_or(|told| is_newer(candidate, told))
}

/// A version without its epoch (`1:`) and its revision (`-2`).
fn bare(version: &str) -> Option<String> {
    let version = version.split_once(':').map_or(version, |(_, rest)| rest);
    let version = version.split('-').next()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// The numbers of a version such as `0.10.2`.
fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = bare(version)?;
    let mut numbers = Vec::new();
    for part in version.split('.') {
        numbers.push(part.parse().ok()?);
    }
    Some(numbers)
}
