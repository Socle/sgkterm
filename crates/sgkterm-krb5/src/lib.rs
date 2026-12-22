// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calls of SGKterm to MIT Kerberos, made safe: the only code allowed
//! `unsafe` for it.

mod login;

pub use login::{Login, LoginError};

use std::{
    ffi::{CStr, CString, c_char},
    fmt, ptr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The declarations of the C library, generated from its headers.
#[allow(
    dead_code,
    missing_docs,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    clippy::all,
    clippy::undocumented_unsafe_blocks
)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

/// What Kerberos could not do, in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Why a ticket could not be had, as far as an error code tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// There is no ticket.
    NoTicket,
    /// The ticket is past its end.
    Expired,
    /// The realm knows no service by the name asked for.
    UnknownService,
    /// No server of the realm could be reached.
    NoKdc,
    /// The code tells none of these.
    Other,
}

/// Reads an error code of Kerberos, such as the minor status of GSSAPI.
pub fn reason(code: u32) -> Reason {
    // The codes are negative numbers, which GSSAPI carries without their sign.
    let code = i64::from(code.cast_signed());
    let among = |codes: &[i64]| codes.contains(&code);
    if among(&[
        i64::from(ffi::KRB5_FCC_NOFILE),
        i64::from(ffi::KRB5_CC_NOTFOUND),
    ]) {
        Reason::NoTicket
    } else if among(&[i64::from(ffi::KRB5KRB_AP_ERR_TKT_EXPIRED)]) {
        Reason::Expired
    } else if among(&[
        i64::from(ffi::KRB5KDC_ERR_S_PRINCIPAL_UNKNOWN),
        i64::from(ffi::KRB5_ERR_HOST_REALM_UNKNOWN),
    ]) {
        Reason::UnknownService
    } else if among(&[
        i64::from(ffi::KRB5_KDC_UNREACH),
        i64::from(ffi::KRB5_REALM_CANT_RESOLVE),
        i64::from(ffi::KRB5_REALM_UNKNOWN),
    ]) {
        Reason::NoKdc
    } else {
        Reason::Other
    }
}

/// Makes GSSAPI use one ticket cache on the current thread, for as long as this
/// lives.
pub struct ThreadCache {
    /// Undoing it must happen on the same thread.
    _thread: std::marker::PhantomData<*const ()>,
}

impl ThreadCache {
    /// Designates a cache by its name, or leaves that of the computer.
    pub fn set(name: Option<&str>) -> Result<Self, Error> {
        let name = name
            .map(CString::new)
            .transpose()
            .map_err(|error| Error(error.to_string()))?;
        designate(name.as_deref())?;
        Ok(Self {
            _thread: std::marker::PhantomData,
        })
    }
}

impl Drop for ThreadCache {
    fn drop(&mut self) {
        // Nothing can be done about a failure here.
        let _ = designate(None);
    }
}

fn designate(name: Option<&CStr>) -> Result<(), Error> {
    let mut minor = 0;
    let name = name.map_or(ptr::null(), CStr::as_ptr);
    // SAFETY: the status is written at this address; the name is null or ends
    // with a zero, and the library copies it; no previous name is asked for.
    let major = unsafe { ffi::gss_krb5_ccache_name(&mut minor, name, ptr::null_mut()) };
    if major == 0 {
        Ok(())
    } else {
        Err(Error(format!(
            "GSSAPI cannot use this ticket cache (error {minor})"
        )))
    }
}

/// The ticket giving access to a realm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    /// Since when it is accepted: its last renewal, if it had one.
    pub starts: SystemTime,
    /// When it stops being accepted.
    pub ends: SystemTime,
    /// Until when it can be renewed without proving who the user is again.
    pub renewable_until: Option<SystemTime>,
}

impl Ticket {
    /// Whether it is still accepted at a given time.
    pub fn is_valid(&self, at: SystemTime) -> bool {
        at < self.ends
    }
}

/// A place where Kerberos keeps the tickets of one principal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cache {
    /// The name Kerberos knows it by, such as `FILE:/tmp/krb5cc_1000`.
    pub name: String,
    /// Who the tickets are for.
    pub principal: String,
    /// The ticket of the realm of that principal, if the cache holds one.
    pub ticket: Option<Ticket>,
}

/// A time of Kerberos: seconds counted without sign, to go beyond 2038.
fn time(seconds: ffi::krb5_timestamp) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::from(seconds.cast_unsigned()))
}

/// Whether the library can read a configuration file, and why not.
pub fn check_profile(file: &std::path::Path) -> Result<(), Error> {
    let name = file
        .to_str()
        // A colon would be read as two files.
        .filter(|name| !name.contains(':'))
        .and_then(|name| CString::new(name).ok())
        .ok_or_else(|| Error("the path of the file cannot be given".to_owned()))?;
    let mut profile = ptr::null_mut();
    // SAFETY: the library copies the path; the profile is written at this address.
    let code = unsafe { ffi::profile_init_path(name.as_ptr(), &mut profile) };
    if code != 0 {
        let code = code as ffi::krb5_error_code;
        return Err(Context::new().map_or_else(
            |_| Error(format!("Kerberos error {code}")),
            |context| context.error(code),
        ));
    }
    // SAFETY: the profile is released once, and no longer used.
    unsafe { ffi::profile_release(profile) };
    Ok(())
}

