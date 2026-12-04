// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reaching a server through a SOCKS 5 or HTTP proxy: the address that names
//! one, and the opening of the tunnel, played against proxies in memory.

use sgkterm_core::ssh::{ProxyError, ProxyKind, ProxySpec, proxy_tunnel};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

fn spec(text: &str) -> ProxySpec {
    text.parse().unwrap()
}

#[test]
fn an_address_names_the_kind_the_account_the_proxy_and_its_port() {
    let proxy = spec("socks5://alice@proxy.example.test:1080");
    assert_eq!(proxy.kind, ProxyKind::Socks5);
    assert_eq!(proxy.user.as_deref(), Some("alice"));
    assert_eq!(
        (proxy.host.as_str(), proxy.port),
        ("proxy.example.test", 1080)
    );
    assert_eq!(proxy.account(), "alice@proxy.example.test:1080");
    assert_eq!(proxy.to_string(), "socks5://alice@proxy.example.test:1080");
    let proxy = spec("http://proxy.example.test");
    assert_eq!(proxy.kind, ProxyKind::Http);
    assert_eq!((proxy.user, proxy.port), (None, 3128));
    assert_eq!(spec("socks5://proxy.example.test").port, 1080);
    let proxy = spec("socks5://[2001:db8::1]:9050");
    assert_eq!((proxy.host.as_str(), proxy.port), ("2001:db8::1", 9050));
    assert_eq!(proxy.to_string(), "socks5://[2001:db8::1]:9050");
}

#[test]
fn an_address_that_cannot_be_used_is_refused_and_never_holds_a_password() {
    for bad in [
        "",
        "proxy.example.test:1080",
        "ftp://proxy.example.test",
        "socks5://",
        "socks5://:1080",
        "socks5://a:secret@proxy.example.test:1080",
        "socks5://proxy.example.test:0",
        "socks5://proxy.example.test:99999",
        "socks5://proxy.example.test/path",
        "socks5://pro xy.example.test",
        "http://alice@@proxy.example.test",
        "http://proxy.example.test\r\n",
    ] {
        assert!(bad.parse::<ProxySpec>().is_err(), "{bad:?}");
    }
    let long = format!("socks5://{}@proxy.example.test", "a".repeat(256));
    assert!(long.parse::<ProxySpec>().is_err());
}

/// The proxy side of a conversation, and the side of the client.
fn pair() -> (DuplexStream, DuplexStream) {
    duplex(4096)
}

async fn read_exact(stream: &mut DuplexStream, count: usize) -> Vec<u8> {
    let mut bytes = vec![0; count];
    stream.read_exact(&mut bytes).await.unwrap();
    bytes
}

#[tokio::test]
async fn socks_without_an_account_asks_for_no_authentication() {
    let (mut client, mut proxy) = pair();
    let server = tokio::spawn(async move {
        assert_eq!(read_exact(&mut proxy, 3).await, [5, 1, 0]);
        proxy.write_all(&[5, 0]).await.unwrap();
        let head = read_exact(&mut proxy, 5).await;
        // Version, connect, reserved, a name, its length.
        assert_eq!(&head[..4], [5, 1, 0, 3]);
        let name = read_exact(&mut proxy, usize::from(head[4])).await;
        assert_eq!(name, b"web.example.test");
        assert_eq!(read_exact(&mut proxy, 2).await, [0, 22]);
        proxy
            .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
        // What follows belongs to the server.
        proxy.write_all(b"SSH-2.0-test").await.unwrap();
    });
    proxy_tunnel(
        &mut client,
        &spec("socks5://proxy.example.test"),
        None,
        "web.example.test",
        22,
    )
    .await
    .unwrap();
    assert_eq!(read_exact(&mut client, 12).await, b"SSH-2.0-test");
    server.await.unwrap();
}

