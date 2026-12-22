// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Kerberos ticket SGKterm keeps when asked to: what it shows of it, and
//! what it does about it. Without any realm.

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sgkterm_core::{
    i18n::Language,
    kerberos::{Ticket, TicketCache},
    ticket::{Due, Held, Keeper, TicketPreferences, TicketStatus},
    vault::VaultState,
};

const HOUR: Duration = Duration::from_secs(3600);
const MINUTE: Duration = Duration::from_secs(60);

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_900_000_000)
}

fn cache(name: &str, ends: Option<SystemTime>, renewable: Option<SystemTime>) -> TicketCache {
    TicketCache {
        name: name.to_owned(),
        principal: "alice@SGKTERM.TEST".to_owned(),
        ticket: ends.map(|ends| Ticket {
            starts: ends - 10 * HOUR,
            ends,
            renewable_until: renewable,
        }),
    }
}

fn held(ends: SystemTime, renewable_until: Option<SystemTime>) -> Held {
    Held {
        cache: "FILE:/tmp/ticket".to_owned(),
        principal: "alice@SGKTERM.TEST".to_owned(),
        starts: ends - 10 * HOUR,
        ends,
        renewable_until,
    }
}

fn managed() -> TicketPreferences {
    TicketPreferences {
        managed: true,
        principal: Some("alice@SGKTERM.TEST".to_owned()),
        ..TicketPreferences::default()
    }
}

fn remembering() -> TicketPreferences {
    TicketPreferences {
        remember: true,
        ..managed()
    }
}

#[test]
fn the_status_is_that_of_the_first_cache_holding_a_ticket() {
    let later = now() + HOUR;
    assert_eq!(TicketStatus::of(&[], now()), TicketStatus::Absent);
    assert_eq!(
        TicketStatus::of(&[cache("FILE:/tmp/empty", None, None)], now()),
        TicketStatus::Absent
    );
    let caches = [
        cache("FILE:/tmp/empty", None, None),
        cache("FILE:/tmp/ticket", Some(later), None),
        cache("FILE:/tmp/other", Some(later + HOUR), None),
    ];
    assert_eq!(
        TicketStatus::of(&caches, now()),
        TicketStatus::Valid(held(later, None))
    );
    let past = now() - MINUTE;
    assert_eq!(
        TicketStatus::of(&[cache("FILE:/tmp/ticket", Some(past), None)], now()),
        TicketStatus::Expired(held(past, None))
    );
}

#[test]
fn nothing_is_done_about_a_ticket_not_managed() {
    let mut keeper = Keeper::default();
    let preferences = TicketPreferences {
        managed: false,
        ..remembering()
    };
    for status in [
        TicketStatus::Absent,
        TicketStatus::Expired(held(now() - HOUR, None)),
        TicketStatus::Valid(held(now() + MINUTE, Some(now() + 24 * HOUR))),
    ] {
        assert_eq!(
            keeper.tick(&status, &preferences, VaultState::Open, true, now()),
            None
        );
    }
}

#[test]
fn a_ticket_near_its_end_is_renewed() {
    let mut keeper = Keeper::default();
    let renewable = Some(now() + 24 * HOUR);
    let tick = |keeper: &mut Keeper, ends: SystemTime, until, at| {
        let status = TicketStatus::Valid(held(ends, until));
        keeper.tick(&status, &managed(), VaultState::Absent, false, at)
    };
    // Plenty of time left.
    assert_eq!(tick(&mut keeper, now() + 6 * HOUR, renewable, now()), None);
    let renew = Some(Due::Renew {
        cache: "FILE:/tmp/ticket".to_owned(),
        early: false,
    });
    let ends = now() + 30 * MINUTE;
    assert_eq!(tick(&mut keeper, ends, renewable, now()), renew);
    // Not again before a while, whatever came of it.
    assert_eq!(tick(&mut keeper, ends, renewable, now() + MINUTE), None);
    assert_eq!(
        tick(&mut keeper, ends, renewable, now() + 6 * MINUTE),
        renew
    );
    // A renewal would not make it last any longer.
    let mut keeper = Keeper::default();
    assert_eq!(tick(&mut keeper, ends, Some(ends), now()), None);
    assert_eq!(tick(&mut keeper, ends, None, now()), None);
}

#[test]
fn a_ticket_past_half_of_its_life_is_renewed_ahead_of_its_end() {
    let renew = Some(Due::Renew {
        cache: "FILE:/tmp/ticket".to_owned(),
        early: true,
    });
    // A ticket of ten hours, looked at with `left` still to go.
    let tick = |left: Duration, until: Option<SystemTime>| {
        let status = TicketStatus::Valid(held(now() + left, until));
        Keeper::default().tick(&status, &managed(), VaultState::Absent, false, now())
    };
    let renewable = Some(now() + 24 * HOUR);
    assert_eq!(tick(5 * HOUR + MINUTE, renewable), None);
    assert_eq!(tick(5 * HOUR, renewable), renew);
    // Long after half, as when the computer wakes.
    assert_eq!(tick(2 * HOUR, renewable), renew);
    // One that cannot be renewed is left alone until its end is near.
    assert_eq!(tick(2 * HOUR, None), None);
}

