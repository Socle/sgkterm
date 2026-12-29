// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Obtaining and renewing the ticket of a realm.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    fmt, ptr,
    time::Duration,
};

use zeroize::Zeroizing;

use super::{Cache, Context, Error, Handle, counted, ffi, text};

/// Who asks for a ticket, and what proves it.
pub struct Login<'a> {
    /// The account, with its realm unless it is that of the computer.
    pub principal: &'a str,
    /// Its password.
    pub password: &'a [u8],
    /// A one-time code, for an account that needs one after its password.
    pub code: Option<&'a [u8]>,
    /// The cache receiving the ticket, instead of the one the computer
    /// designates.
    pub cache: Option<&'a str>,
    /// File of the authority that vouches for the servers of the realm, such as
    /// `FILE:/path/ca.crt`, when the computer is not configured with it. Only a
    /// one-time code needs it.
    pub anchors: Option<&'a str>,
    /// How long the ticket may be renewed, if the realm allows it.
    pub renewable_for: Duration,
}

/// Why no ticket was obtained or renewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    /// The password, or the code, is not the right one.
    WrongPassword,
    /// The realm knows no such account.
    UnknownAccount,
    /// The password must be changed first, which SGKterm does not do.
    PasswordExpired,
    /// The account asks for a one-time code, and none was given.
    CodeRequired,
    /// The account is locked or disabled.
    Revoked,
    /// The clocks of this computer and of the realm differ too much.
    ClockSkew,
    /// No server of the realm answered.
    NoKdc,
    /// The protection a one-time code travels in could not be set up.
    NoArmor(Error),
    /// Anything else.
    Other(Error),
}

impl fmt::Display for LoginError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPassword => formatter.write_str("wrong password or code"),
            Self::UnknownAccount => formatter.write_str("unknown account"),
            Self::PasswordExpired => formatter.write_str("the password has expired"),
            Self::CodeRequired => formatter.write_str("a one-time code is required"),
            Self::Revoked => formatter.write_str("the account is locked or disabled"),
            Self::ClockSkew => formatter.write_str("clock skew too great"),
            Self::NoKdc => formatter.write_str("no server of the realm answered"),
            Self::NoArmor(error) | Self::Other(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for LoginError {}

impl LoginError {
    /// Whether trying again by itself must stop, so that a wrong password does
    /// not lock the account. A realm that did not answer was given nothing.
    pub fn ends_attempts(&self) -> bool {
        !matches!(self, Self::NoKdc)
    }
}

impl From<Error> for LoginError {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

/// What the library may ask for while it obtains a ticket.
struct Answers<'a> {
    /// The password followed by the code, answering a one-time password prompt.
    one_time: Option<Zeroizing<Vec<u8>>>,
    password: &'a [u8],
    asked_for_code: bool,
    expired: bool,
}

/// Answers the questions of the library without anyone typing.
///
/// # Safety
///
/// `data` must point to the `Answers` given with this function, and the other
/// arguments be those the library passes to a prompter.
unsafe extern "C" fn prompter(
    context: ffi::krb5_context,
    data: *mut c_void,
    _name: *const c_char,
    _banner: *const c_char,
    count: c_int,
    prompts: *mut ffi::krb5_prompt,
) -> ffi::krb5_error_code {
    let refused = ffi::KRB5_LIBOS_CANTREADPWD as ffi::krb5_error_code;
    // SAFETY: guaranteed by the caller.
    let answers = unsafe { &mut *data.cast::<Answers>() };
    // SAFETY: the context is the one obtaining the ticket.
    let kinds = unsafe { ffi::krb5_get_prompt_types(context) };
    for rank in 0..usize::try_from(count).unwrap_or(0) {
        // SAFETY: the library passes `count` prompts.
        let prompt = unsafe { &mut *prompts.add(rank) };
        let kind = if kinds.is_null() {
            0
        } else {
            // SAFETY: the library gives one kind per prompt.
            unsafe { *kinds.add(rank) }
        };
        let answer: &[u8] = if kind == ffi::KRB5_PROMPT_TYPE_PASSWORD as ffi::krb5_prompt_type {
            answers.password
        } else if kind == ffi::KRB5_PROMPT_TYPE_PREAUTH as ffi::krb5_prompt_type {
            answers.asked_for_code = true;
            // With several tokens the library first asks which one, in a prompt
            // that hides nothing: the first one.
            if prompt.hidden == 0 {
                b"1"
            } else {
                match &answers.one_time {
                    Some(one_time) => one_time,
                    None => return refused,
                }
            }
        } else {
            // A new password, in answer to an expired one.
            answers.expired = true;
            return refused;
        };
        // SAFETY: the reply of a prompt is a buffer of the library.
        let reply = unsafe { &mut *prompt.reply };
        if answer.len() > reply.length as usize {
            return refused;
        }
        // SAFETY: the buffer holds `reply.length` bytes, at least the answer.
        unsafe {
            ptr::copy_nonoverlapping(answer.as_ptr(), reply.data.cast::<u8>(), answer.len());
        }
        reply.length = answer.len() as _;
    }
    0
}

/// The options of one request, freed when dropped.
struct Options<'a> {
    context: &'a Context,
    options: *mut ffi::krb5_get_init_creds_opt,
}