#[tokio::test]
async fn socks_with_an_account_sends_it_by_the_method_made_for_it() {
    let (mut client, mut proxy) = pair();
    let server = tokio::spawn(async move {
        assert_eq!(read_exact(&mut proxy, 4).await, [5, 2, 0, 2]);
        proxy.write_all(&[5, 2]).await.unwrap();
        assert_eq!(read_exact(&mut proxy, 2).await, [1, 5]);
        assert_eq!(read_exact(&mut proxy, 5).await, b"alice");
        assert_eq!(read_exact(&mut proxy, 1).await, [6]);
        assert_eq!(read_exact(&mut proxy, 6).await, b"s3cret");
        proxy.write_all(&[1, 0]).await.unwrap();
        let head = read_exact(&mut proxy, 5).await;
        read_exact(&mut proxy, usize::from(head[4]) + 2).await;
        proxy
            .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
    });
    let proxy = spec("socks5://alice@proxy.example.test");
    proxy_tunnel(&mut client, &proxy, Some("s3cret"), "web.example.test", 22)
        .await
        .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn socks_tells_a_wrong_password_apart_from_a_refusal() {
    let (mut client, mut proxy) = pair();
    tokio::spawn(async move {
        read_exact(&mut proxy, 4).await;
        proxy.write_all(&[5, 2]).await.unwrap();
        let mut sink = [0; 64];
        let _ = proxy.read(&mut sink).await;
        proxy.write_all(&[1, 1]).await.unwrap();
    });
    let proxy = spec("socks5://alice@proxy.example.test");
    let error = proxy_tunnel(&mut client, &proxy, Some("nope"), "web.example.test", 22)
        .await
        .unwrap_err();
    assert!(matches!(error, ProxyError::PasswordRefused), "{error:?}");

    let (mut client, mut proxy) = pair();
    tokio::spawn(async move {
        read_exact(&mut proxy, 3).await;
        proxy.write_all(&[5, 0]).await.unwrap();
        let mut sink = [0; 64];
        let _ = proxy.read(&mut sink).await;
        proxy
            .write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0])
            .await
            .unwrap();
    });
    let error = proxy_tunnel(
        &mut client,
        &spec("socks5://p.example.test"),
        None,
        "w.example.test",
        22,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&error, ProxyError::Refused(why) if why.contains("refused")),
        "{error:?}"
    );
}

#[tokio::test]
async fn socks_that_wants_an_account_the_user_did_not_give_says_so() {
    let (mut client, mut proxy) = pair();
    tokio::spawn(async move {
        read_exact(&mut proxy, 3).await;
        proxy.write_all(&[5, 0xff]).await.unwrap();
    });
    let error = proxy_tunnel(
        &mut client,
        &spec("socks5://p.example.test"),
        None,
        "w.example.test",
        22,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ProxyError::NeedsAccount), "{error:?}");
}

#[tokio::test]
async fn socks_that_answers_something_else_is_not_trusted() {
    let (mut client, mut proxy) = pair();
    tokio::spawn(async move {
        read_exact(&mut proxy, 3).await;
        proxy.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
    });
    let error = proxy_tunnel(
        &mut client,
        &spec("socks5://p.example.test"),
        None,
        "w.example.test",
        22,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ProxyError::Protocol(_)), "{error:?}");
}

#[tokio::test]
async fn a_name_that_is_not_one_is_never_sent() {
    for name in ["", "a b", "a\r\nb", &"x".repeat(256)] {
        let (mut client, _proxy) = pair();
        let error = proxy_tunnel(
            &mut client,
            &spec("socks5://p.example.test"),
            None,
            name,
            22,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(error, ProxyError::BadTarget),
            "{name:?}: {error:?}"
        );
        let (mut client, _proxy) = pair();
        let error = proxy_tunnel(&mut client, &spec("http://p.example.test"), None, name, 22)
            .await
            .unwrap_err();
        assert!(
            matches!(error, ProxyError::BadTarget),
            "{name:?}: {error:?}"
        );
    }
}