#[test]
fn a_remembered_password_obtains_the_next_ticket() {
    let obtain = Some(Due::Obtain {
        principal: "alice@SGKTERM.TEST".to_owned(),
    });
    for status in [
        TicketStatus::Absent,
        TicketStatus::Expired(held(now() - HOUR, None)),
        // About to end, with no renewal possible.
        TicketStatus::Valid(held(now() + MINUTE, None)),
    ] {
        let mut keeper = Keeper::default();
        let tick = keeper.tick(&status, &remembering(), VaultState::Open, true, now());
        assert_eq!(tick, obtain, "{status:?}");
    }
}

#[test]
fn a_locked_vault_is_asked_for_once_and_never_opened() {
    let mut keeper = Keeper::default();
    let status = TicketStatus::Expired(held(now() - HOUR, None));
    let mut tick = |at| keeper.tick(&status, &remembering(), VaultState::Locked, false, at);
    assert_eq!(tick(now()), Some(Due::Unlock));
    assert_eq!(tick(now() + HOUR), None);
    // Once opened, the ticket is obtained.
    assert!(matches!(
        keeper.tick(
            &status,
            &remembering(),
            VaultState::Open,
            true,
            now() + HOUR
        ),
        Some(Due::Obtain { .. })
    ));
}

#[test]
fn a_failure_is_not_retried_on_its_own() {
    // A wrong password tried again and again would lock the account.
    let mut keeper = Keeper::default();
    let status = TicketStatus::Expired(held(now() - HOUR, None));
    let tick =
        |keeper: &mut Keeper, at| keeper.tick(&status, &remembering(), VaultState::Open, true, at);
    assert!(matches!(tick(&mut keeper, now()), Some(Due::Obtain { .. })));
    keeper.failed();
    assert_eq!(tick(&mut keeper, now() + HOUR), Some(Due::Expired));
    assert_eq!(tick(&mut keeper, now() + 2 * HOUR), None);
    // Until the user acts.
    keeper.reset();
    assert!(matches!(
        tick(&mut keeper, now() + 3 * HOUR),
        Some(Due::Obtain { .. })
    ));
}

#[test]
fn an_attempt_under_way_is_not_repeated() {
    let mut keeper = Keeper::default();
    let status = TicketStatus::Absent;
    let mut tick = |at| keeper.tick(&status, &remembering(), VaultState::Open, true, at);
    assert!(tick(now()).is_some());
    assert_eq!(tick(now() + MINUTE), None);
}

#[test]
fn an_end_is_announced_once_when_nothing_else_can_be_done() {
    let status = TicketStatus::Expired(held(now() - HOUR, None));
    for (preferences, vault, secret) in [
        // No password kept.
        (managed(), VaultState::Open, false),
        // Kept, but absent from the vault.
        (remembering(), VaultState::Open, false),
        // A one-time code is always typed.
        (
            TicketPreferences {
                code: true,
                ..remembering()
            },
            VaultState::Open,
            true,
        ),
    ] {
        let mut keeper = Keeper::default();
        let mut tick =
            |status: &TicketStatus, at| keeper.tick(status, &preferences, vault, secret, at);
        assert_eq!(tick(&status, now()), Some(Due::Expired), "{preferences:?}");
        assert_eq!(tick(&status, now() + HOUR), None);
        // A new ticket, then its end: announced anew.
        let valid = TicketStatus::Valid(held(now() + 20 * HOUR, None));
        assert_eq!(tick(&valid, now() + 2 * HOUR), None);
        assert_eq!(tick(&status, now() + 30 * HOUR), Some(Due::Expired));
    }
}

#[test]
fn preferences_are_kept_in_a_file_without_any_secret() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sgkterm/ticket.toml");
    assert_eq!(TicketPreferences::load(&file), TicketPreferences::default());
    let kept = TicketPreferences {
        managed: true,
        principal: Some("alice@SGKTERM.TEST".to_owned()),
        code: true,
        remember: true,
        cache: Some("FILE:/tmp/chosen".to_owned()),
    };
    kept.save(&file).unwrap();
    assert_eq!(TicketPreferences::load(&file), kept);
    // A damaged file asks nothing of SGKterm.
    fs::write(&file, "managed = maybe").unwrap();
    assert_eq!(TicketPreferences::load(&file), TicketPreferences::default());
}

#[test]
fn the_status_says_who_and_for_how_long() {
    let ends = now() + 7 * HOUR + 12 * MINUTE + Duration::from_secs(30);
    for language in Language::ALL {
        let valid = TicketStatus::Valid(held(ends, Some(ends + 24 * HOUR)));
        let said = language.ticket_status(&valid, now());
        assert!(
            said.contains("alice@SGKTERM.TEST") && said.contains("7 h 12 min"),
            "{said}"
        );
        let short = TicketStatus::Valid(held(now() + 5 * MINUTE, None));
        let said = language.ticket_status(&short, now());
        assert!(said.contains("5 min") && !said.contains(" h "), "{said}");
        let expired = TicketStatus::Expired(held(now() - HOUR, None));
        let said = language.ticket_status(&expired, now());
        assert!(said.contains("alice@SGKTERM.TEST"), "{said}");
        assert!(
            !language
                .ticket_status(&TicketStatus::Absent, now())
                .is_empty()
        );
    }
}
