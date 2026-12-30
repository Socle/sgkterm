// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Hides the secrets recognised in what an agent reads. A help, never a
//! guarantee: only the usual forms are known.

/// What stands for a secret.
const MASK: &str = "***";
/// Names whose value, after `=` or `:`, is one.
const NAMES: [&str; 8] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
];
/// Beginnings of the keys some services give, long enough to tell.
const PREFIXES: [(&str, usize); 8] = [
    ("ghp_", 30),
    ("gho_", 30),
    ("github_pat_", 30),
    ("sk-", 20),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("AKIA", 20),
    ("eyJ", 40),
];

/// `text` with the secrets recognised in it masked.
pub fn mask(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_key = false;
    for (rank, line) in text.split('\n').enumerate() {
        let begins = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
        if in_key {
            in_key = !(line.contains("-----END") && line.contains("PRIVATE KEY"));
            continue;
        }
        if rank > 0 {
            out.push('\n');
        }
        if begins {
            in_key = true;
            out.push_str("[private key masked]");
            continue;
        }
        out.push_str(&mask_line(line));
    }
    out
}

fn mask_line(line: &str) -> String {
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    // ASCII only changes case, byte for byte.
    let lower = line.to_ascii_lowercase();
    for name in NAMES {
        for (at, _) in lower.match_indices(name) {
            let after = &line[at + name.len()..];
            let trimmed = after.trim_start_matches(['"', '\'']);
            let Some(value) = trimmed.strip_prefix(['=', ':']) else {
                continue;
            };
            let value = value.trim_start_matches([' ', '"', '\'']);
            let length = value
                .find([' ', '"', '\'', '&', ';', ','])
                .unwrap_or(value.len());
            if length > 0 {
                let start = line.len() - value.len();
                hidden.push((start, start + length));
            }
        }
    }
    for (at, _) in lower.match_indices("bearer ") {
        let start = at + "bearer ".len();
        let length = line[start..]
            .find([' ', '"', '\''])
            .unwrap_or(line.len() - start);
        if length > 0 {
            hidden.push((start, start + length));
        }
    }
    // The password of `scheme://user:password@host`.
    for (at, _) in line.match_indices("://") {
        let start = at + 3;
        let end = line[start..]
            .find([' ', '/'])
            .map_or(line.len(), |length| start + length);
        let part = &line[start..end];
        if let Some(sign) = part.rfind('@')
            && let Some(colon) = part[..sign].find(':')
        {
            hidden.push((start + colon + 1, start + sign));
        }
    }
    let of_a_key = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    for (prefix, least) in PREFIXES {
        for (at, _) in line.match_indices(prefix) {
            if line[..at].chars().next_back().is_some_and(of_a_key) {
                continue;
            }
            let length = line[at..].find(|c| !of_a_key(c)).unwrap_or(line.len() - at);
            if length >= least {
                hidden.push((at, at + length));
            }
        }
    }
    hidden.sort_unstable();
    let mut out = String::with_capacity(line.len());
    let mut done = 0;
    for (start, end) in hidden {
        if start < done {
            done = done.max(end);
            continue;
        }
        out.push_str(&line[done..start]);
        out.push_str(MASK);
        done = end;
    }
    out.push_str(&line[done..]);
    out
}
