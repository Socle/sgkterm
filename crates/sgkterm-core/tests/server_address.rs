// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a server address is read from text and written back.

use std::net::Ipv6Addr;

use sgkterm_core::{AddressError, ServerAddress};

fn parse(input: &str) -> Result<ServerAddress, AddressError> {
    input.parse()
}

fn assert_parses(input: &str, host: &str, port: u16) {
    let address = parse(input).unwrap_or_else(|error| panic!("{input:?}: {error}"));
    assert_eq!((address.host(), address.port()), (host, port), "{input:?}");
}

#[test]
fn a_name_alone_uses_the_ssh_port() {
    assert_parses("server.example.com", "server.example.com", 22);
}

#[test]
fn a_port_can_follow_a_name_or_an_ipv4_address() {
    assert_parses("server.example.com:2222", "server.example.com", 2222);
    assert_parses("192.0.2.1:65535", "192.0.2.1", 65535);
}

#[test]
fn a_bare_ipv6_address_uses_the_ssh_port() {
    assert_parses("2001:db8::1", "2001:db8::1", 22);
}

#[test]
fn brackets_separate_an_ipv6_address_from_its_port() {
    assert_parses("[2001:db8::1]:2222", "2001:db8::1", 2222);
    assert_parses("[2001:db8::1]", "2001:db8::1", 22);
}

#[test]
fn surrounding_blanks_are_ignored() {
    assert_parses("  server.example.com:22\n", "server.example.com", 22);
}

#[test]
fn an_empty_address_is_rejected() {
    assert_eq!(parse(""), Err(AddressError::Empty));
    assert_eq!(parse("   "), Err(AddressError::Empty));
}

#[test]
fn a_port_without_a_host_is_rejected() {
    assert_eq!(parse(":22"), Err(AddressError::InvalidHost));
}

#[test]
fn a_host_holding_blanks_a_user_or_a_path_is_rejected() {
    for input in [
        "a b",
        "user@server",
        "server/path",
        "serv\u{0}er",
        "-option",
    ] {
        assert_eq!(parse(input), Err(AddressError::InvalidHost), "{input:?}");
    }
}

#[test]
fn only_ipv6_addresses_may_hold_several_colons() {
    assert_eq!(parse("server:22:23"), Err(AddressError::InvalidHost));
}

#[test]
fn brackets_only_hold_an_ipv6_address() {
    for input in ["[server]:22", "[192.0.2.1]", "[2001:db8::1", "[]:22"] {
        assert_eq!(parse(input), Err(AddressError::InvalidHost), "{input:?}");
    }
}

#[test]
fn a_port_outside_1_to_65535_is_rejected() {
    for input in [
        "server:",
        "server:0",
        "server:65536",
        "server:ssh",
        "server:+22",
        "[2001:db8::1]22",
        "[2001:db8::1]:",
    ] {
        assert_eq!(parse(input), Err(AddressError::InvalidPort), "{input:?}");
    }
}

#[test]
fn display_omits_the_ssh_port() {
    assert_eq!(parse("server:22").unwrap().to_string(), "server");
    assert_eq!(
        parse("[2001:db8::1]:22").unwrap().to_string(),
        "2001:db8::1"
    );
}

#[test]
fn display_gives_back_an_address_that_parses_to_itself() {
    for input in ["server:2222", "[2001:db8::1]:2222", "server", "::1"] {
        let address = parse(input).unwrap();
        assert_eq!(address.to_string(), input);
        assert_eq!(parse(&address.to_string()), Ok(address));
    }
}

#[test]
fn an_ipv6_address_is_kept_in_its_canonical_form() {
    let long = "2001:0db8:0000:0000:0000:0000:0000:0001";
    let canonical = Ipv6Addr::from_bits(0x2001_0db8_0000_0000_0000_0000_0000_0001);
    assert_eq!(parse(long).unwrap().host(), canonical.to_string());
}

#[test]
fn errors_explain_themselves() {
    let messages = [
        AddressError::Empty,
        AddressError::InvalidHost,
        AddressError::InvalidPort,
    ]
    .map(|error| (&error as &dyn std::error::Error).to_string());

    assert_eq!(
        messages,
        [
            "the address is empty",
            "the host is not a valid name or IP address",
            "the port is not a number between 1 and 65535",
        ]
    );
}
