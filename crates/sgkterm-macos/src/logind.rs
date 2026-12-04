// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The signal of sleep, as `systemd-logind` sends it on the bus of the system.

use std::thread;

use zbus::{
    MatchRule, Message,
    blocking::{Connection, MessageIterator},
    message::Type,
};

const SERVICE: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SLEEP: &str = "PrepareForSleep";

/// Whether a message says that the computer is about to sleep. The signal comes
/// again, saying otherwise, once it woke up.
fn announces_sleep(message: &Message) -> bool {
    let header = message.header();
    header.message_type() == Type::Signal
        && header
            .interface()
            .is_some_and(|name| name.as_str() == MANAGER)
        && header.member().is_some_and(|name| name.as_str() == SLEEP)
        && message.body().deserialize::<bool>() == Ok(true)
}

/// The signals of sleep of this computer.
fn signals() -> zbus::Result<MessageIterator> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)?
        .interface(MANAGER)?
        .member(SLEEP)?
        .build();
    MessageIterator::for_match_rule(rule, &Connection::system()?, None)
}

/// Calls `then` each time the computer is about to sleep, as long as the program
/// runs. Says whether the system can be listened to. Nothing delays the sleep
/// meanwhile: `then` must be quick.
pub(crate) fn watch(then: impl Fn() + Send + 'static) -> bool {
    let Ok(signals) = signals() else {
        return false;
    };
    thread::Builder::new()
        .name("sleep".to_owned())
        .spawn(move || {
            for message in signals.flatten() {
                if announces_sleep(&message) {
                    then();
                }
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(interface: &str, member: &str, going: bool) -> Message {
        Message::signal("/org/freedesktop/login1", interface, member)
            .unwrap()
            .build(&going)
            .unwrap()
    }

    #[test]
    fn only_the_signal_before_a_sleep_counts() {
        assert!(announces_sleep(&signal(MANAGER, SLEEP, true)));
        // The one after it.
        assert!(!announces_sleep(&signal(MANAGER, SLEEP, false)));
        assert!(!announces_sleep(&signal(
            MANAGER,
            "PrepareForShutdown",
            true
        )));
        assert!(!announces_sleep(&signal("org.example.Other", SLEEP, true)));
        let call = Message::method_call("/org/freedesktop/login1", SLEEP)
            .unwrap()
            .interface(MANAGER)
            .unwrap()
            .build(&true)
            .unwrap();
        assert!(!announces_sleep(&call));
        let unsaid = Message::signal("/org/freedesktop/login1", MANAGER, SLEEP)
            .unwrap()
            .build(&())
            .unwrap();
        assert!(!announces_sleep(&unsaid));
    }
}
