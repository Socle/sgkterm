// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Through the resolver of the C library, configured as the system is.

use std::{
    ffi::{CString, c_char, c_int},
    io,
    time::Duration,
};

use super::{Error, Service, wire};

const INTERNET: c_int = 1;
const SRV: c_int = 33;
/// The longest answer of the DNS.
const LARGEST: usize = 65535;
const HOST_NOT_FOUND: c_int = 1;
const NO_DATA: c_int = 4;

// Part of the C library itself since glibc 2.34.
unsafe extern "C" {
    fn res_query(
        name: *const c_char,
        class: c_int,
        kind: c_int,
        answer: *mut u8,
        length: c_int,
    ) -> c_int;
    fn __h_errno_location() -> *mut c_int;
}

pub(crate) fn query(name: &str, _patience: Duration) -> Result<Vec<Service>, Error> {
    let name = CString::new(name).map_err(|error| Error(error.to_string()))?;
    let mut answer = vec![0; LARGEST];
    // SAFETY: the name ends with a zero, and the buffer holds the length given.
    let length = unsafe {
        res_query(
            name.as_ptr(),
            INTERNET,
            SRV,
            answer.as_mut_ptr(),
            LARGEST as c_int,
        )
    };
    let Ok(length) = usize::try_from(length) else {
        // SAFETY: the library gives the address of the error of this thread.
        let reason = unsafe { *__h_errno_location() };
        return match reason {
            HOST_NOT_FOUND | NO_DATA => Ok(Vec::new()),
            _ => Err(Error(format!(
                "the resolver failed ({reason}, {})",
                io::Error::last_os_error()
            ))),
        };
    };
    answer.truncate(length.min(LARGEST));
    Ok(wire::answers(&answer))
}