async fn read_head(stream: &mut DuplexStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(read_exact(stream, 1).await[0]);
    }
    String::from_utf8(head).unwrap()
}

#[tokio::test]
async fn http_asks_to_connect_and_leaves_what_follows_to_the_server() {
    let (mut client, mut proxy) = pair();
    let server = tokio::spawn(async move {
        let head = read_head(&mut proxy).await;
        assert!(
            head.starts_with("CONNECT web.example.test:22 HTTP/1.1\r\n"),
            "{head}"
        );
        assert!(head.contains("\r\nHost: web.example.test:22\r\n"), "{head}");
        assert!(!head.contains("Proxy-Authorization"), "{head}");
        proxy
            .write_all(b"HTTP/1.1 200 Connection established\r\nVia: x\r\n\r\nSSH-2.0-test")
            .await
            .unwrap();
    });
    proxy_tunnel(
        &mut client,
        &spec("http://p.example.test"),
        None,
        "web.example.test",
        22,
    )
    .await
    .unwrap();
    // Not a byte of the server was taken for the head.
    assert_eq!(read_exact(&mut client, 12).await, b"SSH-2.0-test");
    server.await.unwrap();
}

#[tokio::test]
async fn http_sends_the_account_and_writes_an_address_of_the_sixth_kind_in_brackets() {
    let (mut client, mut proxy) = pair();
    let server = tokio::spawn(async move {
        let head = read_head(&mut proxy).await;
        assert!(
            head.starts_with("CONNECT [2001:db8::1]:22 HTTP/1.1\r\n"),
            "{head}"
        );
        // alice:s3cret
        assert!(
            head.contains("\r\nProxy-Authorization: Basic YWxpY2U6czNjcmV0\r\n"),
            "{head}"
        );
        proxy.write_all(b"HTTP/1.0 200 OK\r\n\r\n").await.unwrap();
    });
    let proxy = spec("http://alice@p.example.test:3128");
    proxy_tunnel(&mut client, &proxy, Some("s3cret"), "2001:db8::1", 22)
        .await
        .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn http_tells_a_refused_password_a_refusal_and_a_nonsense_answer_apart() {
    async fn answer(reply: &'static [u8], password: Option<&'static str>) -> ProxyError {
        let (mut client, mut proxy) = pair();
        tokio::spawn(async move {
            read_head(&mut proxy).await;
            proxy.write_all(reply).await.unwrap();
        });
        let text = if password.is_some() {
            "http://alice@p.example.test"
        } else {
            "http://p.example.test"
        };
        proxy_tunnel(&mut client, &spec(text), password, "w.example.test", 22)
            .await
            .unwrap_err()
    }
    let refused = answer(
        b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n",
        Some("x"),
    )
    .await;
    assert!(
        matches!(refused, ProxyError::PasswordRefused),
        "{refused:?}"
    );
    let needs = answer(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n", None).await;
    assert!(matches!(needs, ProxyError::NeedsAccount), "{needs:?}");
    let forbidden = answer(b"HTTP/1.1 403 Forbidden\r\n\r\n", None).await;
    assert!(
        matches!(&forbidden, ProxyError::Refused(why) if why == "403 Forbidden"),
        "{forbidden:?}"
    );
    let nonsense = answer(b"SSH-2.0-oops\r\n\r\n", None).await;
    assert!(matches!(nonsense, ProxyError::Protocol(_)), "{nonsense:?}");
}

#[tokio::test]
async fn a_head_that_never_ends_is_cut_short() {
    let (mut client, mut proxy) = duplex(64 * 1024);
    tokio::spawn(async move {
        read_head(&mut proxy).await;
        proxy.write_all(b"HTTP/1.1 200 OK\r\n").await.unwrap();
        proxy.write_all(&vec![b'x'; 20_000]).await.unwrap();
    });
    let error = proxy_tunnel(
        &mut client,
        &spec("http://p.example.test"),
        None,
        "w.example.test",
        22,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ProxyError::Protocol(_)), "{error:?}");
}
