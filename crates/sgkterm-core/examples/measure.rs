// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measures what costs time in the core: reading the output of a program,
//! building the screen to draw, searching a long history, and filtering long
//! lists. No threshold: figures to compare before and after a change.
//!
//! `cargo run --release --package sgkterm-core --example measure`

use std::{
    hint::black_box,
    path::PathBuf,
    time::{Instant, SystemTime},
};

use sgkterm_core::{
    browser::{Browser, BrowserState},
    discovery::{Access, DirectoryKind, DiscoveredServer, Discovery},
    i18n::Language,
    inventory::{Catalog, FolderId, Inventory, NewServer, Organisation},
    ssh::{Defaults, Delegation, SshConfig},
    terminal::{Step, Terminal, TerminalSize},
    theme::Theme,
};

/// Bytes given to the terminal at once, as a session reads them.
const CHUNK: usize = 16 * 1024;
const COLUMNS: u16 = 200;
const ROWS: u16 = 60;

/// At least `size` bytes made of the line `line` writes for each number.
fn output(size: usize, line: impl Fn(usize) -> String) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size + 512);
    let mut number = 0;
    while bytes.len() < size {
        bytes.extend_from_slice(line(number).as_bytes());
        number += 1;
    }
    bytes
}

fn terminal(history: usize) -> Terminal {
    let size = TerminalSize::new(COLUMNS, ROWS);
    Terminal::new(size, history, Theme::dark())
}

/// The median of what `work` takes, in seconds.
fn median(times: usize, mut work: impl FnMut()) -> f64 {
    let mut taken: Vec<f64> = (0..times)
        .map(|_| {
            let began = Instant::now();
            work();
            began.elapsed().as_secs_f64()
        })
        .collect();
    taken.sort_by(f64::total_cmp);
    taken[taken.len() / 2]
}

fn main() {
    let plain = output(16 << 20, |n| {
        format!("{n:08} the quick brown fox jumps over the lazy dog, again and again\r\n")
    });
    let coloured = output(16 << 20, |n| {
        format!(
            "\x1b[32m{n:08}\x1b[0m \x1b[1;34mdrwxr-xr-x\x1b[0m alice staff \x1b[33m4096\x1b[0m name-{n}\r\n"
        )
    });
    let unicode = output(8 << 20, |n| {
        format!("{n:08} été — 漢字かな交じり文 ✓ é\r\n")
    });

    println!("reading output, {COLUMNS}x{ROWS}, history 3000 lines");
    for (name, bytes) in [
        ("plain", &plain),
        ("coloured", &coloured),
        ("wide", &unicode),
    ] {
        let seconds = median(5, || {
            let mut terminal = terminal(3000);
            for chunk in bytes.chunks(CHUNK) {
                black_box(terminal.advance(chunk));
            }
        });
        let rate = bytes.len() as f64 / f64::from(1 << 20) / seconds;
        println!("  advance {name:<10} {rate:8.0} MiB/s");
    }

    println!("building the screen");
    for (name, bytes) in [("plain", &plain), ("coloured", &coloured)] {
        let mut terminal = terminal(3000);
        terminal.advance(&bytes[..1 << 20]);
        let seconds = median(2000, || {
            black_box(terminal.screen());
        });
        println!("  screen {name:<11} {:8.0} µs", seconds * 1e6);
        let seconds = median(2000, || {
            black_box((
                terminal.background(),
                terminal.cursor(),
                terminal.cursor_line(),
            ));
        });
        println!(
            "  cursor line {name:<6} {:8.1} µs, with the background",
            seconds * 1e6
        );
        terminal.search("alice", Step::Stay);
        let seconds = median(500, || {
            black_box(terminal.screen());
        });
        println!(
            "  screen {name:<11} {:8.0} µs while searching",
            seconds * 1e6
        );
    }

    lists(5000);

    println!("searching a history of 100000 lines");
    let mut long = terminal(100_000);
    for chunk in plain.chunks(CHUNK) {
        long.advance(chunk);
    }
    let seconds = median(10, || {
        black_box(long.search("fox", Step::Older));
    });
    println!("  search {:8.1} ms", seconds * 1e3);
}

/// An inventory of `count` discovered servers and as many written by hand.
fn lists(count: usize) {
    let discovery = Discovery {
        servers: (0..count)
            .map(|n| DiscoveredServer {
                name: format!("web-{n:05}.sgkterm.test"),
                keys: Vec::new(),
                groups: vec!["web".to_owned()],
                access: Access::Verified,
            })
            .collect(),
        rules_read: true,
        gaps: Vec::new(),
        kind: DirectoryKind::FreeIpa,
    };
    let now = SystemTime::now();
    let mut inventory = Inventory::default();
    inventory.apply("SGKTERM.TEST", &discovery, now);
    let mut organisation = Organisation::default();
    let folder = organisation
        .add_folder(FolderId::default(), "databases")
        .expect("a folder");
    for n in 0..count {
        organisation
            .add_server(NewServer {
                name: format!("db-{n:05}"),
                address: format!("db-{n:05}.sgkterm.test"),
                folder,
                ..NewServer::default()
            })
            .expect("a server of a new name");
    }
    println!("lists of {} servers", 2 * count);
    let seconds = median(10, || {
        black_box(Catalog::new(&inventory, &organisation));
    });
    println!("  catalog           {:8.1} ms", seconds * 1e3);
    let home = PathBuf::from("/nonexistent");
    let defaults = Defaults {
        user: "alice".to_owned(),
        config: SshConfig::load(&home.join("config"), &home).expect("no configuration"),
        home,
        agent: None,
        delegation: Delegation::Never,
        directory: inventory.keys(),
        directory_user: None,
        catalog: Catalog::new(&inventory, &organisation),
    };
    let state = BrowserState {
        inventory: &inventory,
        organisation: &organisation,
        defaults: &defaults,
        running: false,
        error: None,
        ticket: true,
    };
    let seconds = median(10, || {
        black_box(Browser::new(Language::English, &state, now));
    });
    println!("  inventory screen  {:8.1} ms", seconds * 1e3);
    let mut browser = Browser::new(Language::English, &state, now);
    if let Some(search) = browser.search_mut() {
        search.insert("db-04");
    }
    let seconds = median(20, || browser.searched());
    println!("  a letter searched {:8.1} ms", seconds * 1e3);
}
