// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Calls to the Swift bridge, `swift/bridge.swift`.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs::File,
    io,
    os::fd::AsRawFd,
    sync::{Mutex, Once, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use zeroize::Zeroizing;

use crate::TouchIdError;

/// Room for a sealed key, which takes a few hundred bytes, or for a reason.
const ROOM: usize = 4096;

// Must match the constants of the bridge.
const DONE: i32 = 0;
const CANCELLED: i32 = 1;
const NEEDS_USER: i32 = 2;

unsafe extern "C" {
    safe fn sgkterm_touch_id_available() -> bool;
    fn sgkterm_seal(
        secret: *const u8,
        length: usize,
        out: *mut u8,
        capacity: usize,
        written: *mut usize,
    ) -> i32;
    fn sgkterm_open(
        sealed: *const u8,
        length: usize,
        reason: *const c_char,
        interactive: bool,
        out: *mut u8,
        capacity: usize,
        written: *mut usize,
    ) -> i32;
    safe fn sgkterm_on_sleep(callback: extern "C" fn());
    safe fn sgkterm_notices_start(told: extern "C" fn(u64, i32)) -> bool;
    fn sgkterm_notice(title: *const c_char, body: *const c_char, tag: u64);
    safe fn sgkterm_notices_ask();
    safe fn sgkterm_attention();
    safe fn sgkterm_updates_start(waits: extern "C" fn()) -> bool;
    safe fn sgkterm_updates_check();
    safe fn sgkterm_updates_automatic() -> bool;
    safe fn sgkterm_updates_set_automatic(on: bool);
    safe fn sgkterm_updates_hold(held: bool);
    safe fn sgkterm_secure_input(on: bool) -> bool;
    safe fn sgkterm_keys_repeat();

    // Of the system library, not of the bridge.
    fn fsetxattr(
        file: c_int,
        name: *const c_char,
        value: *const c_void,
        size: usize,
        position: u32,
        options: c_int,
    ) -> c_int;
}

/// The attribute Gatekeeper reads.
const QUARANTINE: &CStr = c"com.apple.quarantine";

/// Whether Touch ID can be used now: not with the lid closed, for instance.
pub fn touch_id_available() -> bool {
    sgkterm_touch_id_available()
}

/// Reads what the bridge wrote.
fn answer(status: i32, out: &[u8], written: usize) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    let written = &out[..written.min(out.len())];
    match status {
        DONE => Ok(Zeroizing::new(written.to_vec())),
        CANCELLED => Err(TouchIdError::Cancelled),
        NEEDS_USER => Err(TouchIdError::NeedsUser),
        _ => Err(TouchIdError::Failed(
            String::from_utf8_lossy(written).into_owned(),
        )),
    }
}

/// Seals a secret so that only a finger opens it, on this computer. Asks nothing.
pub fn seal(secret: &[u8]) -> Result<Vec<u8>, TouchIdError> {
    let mut out = [0_u8; ROOM];
    let mut written = 0;
    // SAFETY: each pointer comes with the length of what it points to, all of it
    // lives until the call returns, and the bridge keeps none of them.
    let status = unsafe {
        sgkterm_seal(
            secret.as_ptr(),
            secret.len(),
            out.as_mut_ptr(),
            out.len(),
            &raw mut written,
        )
    };
    answer(status, &out, written).map(|sealed| sealed.to_vec())
}

/// Opens a sealed secret: macOS shows its Touch ID request, which says that the
/// application wants to `reason`. Waits for the user, so never call it from the
/// thread that draws.
pub fn open(sealed: &[u8], reason: &str) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    open_with(sealed, reason, true)
}

/// Tries to open a sealed secret without asking anything, which a sound one
/// refuses with [`TouchIdError::NeedsUser`].
pub fn open_silently(sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    open_with(sealed, "", false)
}

fn open_with(
    sealed: &[u8],
    reason: &str,
    interactive: bool,
) -> Result<Zeroizing<Vec<u8>>, TouchIdError> {
    let reason = CString::new(reason.replace('\0', "")).unwrap_or_default();
    let mut out = Zeroizing::new([0_u8; ROOM]);
    let mut written = 0;
    // SAFETY: as in `seal`; `reason` ends with a zero byte and outlives the call.
    let status = unsafe {
        sgkterm_open(
            sealed.as_ptr(),
            sealed.len(),
            reason.as_ptr(),
            interactive,
            out.as_mut_ptr(),
            out.len(),
            &raw mut written,
        )
    };
    answer(status, out.as_slice(), written)
}

