// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a view takes at once of what its session says.

use async_channel::Receiver;

use super::SessionEvent;

/// The output a batch takes, in bytes, before the interface has its turn.
pub const BATCH_BYTES: usize = 512 * 1024;
/// The most events of a batch, for those which carry little or no output.
const MOST_EVENTS: usize = 1024;

/// Events to apply in one go.
pub struct Batch {
    /// In the order they came.
    pub events: Vec<SessionEvent>,
    /// Whether more already waits, or the batch is full: the interface should
    /// have a turn before the next one.
    pub more: bool,
}

/// `first`, and what already waits behind it, up to the size of a batch.
pub fn gather(first: SessionEvent, waiting: &Receiver<SessionEvent>) -> Batch {
    let size = |event: &SessionEvent| match event {
        SessionEvent::Output(bytes) => bytes.len(),
        _ => 0,
    };
    let mut taken = size(&first);
    let mut events = vec![first];
    let full = |taken: usize, count: usize| taken >= BATCH_BYTES || count >= MOST_EVENTS;
    while !full(taken, events.len()) {
        let Ok(event) = waiting.try_recv() else {
            break;
        };
        taken += size(&event);
        events.push(event);
    }
    let more = full(taken, events.len()) || !waiting.is_empty();
    Batch { events, more }
}