impl<'a> Options<'a> {
    fn new(context: &'a Context) -> Result<Self, Error> {
        let mut options = ptr::null_mut();
        // SAFETY: the context is alive; the options are written at this address.
        let code = unsafe { ffi::krb5_get_init_creds_opt_alloc(context.0, &mut options) };
        context.check(code)?;
        Ok(Self { context, options })
    }

    /// Where the ticket goes.
    fn store_in(&self, cache: &Handle<'_>) -> Result<(), Error> {
        // SAFETY: the options and the cache belong to this context, and the
        // cache outlives the request.
        let code = unsafe {
            ffi::krb5_get_init_creds_opt_set_out_ccache(self.context.0, self.options, cache.cache)
        };
        self.context.check(code)
    }
}

impl Drop for Options<'_> {
    fn drop(&mut self) {
        // SAFETY: the options are freed once, and no longer used.
        unsafe { ffi::krb5_get_init_creds_opt_free(self.context.0, self.options) };
    }
}

/// A principal of a context, freed when dropped.
struct Principal<'a> {
    context: &'a Context,
    principal: ffi::krb5_principal,
}

impl<'a> Principal<'a> {
    fn parse(context: &'a Context, name: &str) -> Result<Self, Error> {
        let name = c_string(name)?;
        let mut principal = ptr::null_mut();
        // SAFETY: the context is alive and the name ends with a zero.
        let code = unsafe { ffi::krb5_parse_name(context.0, name.as_ptr(), &mut principal) };
        context.check(code)?;
        Ok(Self { context, principal })
    }

    fn realm(&self) -> String {
        // SAFETY: the principal is alive, and holds its realm as a counted
        // string.
        unsafe {
            let realm = &(*self.principal).realm;
            counted(realm.data, realm.length as usize)
        }
    }
}

impl Drop for Principal<'_> {
    fn drop(&mut self) {
        // SAFETY: the principal is freed once, and no longer used.
        unsafe { ffi::krb5_free_principal(self.context.0, self.principal) };
    }
}

/// A password followed by a code, erased once dropped. Made at its length: a
/// buffer that grows leaves behind a copy nothing erases.
fn joined(password: &[u8], code: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut both = Zeroizing::new(Vec::with_capacity(password.len() + code.len()));
    both.extend_from_slice(password);
    both.extend_from_slice(code);
    both
}

fn c_string(text: &str) -> Result<CString, Error> {
    CString::new(text).map_err(|error| Error(error.to_string()))
}

/// A copy of a secret ending with a zero, erased once dropped.
fn terminated(secret: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    if secret.contains(&0) {
        return Err(Error("a secret cannot hold a zero byte".to_owned()));
    }
    let mut copy = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
    copy.extend_from_slice(secret);
    copy.push(0);
    Ok(copy)
}

