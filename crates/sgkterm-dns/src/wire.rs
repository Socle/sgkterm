// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The binary form of DNS answers (RFC 1035), as far as SRV records need.

use super::Service;

/// The longest name, and the most compression pointers followed in one.
const LONGEST: usize = 255;
const JUMPS: usize = 32;
const SRV: u16 = 33;

fn number(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([pair[0], pair[1]]))
}

/// Reads the name starting at `at`: the name, and where what follows it starts.
fn name(message: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut after = None;
    let mut jumps = 0;
    loop {
        let length = usize::from(*message.get(at)?);
        match length & 0xc0 {
            0 if length == 0 => {
                return Some((name, after.unwrap_or(at + 1)));
            }
            0 => {
                let label = message.get(at + 1..at + 1 + length)?;
                // Only what host names are made of reaches the caller.
                let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_".contains(byte);
                if !label.iter().all(plain) || name.len() + length >= LONGEST {
                    return None;
                }
                if !name.is_empty() {
                    name.push('.');
                }
                name.extend(label.iter().map(|&byte| char::from(byte)));
                at += 1 + length;
            }
            // A pointer to a name written earlier.
            0xc0 => {
                let pointer = usize::from(number(message, at)? & 0x3fff);
                after.get_or_insert(at + 2);
                jumps += 1;
                if jumps > JUMPS {
                    return None;
                }
                at = pointer;
            }
            _ => return None,
        }
    }
}

/// Reads the data of an SRV record, found at `at` in a message.
pub(crate) fn service(message: &[u8], at: usize) -> Option<Service> {
    let (target, _) = name(message, at.checked_add(6)?)?;
    Some(Service {
        priority: number(message, at)?,
        weight: number(message, at + 2)?,
        port: number(message, at + 4)?,
        target,
    })
}

/// The SRV records of the answers of a whole message; records that cannot be
/// read are passed over, and a damaged message gives what came before.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn answers(message: &[u8]) -> Vec<Service> {
    let mut found = Vec::new();
    let mut read = || -> Option<()> {
        let questions = number(message, 4)?;
        let records = number(message, 6)?;
        let mut at = 12;
        for _ in 0..questions {
            at = name(message, at)?.1 + 4;
        }
        for _ in 0..records {
            let after = name(message, at)?.1;
            let kind = number(message, after)?;
            let length = usize::from(number(message, after + 8)?);
            let data = after + 10;
            if data + length > message.len() {
                return None;
            }
            if kind == SRV {
                found.extend(service(message, data));
            }
            at = data + length;
        }
        Some(())
    };
    let _ = read();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(name: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for label in name.split('.') {
            bytes.push(u8::try_from(label.len()).unwrap());
            bytes.extend(label.bytes());
        }
        bytes.push(0);
        bytes
    }

    fn data(priority: u16, port: u16, target: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for number in [priority, 100, port] {
            bytes.extend(number.to_be_bytes());
        }
        bytes.extend(target);
        bytes
    }

    /// A message answering one question about `_ldap._tcp.sgkterm.test`.
    fn message(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = vec![0, 1, 0x81, 0x80, 0, 1];
        bytes.extend(u16::try_from(records.len()).unwrap().to_be_bytes());
        bytes.extend([0, 0, 0, 0]);
        bytes.extend(written("_ldap._tcp.sgkterm.test"));
        bytes.extend([0, 33, 0, 1]);
        for (kind, data) in records {
            // The owner: a pointer to the name of the question.
            bytes.extend([0xc0, 12]);
            bytes.extend(kind.to_be_bytes());
            bytes.extend([0, 1, 0, 0, 0, 60]);
            bytes.extend(u16::try_from(data.len()).unwrap().to_be_bytes());
            bytes.extend(data);
        }
        bytes
    }

    #[test]
    fn the_services_of_a_message_are_read_and_other_records_passed_over() {
        // "ipa2" followed by a pointer to "sgkterm.test", in the question.
        let mut short = written("ipa2");
        short.pop();
        short.extend([0xc0, 12 + 11]);
        let message = message(&[
            (33, data(0, 389, &written("ipa1.sgkterm.test"))),
            (1, vec![127, 0, 0, 1]),
            (33, data(10, 1389, &short)),
        ]);
        let found = answers(&message);
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            Service {
                priority: 0,
                weight: 100,
                port: 389,
                target: "ipa1.sgkterm.test".to_owned(),
            }
        );
        assert_eq!(
            (found[1].target.as_str(), found[1].port),
            ("ipa2.sgkterm.test", 1389)
        );
    }

    #[test]
    fn damaged_messages_give_what_can_be_read_and_never_loop() {
        let whole = message(&[
            (33, data(0, 389, &written("ipa1.sgkterm.test"))),
            (33, data(0, 389, &written("ipa2.sgkterm.test"))),
        ]);
        for length in 0..whole.len() {
            assert!(answers(&whole[..length]).len() < 2, "{length}");
        }
        // A name pointing at itself.
        let start = message(&[]).len();
        let own = u16::try_from(start + 12 + 6).unwrap() | 0xc000;
        let looping = message(&[(33, data(0, 389, &own.to_be_bytes()))]);
        assert_eq!(answers(&looping), []);
        // A name holding what no host name holds.
        let strange = message(&[(33, data(0, 389, b"\x03a b\x00"))]);
        assert_eq!(answers(&strange), []);
    }
}
