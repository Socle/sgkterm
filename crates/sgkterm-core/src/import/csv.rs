// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The CSV files of SGKterm: a header naming the columns, in any order, then a
//! server on each line.

use std::collections::BTreeMap;

use csv::{ReaderBuilder, StringRecord, Trim};

use super::{Candidate, Found, Ignored, ImportError, MOST, Reason, Refusal};
use crate::inventory::{Jump, NewServer, OrganisationError, ServerSettings};

/// The columns of SGKterm.
const COLUMNS: [&str; 8] = [
    "name",
    "address",
    "port",
    "account",
    "folder",
    "tags",
    "jump_hosts",
    "key_file",
];

/// Words that tell a column may hold secrets.
const SECRET: [&str; 6] = ["pass", "pwd", "secret", "token", "mot de passe", "contrase"];

/// The separator of a header line: spreadsheets of some languages write `;`.
fn separator(content: &str) -> u8 {
    let header = content.lines().next().unwrap_or_default();
    let count = |separator| header.matches(separator).count();
    if count(';') > count(',') { b';' } else { b',' }
}

/// Values separated by `character`, without the empty ones.
fn several(value: &str, character: char) -> impl Iterator<Item = String> {
    value
        .split(character)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
}

pub(super) fn read(content: &[u8]) -> Result<Found, ImportError> {
    let text = std::str::from_utf8(content).map_err(|_| ImportError::NotText)?;
    // Some spreadsheets start their files with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = ReaderBuilder::new()
        .delimiter(separator(text))
        .flexible(true)
        .trim(Trim::All)
        .from_reader(text.as_bytes());
    let malformed = |error: csv::Error| ImportError::Unreadable(error.to_string());
    let header: StringRecord = reader.headers().map_err(malformed)?.clone();

    let mut read = Found::default();
    let mut columns = BTreeMap::new();
    for (rank, column) in header.iter().enumerate() {
        let name = column.to_lowercase();
        if COLUMNS.contains(&name.as_str()) && !columns.contains_key(&name) {
            columns.insert(name, rank);
        } else if SECRET.iter().any(|word| name.contains(word)) {
            read.ignored.push(Ignored::SecretColumn(column.to_owned()));
        } else {
            read.ignored.push(Ignored::Column(column.to_owned()));
        }
    }
    if !columns.contains_key("name") {
        return Err(ImportError::NoNameColumn);
    }

    for (count, record) in reader.records().enumerate() {
        if count >= MOST {
            return Err(ImportError::TooMany);
        }
        let record = record.map_err(malformed)?;
        let line = record
            .position()
            .and_then(|position| usize::try_from(position.line()).ok());
        let value = |column: &str| {
            columns
                .get(column)
                .and_then(|&rank| record.get(rank))
                .unwrap_or_default()
        };
        let name = value("name").to_owned();
        let refusal = |reason| Refusal {
            line,
            name: name.clone(),
            reason,
        };
        if record.len() > header.len() {
            read.refused.push(refusal(Reason::TooManyFields));
            continue;
        }
        if name.is_empty() {
            read.refused.push(refusal(Reason::MissingName));
            continue;
        }
        let some = |column| Some(value(column).to_owned()).filter(|value| !value.is_empty());
        let port = match some("port").map(|port| port.parse::<u16>()) {
            None => None,
            Some(Ok(port)) if port > 0 => Some(port),
            Some(_) => {
                let wrong = Reason::BadValue(OrganisationError::BadPort);
                read.refused.push(refusal(wrong));
                continue;
            }
        };
        let jumps: Vec<Jump> = several(value("jump_hosts"), ',')
            .map(Jump::Written)
            .collect();
        let server = NewServer {
            address: some("address").unwrap_or_else(|| name.clone()),
            tags: several(value("tags"), '|').collect(),
            settings: ServerSettings {
                user: some("account"),
                port,
                jumps: Some(jumps).filter(|jumps| !jumps.is_empty()),
                key_file: some("key_file"),
                ..ServerSettings::default()
            },
            name,
            ..NewServer::default()
        };
        read.candidates.push(Candidate {
            line,
            folders: several(value("folder"), '/').collect(),
            server,
        });
    }
    Ok(read)
}