impl Context {
    /// Obtains the ticket of a realm and keeps it in a cache.
    pub fn login(&mut self, login: &Login) -> Result<Cache, LoginError> {
        let context: &Context = self;
        let principal = Principal::parse(context, login.principal)?;
        let password = terminated(login.password)?;
        let cache = context.receiving(login.cache, &principal)?;
        let options = Options::new(context)?;
        // A forwardable ticket can be delegated to the servers that ask for it.
        // SAFETY: the options are alive.
        unsafe {
            ffi::krb5_get_init_creds_opt_set_forwardable(options.options, 1);
            let renewable = i32::try_from(login.renewable_for.as_secs()).unwrap_or(i32::MAX);
            ffi::krb5_get_init_creds_opt_set_renew_life(options.options, renewable);
        }
        options.store_in(&cache)?;
        // A one-time code travels inside a tunnel an anonymous ticket opens.
        let armor = match login.code {
            Some(_) => Some(context.armor(&principal.realm(), login.anchors)?),
            None => None,
        };
        if let Some(armor) = &armor {
            let name = c_string(&armor.name().ok_or_else(unnamed)?)?;
            // SAFETY: the options are alive; the library copies the name.
            let code = unsafe {
                ffi::krb5_get_init_creds_opt_set_fast_ccache_name(
                    context.0,
                    options.options,
                    name.as_ptr(),
                )
            };
            context.check(code)?;
        }
        let mut answers = Answers {
            one_time: login.code.map(|code| joined(login.password, code)),
            password: login.password,
            asked_for_code: false,
            expired: false,
        };
        let code = context.request(&principal, Some(&password), &options, &mut answers);
        // The anonymous ticket served its purpose.
        if let Some(armor) = armor {
            armor.destroy();
        }
        if code != 0 {
            return Err(context.refusal(code, &answers, login.code.is_some()));
        }
        Ok(cache.read().ok_or_else(unnamed)?)
    }

    /// Sends one request for a ticket, which the options say where to keep.
    fn request(
        &self,
        principal: &Principal<'_>,
        password: Option<&[u8]>,
        options: &Options<'_>,
        answers: &mut Answers<'_>,
    ) -> ffi::krb5_error_code {
        // SAFETY: a structure of integers and pointers, valid when zeroed.
        let mut credentials: ffi::krb5_creds = unsafe { std::mem::zeroed() };
        let password = password.map_or(ptr::null(), |password| password.as_ptr().cast());
        // SAFETY: the context, principal and options are alive; the password
        // ends with a zero; the prompter only receives `answers`, which outlives
        // the call.
        let code = unsafe {
            ffi::krb5_get_init_creds_password(
                self.0,
                &mut credentials,
                principal.principal,
                password,
                Some(prompter),
                ptr::from_mut(answers).cast(),
                0,
                ptr::null(),
                options.options,
            )
        };
        if code == 0 {
            // SAFETY: the content was filled by the call, and is freed once.
            unsafe { ffi::krb5_free_cred_contents(self.0, &mut credentials) };
        }
        code
    }

