// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measures an SSH session and its SFTP transfers against the `bastion` of
//! `tests/containers`: the time a typed key takes to come back, the rate of a
//! large output, and of a file fetched and sent back.
//!
//! `tests/containers/up.sh`, then
//! `cargo run --release --package sgkterm-core --example measure_ssh [port]`
//!
//! A port other than the published one reaches the server through whatever
//! listens there, a delaying relay for instance.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use sgkterm_core::{
    ServerAddress,
    session::{Session, SessionEvent},
    ssh::{Hop, KnownHosts, SshRequest, connect},
    terminal::TerminalSize,
    transfers::{Marker, News, Transfers},
};

const LINES: usize = 1_000_000;
const FILE: usize = 128 << 20;

fn next(session: &Session) -> SessionEvent {
    match session
        .events()
        .recv_blocking()
        .expect("the session goes on")
    {
        SessionEvent::Question { question, .. } => panic!("unexpected question: {question:?}"),
        SessionEvent::Closed(end) => panic!("the session ended: {end:?}"),
        event => event,
    }
}

/// Reads the output until it holds `marker`; says how many bytes came.
fn expect(session: &Session, marker: &str) -> usize {
    let (mut kept, mut bytes) = (Vec::new(), 0);
    loop {
        if let SessionEvent::Output(output) = next(session) {
            bytes += output.len();
            kept.extend_from_slice(&output);
            if kept
                .windows(marker.len())
                .any(|part| part == marker.as_bytes())
            {
                return bytes;
            }
            kept.drain(..kept.len().saturating_sub(marker.len()));
        }
    }
}

/// Starts the transfer waiting and follows it to its end.
fn transfer(session: &Session, transfers: &mut Transfers) -> Duration {
    let order = transfers.start().expect("a transfer");
    let mark: Marker = Arc::new(|_| Ok(()));
    let began = Instant::now();
    session.transfer(order, mark);
    loop {
        if let SessionEvent::Transfer {
            news: News::Ended(end),
            ..
        } = next(session)
        {
            end.expect("the file arrives");
            return began.elapsed();
        }
    }
}

fn main() {
    let state = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/containers/.state");
    let port: u16 = std::env::args()
        .nth(1)
        .map_or(18022, |port| port.parse().expect("a port"));
    let scratch = std::env::temp_dir().join(format!("sgkterm-measure-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a folder");
    let address: ServerAddress = format!("127.0.0.1:{port}").parse().expect("an address");
    let mut hop = Hop::new("alice", address);
    hop.identity_files = vec![state.join("id_ed25519")];
    // The relay answers on its own port with the key of the server.
    let known = std::fs::read_to_string(state.join("known_hosts"))
        .expect("tests/containers/up.sh was run")
        .replace(":18022", &format!(":{port}"));
    std::fs::write(scratch.join("known_hosts"), known).expect("a file");
    let request = SshRequest {
        env: Vec::new(),
        route: vec![hop],
        known_hosts: KnownHosts {
            read: vec![scratch.join("known_hosts")],
            write: scratch.join("written"),
        },
        connect_timeout: Duration::from_secs(20),
        keepalive: None,
        vault: None,
        ticket_cache: Some(format!("FILE:{}", scratch.join("no-tickets").display())),
        kept_passwords: Default::default(),
        summary: false,
        script: Vec::new(),
        tmux_session: None,
        signal_commands: false,
        proxy: None,
    };

    let began = Instant::now();
    let session = connect(request, TerminalSize::new(200, 60));
    session.write(b"PS1='$ '; echo ready-$((6*7))\n".to_vec());
    expect(&session, "ready-42");
    println!(
        "connection to shell {:8.1} ms",
        began.elapsed().as_secs_f64() * 1e3
    );

    std::thread::sleep(Duration::from_millis(500));
    while session.events().try_recv().is_ok() {}
    let mut taken: Vec<f64> = (0..200)
        .map(|rank| {
            let began = Instant::now();
            session.write(b"a".to_vec());
            expect(&session, "a");
            let took = began.elapsed().as_secs_f64() * 1e3;
            if rank % 50 == 49 {
                // Empties the line.
                session.write(vec![0x15]);
                std::thread::sleep(Duration::from_millis(200));
                while session.events().try_recv().is_ok() {}
            }
            took
        })
        .collect();
    taken.sort_by(f64::total_cmp);
    println!(
        "a key and its echo: median {:.2} ms, 95th {:.2} ms",
        taken[taken.len() / 2],
        taken[taken.len() * 95 / 100]
    );

    session.write(
        format!(
            "\x15yes 'the quick brown fox jumps over the lazy dog, again and again' | head -n {LINES} > /tmp/big; \
             head -c {FILE} /dev/urandom > /tmp/measured; echo made-$((6*7))\n"
        )
        .into_bytes(),
    );
    expect(&session, "made-42");
    let began = Instant::now();
    session.write(b"cat /tmp/big; echo done-$((6*7))\n".to_vec());
    let bytes = expect(&session, "done-42");
    let seconds = began.elapsed().as_secs_f64();
    println!(
        "output of {} MiB: {:8.1} MiB/s",
        bytes >> 20,
        bytes as f64 / f64::from(1 << 20) / seconds
    );

    let rate = |took: Duration| (FILE >> 20) as f64 / took.as_secs_f64();
    let mut transfers = Transfers::default();
    transfers.fetch(&[b"/tmp/measured".to_vec()], scratch.clone());
    println!(
        "SFTP fetch of {} MiB: {:8.1} MiB/s",
        FILE >> 20,
        rate(transfer(&session, &mut transfers))
    );
    let mut transfers = Transfers::default();
    let sent = scratch.join("sent");
    std::fs::rename(scratch.join("measured"), &sent).expect("the file fetched");
    session.write(b"rm -f /tmp/sent; echo gone-$((6*7))\n".to_vec());
    expect(&session, "gone-42");
    transfers.send(&[sent], b"/tmp");
    println!(
        "SFTP send of {} MiB:  {:8.1} MiB/s",
        FILE >> 20,
        rate(transfer(&session, &mut transfers))
    );

    session.write(b"rm -f /tmp/big /tmp/measured /tmp/sent; exit\n".to_vec());
    while session
        .events()
        .recv_blocking()
        .is_ok_and(|event| !matches!(event, SessionEvent::Closed(_)))
    {}
    let _ = std::fs::remove_dir_all(scratch);
}