/// Marks a file as come from elsewhere: macOS then looks at an application or a
/// script before opening it.
pub fn quarantine(file: &File) -> io::Result<()> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // The flags of a file nobody approved yet, when, and by what it came.
    let value = format!("0081;{seconds:08x};SGKterm;");
    // SAFETY: the descriptor is that of a file still open, the name ends with a
    // zero byte, the value comes with its length, and neither pointer is kept.
    let status = unsafe {
        fsetxattr(
            file.as_raw_fd(),
            QUARANTINE.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn notices_start(told: extern "C" fn(u64, i32)) -> bool {
    sgkterm_notices_start(told)
}

pub(crate) fn notices_ask() {
    sgkterm_notices_ask();
}

pub(crate) fn notice(title: &str, body: &str, tag: u64) {
    // A name with a zero byte is nobody's.
    let (Ok(title), Ok(body)) = (CString::new(title), CString::new(body)) else {
        return;
    };
    // SAFETY: both strings live through the call, which copies them.
    unsafe { sgkterm_notice(title.as_ptr(), body.as_ptr(), tag) }
}

pub(crate) fn attention(_application: &str, on: bool) {
    // macOS stops by itself when the application is come back to.
    if on {
        sgkterm_attention();
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;

static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

extern "C" fn about_to_sleep() {
    let listeners = LISTENERS.lock().unwrap_or_else(PoisonError::into_inner);
    for listener in listeners.iter() {
        listener();
    }
}

/// Makes a key held down repeat instead of offering accents. To be called before
/// the interface starts.
pub fn repeat_held_keys() {
    sgkterm_keys_repeat();
}

/// Calls `then` each time the computer is about to sleep. Says whether this
/// system can tell.
pub fn on_sleep(then: impl Fn() + Send + Sync + 'static) -> bool {
    static OBSERVING: Once = Once::new();
    LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Box::new(then));
    OBSERVING.call_once(|| sgkterm_on_sleep(about_to_sleep));
    true
}

pub(crate) fn updates_start() -> bool {
    sgkterm_updates_start(crate::updates::put_off)
}

pub(crate) fn updates_check() {
    sgkterm_updates_check();
}

pub(crate) fn updates_automatic() -> bool {
    sgkterm_updates_automatic()
}

pub(crate) fn updates_set_automatic(on: bool) {
    sgkterm_updates_set_automatic(on);
}

pub(crate) fn updates_hold(held: bool) {
    sgkterm_updates_hold(held);
}

/// While one exists, other programs cannot read the keyboard.
#[derive(Debug)]
pub struct SecureInput(());

impl SecureInput {
    /// Starts protecting the keyboard, where the system can.
    pub fn start() -> Option<Self> {
        sgkterm_secure_input(true).then_some(Self(()))
    }
}

impl Drop for SecureInput {
    fn drop(&mut self) {
        sgkterm_secure_input(false);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    unsafe extern "C" {
        safe fn sgkterm_pretend_sleep();
        safe fn sgkterm_secure_input_enabled() -> bool;
    }

    #[test]
    fn marks_a_file_as_come_from_elsewhere() {
        let file = std::env::temp_dir().join(format!("sgkterm-mark-{}", std::process::id()));
        crate::quarantine(&std::fs::File::create(&file).unwrap()).unwrap();

        let told = std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&file)
            .output()
            .unwrap();
        std::fs::remove_file(file).unwrap();

        let mark = String::from_utf8(told.stdout).unwrap();
        let fields: Vec<_> = mark.trim_end().split(';').collect();
        assert_eq!(fields[0], "0081", "{mark}");
        assert!(u64::from_str_radix(fields[1], 16).unwrap() > 1_700_000_000);
        assert_eq!(fields[2], "SGKterm");
    }

    #[test]
    fn a_program_that_carries_no_engine_does_not_update() {
        assert!(!crate::updates::start(|| panic!("nothing waits")));
        crate::updates::check_now();
        crate::updates::set_automatic(true);
        crate::updates::hold_restart(true);
        assert!(!crate::updates::searches_automatically());
    }

    #[test]
    fn each_listener_hears_of_sleep() {
        let heard = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let heard = heard.clone();
            assert!(on_sleep(move || {
                heard.fetch_add(1, Ordering::SeqCst);
            }));
        }
        sgkterm_pretend_sleep();
        assert_eq!(heard.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_keyboard_is_protected_while_asked() {
        // Another program may be protecting it already.
        let before = sgkterm_secure_input_enabled();
        let guard = SecureInput::start().expect("macOS protects the keyboard");
        assert!(sgkterm_secure_input_enabled());
        drop(guard);
        assert_eq!(sgkterm_secure_input_enabled(), before);
    }
}
