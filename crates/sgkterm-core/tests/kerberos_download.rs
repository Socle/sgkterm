// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The authority of a `FreeIPA` realm fetched over plain HTTP, on a click, from
//! a server that may answer anything.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

use sgkterm_core::kerberos_config::{Problem, download_from};

const PEM: &str = "-----BEGIN CERTIFICATE-----\nMAUwAwIBAQ==\n-----END CERTIFICATE-----\n";

/// A server answering `answer` to one request, which it gives back.
fn serving(answer: Vec<u8>) -> (u16, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let read = stream.read(&mut request).unwrap();
        let _ = stream.write_all(&answer);
        String::from_utf8_lossy(&request[..read]).into_owned()
    });
    (port, asked)
}

fn ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn fetch(answer: Vec<u8>) -> Result<Vec<u8>, Problem> {
    let (port, asked) = serving(answer);
    let fetched = download_from("127.0.0.1", port, Duration::from_secs(5));
    asked.join().unwrap();
    fetched
}

#[test]
fn asks_the_address_of_free_ipa_and_gives_the_certificates() {
    let (port, asked) = serving(ok(PEM));
    let fetched = download_from("127.0.0.1", port, Duration::from_secs(5)).unwrap();
    assert_eq!(fetched, PEM.as_bytes());
    let asked = asked.join().unwrap();
    assert!(
        asked.starts_with("GET /ipa/config/ca.crt HTTP/1.0\r\n"),
        "{asked}"
    );
    assert!(asked.contains("Host: 127.0.0.1\r\n"), "{asked}");
}

#[test]
fn follows_nothing_and_takes_nothing_but_certificates() {
    for answer in [
        b"HTTP/1.1 302 Found\r\nLocation: http://elsewhere.test/\r\n\r\n".to_vec(),
        b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec(),
        b"nonsense".to_vec(),
        Vec::new(),
        // Cut short.
        b"HTTP/1.1 200 OK\r\nContent-Length: 4000\r\n\r\n-----BEGIN".to_vec(),
    ] {
        assert!(matches!(fetch(answer), Err(Problem::Server(_))));
    }
    assert_eq!(fetch(ok("<html></html>")), Err(Problem::NotACertificate));
    assert_eq!(fetch(ok(&"x".repeat(3_000_000))), Err(Problem::TooLarge));
}

#[test]
fn gives_up_on_a_server_that_does_not_finish() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let slow = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // One byte at a time, each within any read timeout.
        for byte in b"HTTP/1.1 200 OK\r\n".iter().cycle().take(100) {
            if stream.write_all(&[*byte]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    let started = Instant::now();
    let fetched = download_from("127.0.0.1", port, Duration::from_millis(500));
    assert!(matches!(fetched, Err(Problem::Server(_))), "{fetched:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    slow.join().unwrap();
}

#[test]
fn a_name_that_would_add_to_the_request_is_refused() {
    for name in ["", "a b", "a\r\nX: y", "a/b", "a@b", "http://a"] {
        assert_eq!(
            download_from(name, 80, Duration::from_secs(1)),
            Err(Problem::ServerName),
            "{name:?}"
        );
    }
}