/// A session with the library. It stays on the thread that made it.
pub struct Context(ffi::krb5_context);

impl Context {
    /// Starts with the configuration of the computer.
    pub fn new() -> Result<Self, Error> {
        let mut context = ptr::null_mut();
        // SAFETY: the library writes the context it creates at this address.
        let code = unsafe { ffi::krb5_init_context(&mut context) };
        if code != 0 {
            // No context exists to ask for a message.
            return Err(Error(format!("Kerberos cannot start (error {code})")));
        }
        Ok(Self(context))
    }

    /// Looks at this cache, and those of its collection, instead of the one the
    /// computer designates.
    pub fn set_default_cache(&mut self, name: &str) -> Result<(), Error> {
        let name = CString::new(name).map_err(|error| Error(error.to_string()))?;
        // SAFETY: the context is alive and the library copies the name.
        let code = unsafe { ffi::krb5_cc_set_default_name(self.0, name.as_ptr()) };
        self.check(code)
    }

    /// The caches that can be read, the primary one first.
    pub fn caches(&mut self) -> Result<Vec<Cache>, Error> {
        let mut cursor = ptr::null_mut();
        // SAFETY: the context is alive; the cursor is written at this address.
        let code = unsafe { ffi::krb5_cccol_cursor_new(self.0, &mut cursor) };
        self.check(code)?;
        let mut caches = Vec::new();
        let result = loop {
            let mut handle = ptr::null_mut();
            // SAFETY: the cursor comes from this context and is not freed yet.
            let code = unsafe { ffi::krb5_cccol_cursor_next(self.0, cursor, &mut handle) };
            if code != 0 {
                break self.check(code);
            }
            if handle.is_null() {
                break Ok(());
            }
            let handle = Handle {
                context: self,
                cache: handle,
            };
            // A cache that cannot be read has nothing to offer.
            caches.extend(handle.read());
        };
        // SAFETY: the cursor is freed once, and no longer used.
        unsafe { ffi::krb5_cccol_cursor_free(self.0, &mut cursor) };
        result.map(|()| caches)
    }

    /// The servers the configuration of the computer lists for a realm, as
    /// written there.
    pub fn configured_servers(&mut self, realm: &str) -> Vec<String> {
        let Ok(realm) = CString::new(realm) else {
            return Vec::new();
        };
        let mut profile = ptr::null_mut();
        // SAFETY: the context is alive; the profile is written at this address.
        if unsafe { ffi::krb5_get_profile(self.0, &mut profile) } != 0 {
            return Vec::new();
        }
        let names = [
            c"realms".as_ptr(),
            realm.as_ptr(),
            c"kdc".as_ptr(),
            ptr::null(),
        ];
        let mut values: *mut *mut c_char = ptr::null_mut();
        // SAFETY: the profile is alive; the names end with a null pointer, and
        // the library does not change them.
        let code =
            unsafe { ffi::profile_get_values(profile, names.as_ptr().cast_mut(), &mut values) };
        let mut servers = Vec::new();
        if code == 0 && !values.is_null() {
            for rank in 0.. {
                // SAFETY: the list ends with a null pointer.
                let value = unsafe { *values.add(rank) };
                // SAFETY: each value is a string ending with a zero.
                match unsafe { text(value) } {
                    Some(server) => servers.push(server),
                    None => break,
                }
            }
            // SAFETY: the list is freed once, and no longer used.
            unsafe { ffi::profile_free_list(values) };
        }
        // SAFETY: the profile is released once, and no longer used.
        unsafe { ffi::profile_release(profile) };
        servers
    }

    fn check(&self, code: ffi::krb5_error_code) -> Result<(), Error> {
        if code == 0 {
            return Ok(());
        }
        Err(self.error(code))
    }

    /// What a code of the library says.
    fn error(&self, code: ffi::krb5_error_code) -> Error {
        // SAFETY: the context is alive; the message is freed below.
        let message = unsafe { ffi::krb5_get_error_message(self.0, code) };
        // SAFETY: the library returns a string ending with a zero.
        let text = unsafe { text(message) };
        // SAFETY: the message comes from this context and is freed once.
        unsafe { ffi::krb5_free_error_message(self.0, message) };
        Error(text.unwrap_or_else(|| format!("Kerberos error {code}")))
    }

    /// A principal written `name@REALM`.
    ///
    /// # Safety
    ///
    /// `principal` must be a principal of this context, alive.
    unsafe fn name_of(&self, principal: ffi::krb5_principal) -> Option<String> {
        let mut name = ptr::null_mut();
        // SAFETY: guaranteed by the caller; the name is written at this address.
        let code = unsafe { ffi::krb5_unparse_name(self.0, principal, &mut name) };
        if code != 0 {
            return None;
        }
        // SAFETY: the library returns a string ending with a zero.
        let text = unsafe { text(name) };
        // SAFETY: the name comes from this context and is freed once.
        unsafe { ffi::krb5_free_unparsed_name(self.0, name) };
        text
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context is freed once, with nothing left using it.
        unsafe { ffi::krb5_free_context(self.0) };
    }
}

