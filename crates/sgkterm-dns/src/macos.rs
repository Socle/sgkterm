// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Through `mDNSResponder`, which follows the resolvers of each domain, VPNs
//! included.

use std::{
    ffi::{CString, c_char, c_void},
    ptr,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::{Error, Service, wire};

type DnsServiceRef = *mut c_void;

/// More answers are waiting.
const MORE_COMING: u32 = 0x1;
/// Answers a negative result rather than waiting for ever.
const TIMEOUT: u32 = 0x10000;
/// Reports that a name has no record, instead of staying silent.
const RETURN_INTERMEDIATES: u32 = 0x1000;
const NO_ERROR: i32 = 0;
const NO_SUCH_NAME: i32 = -65538;
const NO_SUCH_RECORD: i32 = -65554;
const TIMED_OUT: i32 = -65568;
const SRV: u16 = 33;
const INTERNET: u16 = 1;
const READABLE: i16 = 0x0001;

type Reply = unsafe extern "C" fn(
    DnsServiceRef,
    u32,
    u32,
    i32,
    *const c_char,
    u16,
    u16,
    u16,
    *const c_void,
    u32,
    *mut c_void,
);

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

// Both are part of libSystem, which every program of macOS links to.
unsafe extern "C" {
    fn DNSServiceQueryRecord(
        reference: *mut DnsServiceRef,
        flags: u32,
        interface: u32,
        name: *const c_char,
        kind: u16,
        class: u16,
        reply: Reply,
        context: *mut c_void,
    ) -> i32;
    fn DNSServiceRefSockFD(reference: DnsServiceRef) -> i32;
    fn DNSServiceProcessResult(reference: DnsServiceRef) -> i32;
    fn DNSServiceRefDeallocate(reference: DnsServiceRef);
    fn poll(fds: *mut PollFd, count: u32, milliseconds: i32) -> i32;
}

#[derive(Default)]
struct Answers {
    found: Vec<Service>,
    error: i32,
    over: bool,
}

/// What the callback has gathered, whatever happened to a previous holder.
fn gathered(answers: &Mutex<Answers>) -> std::sync::MutexGuard<'_, Answers> {
    answers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// # Safety
///
/// `context` must point to the `Mutex<Answers>` given with the query, and `data` to
/// `length` bytes when not null.
unsafe extern "C" fn reply(
    _: DnsServiceRef,
    flags: u32,
    _: u32,
    error: i32,
    _: *const c_char,
    _: u16,
    _: u16,
    length: u16,
    data: *const c_void,
    _: u32,
    context: *mut c_void,
) {
    // SAFETY: guaranteed by the caller.
    let answers = unsafe { &*context.cast_const().cast::<Mutex<Answers>>() };
    let mut answers = gathered(answers);
    if error != NO_ERROR {
        answers.error = error;
        answers.over = true;
        return;
    }
    if !data.is_null() {
        // SAFETY: guaranteed by the caller.
        let data = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), usize::from(length)) };
        answers.found.extend(wire::service(data, 0));
    }
    answers.over = flags & MORE_COMING == 0;
}

/// A query under way, ended when dropped.
struct Query(DnsServiceRef);

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the reference is released once, and no longer used.
        unsafe { DNSServiceRefDeallocate(self.0) };
    }
}

pub(crate) fn query(name: &str, patience: Duration) -> Result<Vec<Service>, Error> {
    let name = CString::new(name).map_err(|error| Error(error.to_string()))?;
    let answers = Mutex::new(Answers::default());
    let mut reference = ptr::null_mut();
    // SAFETY: the name ends with a zero and is copied; `answers` outlives the
    // query, dropped before it.
    let code = unsafe {
        DNSServiceQueryRecord(
            &mut reference,
            TIMEOUT | RETURN_INTERMEDIATES,
            0,
            name.as_ptr(),
            SRV,
            INTERNET,
            reply,
            ptr::from_ref(&answers).cast_mut().cast(),
        )
    };
    if code != NO_ERROR {
        return Err(Error(format!(
            "the resolver cannot be asked (error {code})"
        )));
    }
    let query = Query(reference);
    let deadline = Instant::now() + patience;
    while !gathered(&answers).over {
        let left = deadline.saturating_duration_since(Instant::now());
        // SAFETY: the query is alive.
        let fd = unsafe { DNSServiceRefSockFD(query.0) };
        let mut waited = PollFd {
            fd,
            events: READABLE,
            revents: 0,
        };
        let milliseconds = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: one descriptor is described at this address.
        let ready = unsafe { poll(&mut waited, 1, milliseconds) };
        if ready == 0 {
            break;
        }
        if ready < 0 {
            return Err(Error("waiting for the resolver failed".to_owned()));
        }
        // SAFETY: the query is alive; the answers are written by `reply`, on
        // this thread, during the call.
        let code = unsafe { DNSServiceProcessResult(query.0) };
        if code != NO_ERROR {
            return Err(Error(format!("the resolver failed (error {code})")));
        }
    }
    // No callback runs any more.
    drop(query);
    let answers = answers.into_inner().unwrap_or_else(PoisonError::into_inner);
    match answers.error {
        NO_ERROR if answers.over || !answers.found.is_empty() => Ok(answers.found),
        NO_SUCH_NAME | NO_SUCH_RECORD => Ok(answers.found),
        NO_ERROR | TIMED_OUT => Err(Error("the resolver did not answer in time".to_owned())),
        code => Err(Error(format!("the resolver failed (error {code})"))),
    }
}
