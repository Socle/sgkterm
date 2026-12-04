// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What can be checked of Touch ID without a finger. Nothing here ever shows a
//! request. Opening with a finger is tried by hand.

use sgkterm_macos::{TouchIdError, open_silently, seal, touch_id_available};

#[test]
fn what_is_sealed_does_not_open_without_a_finger() {
    if !touch_id_available() {
        eprintln!("skipped: no Touch ID here");
        return;
    }
    let secret = [7_u8; 32];
    let sealed = seal(&secret).expect("sealing asks for nothing");
    assert!(sealed.len() > secret.len());
    assert!(!sealed.windows(secret.len()).any(|part| part == secret));
    assert_eq!(open_silently(&sealed).err(), Some(TouchIdError::NeedsUser));
}

#[test]
fn damaged_sealed_keys_are_refused() {
    for sealed in [&b""[..], b"\x01", b"\x01\x00\x05ab", b"another thing"] {
        assert!(matches!(
            open_silently(sealed),
            Err(TouchIdError::Failed(_))
        ));
    }
}

#[test]
fn errors_say_what_happened() {
    assert_eq!(TouchIdError::Cancelled.to_string(), "cancelled");
    assert_eq!(TouchIdError::Failed("no".to_owned()).to_string(), "no");
    assert!(!TouchIdError::NeedsUser.to_string().is_empty());
}