    /// An anonymous ticket of the realm, kept in memory.
    fn armor(&self, realm: &str, anchors: Option<&str>) -> Result<Handle<'_>, LoginError> {
        let failed = |error: Error| LoginError::NoArmor(error);
        let anonymous = Principal::parse(self, &format!("WELLKNOWN/ANONYMOUS@{realm}"))?;
        let cache = self.new_cache(c"MEMORY")?;
        let options = Options::new(self)?;
        // SAFETY: the options are alive.
        unsafe { ffi::krb5_get_init_creds_opt_set_anonymous(options.options, 1) };
        options.store_in(&cache)?;
        if let Some(anchors) = anchors {
            let anchors = c_string(anchors)?;
            // SAFETY: the options are alive; the library copies both strings.
            let code = unsafe {
                ffi::krb5_get_init_creds_opt_set_pa(
                    self.0,
                    options.options,
                    c"X509_anchors".as_ptr(),
                    anchors.as_ptr(),
                )
            };
            self.check(code).map_err(failed)?;
        }
        let mut answers = Answers {
            one_time: None,
            password: b"",
            asked_for_code: false,
            expired: false,
        };
        let code = self.request(&anonymous, None, &options, &mut answers);
        if code != 0 {
            cache.destroy();
            return Err(match self.refusal(code, &answers, true) {
                LoginError::NoKdc => LoginError::NoKdc,
                LoginError::ClockSkew => LoginError::ClockSkew,
                // Whatever else it is, the tunnel is what failed.
                _ => LoginError::NoArmor(self.error(code)),
            });
        }
        Ok(cache)
    }

    /// Reads why a request was refused.
    fn refusal(
        &self,
        code: ffi::krb5_error_code,
        answers: &Answers<'_>,
        code_given: bool,
    ) -> LoginError {
        let is = |expected: i64| i64::from(code) == expected;
        if answers.expired || is(i64::from(ffi::KRB5KDC_ERR_KEY_EXP)) {
            LoginError::PasswordExpired
        } else if answers.asked_for_code && !code_given {
            LoginError::CodeRequired
        } else if is(i64::from(ffi::KRB5KDC_ERR_PREAUTH_FAILED))
            || is(i64::from(ffi::KRB5_PREAUTH_FAILED))
            || is(i64::from(ffi::KRB5KRB_AP_ERR_BAD_INTEGRITY))
        {
            LoginError::WrongPassword
        } else if is(i64::from(ffi::KRB5KDC_ERR_C_PRINCIPAL_UNKNOWN)) {
            LoginError::UnknownAccount
        } else if is(i64::from(ffi::KRB5KDC_ERR_CLIENT_REVOKED)) {
            LoginError::Revoked
        } else if is(i64::from(ffi::KRB5KRB_AP_ERR_SKEW)) {
            LoginError::ClockSkew
        } else if super::reason(code.cast_unsigned()) == super::Reason::NoKdc {
            LoginError::NoKdc
        } else {
            LoginError::Other(self.error(code))
        }
    }

    /// Renews the ticket of a cache, without any password.
    pub fn renew(&mut self, cache: &str) -> Result<Cache, LoginError> {
        let context: &Context = self;
        let cache = context.resolve(cache)?;
        let mut principal = ptr::null_mut();
        // SAFETY: the cache is open; the principal is written at this address.
        let code = unsafe { ffi::krb5_cc_get_principal(context.0, cache.cache, &mut principal) };
        context.check(code)?;
        let principal = Principal { context, principal };
        // SAFETY: a structure of integers and pointers, valid when zeroed.
        let mut credentials: ffi::krb5_creds = unsafe { std::mem::zeroed() };
        // SAFETY: the context, principal and cache are alive; the library fills
        // the structure.
        let code = unsafe {
            ffi::krb5_get_renewed_creds(
                context.0,
                &mut credentials,
                principal.principal,
                cache.cache,
                ptr::null(),
            )
        };
        if code != 0 {
            let none = Answers {
                one_time: None,
                password: b"",
                asked_for_code: false,
                expired: false,
            };
            return Err(context.refusal(code, &none, false));
        }
        // The renewed ticket replaces what the cache held.
        // SAFETY: the cache and principal are alive.
        let mut code =
            unsafe { ffi::krb5_cc_initialize(context.0, cache.cache, principal.principal) };
        if code == 0 {
            // SAFETY: the credentials were filled by the renewal.
            code = unsafe { ffi::krb5_cc_store_cred(context.0, cache.cache, &mut credentials) };
        }
        // SAFETY: the content is freed once, and no longer used.
        unsafe { ffi::krb5_free_cred_contents(context.0, &mut credentials) };
        context.check(code)?;
        Ok(cache.read().ok_or_else(unnamed)?)
    }

    /// The realm of an account that names none, if the computer designates one.
    pub fn default_realm(&mut self) -> Option<String> {
        let mut realm = ptr::null_mut();
        // SAFETY: the context is alive; the realm is written at this address.
        let code = unsafe { ffi::krb5_get_default_realm(self.0, &mut realm) };
        if code != 0 {
            return None;
        }
        // SAFETY: the library returns a string ending with a zero.
        let copy = unsafe { text(realm) };
        // SAFETY: the realm comes from this context and is freed once.
        unsafe { ffi::krb5_free_default_realm(self.0, realm) };
        copy
    }

    fn resolve(&self, name: &str) -> Result<Handle<'_>, Error> {
        let name = c_string(name)?;
        let mut cache = ptr::null_mut();
        // SAFETY: the context is alive and the name ends with a zero.
        let code = unsafe { ffi::krb5_cc_resolve(self.0, name.as_ptr(), &mut cache) };
        self.check(code)?;
        Ok(Handle {
            context: self,
            cache,
        })
    }

    fn new_cache(&self, kind: &CStr) -> Result<Handle<'_>, Error> {
        let mut cache = ptr::null_mut();
        // SAFETY: the context is alive and the kind ends with a zero.
        let code =
            unsafe { ffi::krb5_cc_new_unique(self.0, kind.as_ptr(), ptr::null(), &mut cache) };
        self.check(code)?;
        Ok(Handle {
            context: self,
            cache,
        })
    }

    /// The cache that receives the ticket of `principal`: the one asked for,
    /// else, as `kinit` does, the one of the computer, or another of its
    /// collection when it holds someone else's tickets. The chosen cache becomes
    /// the primary one of its collection.
    fn receiving(
        &self,
        asked: Option<&str>,
        principal: &Principal<'_>,
    ) -> Result<Handle<'_>, Error> {
        if let Some(name) = asked {
            return self.resolve(name);
        }
        let mut cache = ptr::null_mut();
        // SAFETY: the context is alive; the cache is written at this address.
        let code = unsafe { ffi::krb5_cc_default(self.0, &mut cache) };
        self.check(code)?;
        let usual = Handle {
            context: self,
            cache,
        };
        // SAFETY: the cache is open; its kind is a string of the library.
        let kind = unsafe { ffi::krb5_cc_get_type(self.0, usual.cache) };
        // SAFETY: the kind ends with a zero.
        if unsafe { ffi::krb5_cc_support_switch(self.0, kind) } == 0 {
            return Ok(usual);
        }
        let mut found = ptr::null_mut();
        // SAFETY: the context and principal are alive.
        let code = unsafe { ffi::krb5_cc_cache_match(self.0, principal.principal, &mut found) };
        let chosen = if code == 0 {
            Handle {
                context: self,
                cache: found,
            }
        } else {
            let mut owner = ptr::null_mut();
            // SAFETY: the cache is open; the principal is written at this
            // address.
            let code = unsafe { ffi::krb5_cc_get_principal(self.0, usual.cache, &mut owner) };
            if code != 0 {
                // An empty cache: take it.
                usual
            } else {
                drop(Principal {
                    context: self,
                    principal: owner,
                });
                // SAFETY: the kind is alive as long as the cache it comes from.
                let kind = unsafe { CStr::from_ptr(kind) }.to_owned();
                self.new_cache(&kind)?
            }
        };
        // SAFETY: the cache is open. Failing to make it primary loses nothing.
        let _ = unsafe { ffi::krb5_cc_switch(self.0, chosen.cache) };
        Ok(chosen)
    }
}

impl Handle<'_> {
    /// Removes the cache and what it holds.
    fn destroy(self) {
        let handle = std::mem::ManuallyDrop::new(self);
        // SAFETY: destroying closes the cache, which is not closed again.
        unsafe { ffi::krb5_cc_destroy(handle.context.0, handle.cache) };
    }
}

fn unnamed() -> Error {
    Error("the ticket cache cannot be read back".to_owned())
}

#[cfg(test)]
mod tests {
    use super::joined;

    #[test]
    fn a_code_follows_its_password_in_a_buffer_that_never_grew() {
        let both = joined(b"secret", b"123456");
        assert_eq!(both.as_slice(), b"secret123456");
        assert_eq!(both.capacity(), both.len());
    }
}
