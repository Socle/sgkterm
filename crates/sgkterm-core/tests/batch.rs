// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a view takes at once of the events of a session. It is counted in bytes:
//! macOS gives the output of a pseudo-terminal 1 KiB at a time, so that a count
//! of pieces would take very little of a long output between two pauses.

use sgkterm_core::session::{BATCH_BYTES, SessionEnd, SessionEvent, gather};

fn output(length: usize) -> SessionEvent {
    SessionEvent::Output(vec![b'x'; length])
}

#[test]
fn what_is_waiting_is_taken_whole_when_it_is_little() {
    let (events, waiting) = async_channel::unbounded();
    let closed = SessionEvent::Closed(SessionEnd::Exited(Some(0)));
    events.try_send(output(10)).unwrap();
    events.try_send(closed.clone()).unwrap();
    let batch = gather(output(1), &waiting);
    assert_eq!(batch.events, [output(1), output(10), closed]);
    assert!(!batch.more);
}

#[test]
fn many_small_pieces_are_taken_up_to_the_bytes_of_a_batch() {
    let (events, waiting) = async_channel::unbounded();
    let pieces = BATCH_BYTES / 1024;
    for _ in 0..pieces + 5 {
        events.try_send(output(1024)).unwrap();
    }
    let first = waiting.try_recv().unwrap();
    let batch = gather(first, &waiting);
    assert_eq!(batch.events.len(), pieces);
    assert!(batch.more);
    assert_eq!(waiting.len(), 5);
}

#[test]
fn pieces_without_output_do_not_make_an_endless_batch() {
    let (events, waiting) = async_channel::unbounded();
    for _ in 0..10_000 {
        events.try_send(output(0)).unwrap();
    }
    let batch = gather(output(0), &waiting);
    assert!(batch.events.len() <= 1024);
    assert!(batch.more);
}