/// A copy of a string of the library; `None` when there is none.
///
/// # Safety
///
/// `string` must be null, or point to a string ending with a zero.
unsafe fn text(string: *const c_char) -> Option<String> {
    if string.is_null() {
        return None;
    }
    // SAFETY: guaranteed by the caller.
    let string = unsafe { CStr::from_ptr(string) };
    Some(string.to_string_lossy().into_owned())
}

/// A copy of a counted string of the library, which may have no address when
/// it holds nothing.
///
/// # Safety
///
/// `data` must be null, or point to `length` bytes.
unsafe fn counted(data: *const c_char, length: usize) -> String {
    if data.is_null() {
        return String::new();
    }
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// An open cache, closed when dropped.
struct Handle<'a> {
    context: &'a Context,
    cache: ffi::krb5_ccache,
}

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        // SAFETY: the cache comes from this context and is closed once.
        unsafe { ffi::krb5_cc_close(self.context.0, self.cache) };
    }
}

impl Handle<'_> {
    fn read(&self) -> Option<Cache> {
        let context = self.context.0;
        let mut principal = ptr::null_mut();
        // SAFETY: the cache is open; the principal is written at this address.
        let code = unsafe { ffi::krb5_cc_get_principal(context, self.cache, &mut principal) };
        if code != 0 {
            return None;
        }
        // SAFETY: the principal was just given by this context.
        let owner = unsafe { self.context.name_of(principal) };
        // SAFETY: a principal holds its realm as a counted string, alive here.
        let realm = unsafe {
            let realm = &(*principal).realm;
            counted(realm.data, realm.length as usize)
        };
        // SAFETY: the principal is freed once, and no longer used.
        unsafe { ffi::krb5_free_principal(context, principal) };
        Some(Cache {
            name: self.name()?,
            principal: owner?,
            ticket: self.ticket(&format!("krbtgt/{realm}@{realm}")),
        })
    }

    fn name(&self) -> Option<String> {
        let mut name = ptr::null_mut();
        // SAFETY: the cache is open; the name is written at this address.
        let code = unsafe { ffi::krb5_cc_get_full_name(self.context.0, self.cache, &mut name) };
        if code != 0 {
            return None;
        }
        // SAFETY: the library returns a string ending with a zero.
        let copy = unsafe { text(name) };
        // SAFETY: the name comes from this context and is freed once.
        unsafe { ffi::krb5_free_string(self.context.0, name) };
        copy
    }

    /// The ticket for `service` lasting longest.
    fn ticket(&self, service: &str) -> Option<Ticket> {
        let context = self.context.0;
        let mut cursor = ptr::null_mut();
        // SAFETY: the cache is open; the cursor is written at this address.
        let code = unsafe { ffi::krb5_cc_start_seq_get(context, self.cache, &mut cursor) };
        if code != 0 {
            return None;
        }
        let mut found: Option<Ticket> = None;
        loop {
            // SAFETY: a structure of integers and pointers, valid when zeroed.
            let mut credentials: ffi::krb5_creds = unsafe { std::mem::zeroed() };
            // SAFETY: the cursor belongs to this cache; the library fills the
            // structure.
            let code = unsafe {
                ffi::krb5_cc_next_cred(context, self.cache, &mut cursor, &mut credentials)
            };
            // The end of the cache, or a damaged entry: nothing more to read.
            if code != 0 {
                break;
            }
            // SAFETY: the server principal was filled by the call above.
            let server = unsafe { self.context.name_of(credentials.server) };
            let times = credentials.times;
            // SAFETY: the content is freed once, and no longer used.
            unsafe { ffi::krb5_free_cred_contents(context, &mut credentials) };
            if server.as_deref() != Some(service) {
                continue;
            }
            let ticket = Ticket {
                // A ticket that does not say starts when the user proved who
                // they are.
                starts: time(if times.starttime == 0 {
                    times.authtime
                } else {
                    times.starttime
                }),
                ends: time(times.endtime),
                renewable_until: Some(times.renew_till).filter(|&until| until != 0).map(time),
            };
            if found.is_none_or(|kept| kept.ends < ticket.ends) {
                found = Some(ticket);
            }
        }
        // SAFETY: the cursor is closed once, with the cache it belongs to.
        unsafe { ffi::krb5_cc_end_seq_get(context, self.cache, &mut cursor) };
        found
    }
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn a_counted_string_may_have_no_address() {
        // SAFETY: a null address is allowed, and the other holds two bytes.
        unsafe {
            assert_eq!(counted(std::ptr::null(), 0), "");
            assert_eq!(counted(c"ab".as_ptr(), 2), "ab");
        }
    }
}
