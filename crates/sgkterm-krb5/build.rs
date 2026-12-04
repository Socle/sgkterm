// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Declares the functions of MIT Kerberos SGKterm calls, and links to them: the
//! embedded build on macOS, the libraries of the system elsewhere.

use std::{env, path::PathBuf};

const FUNCTIONS: &str = "krb5_(init_context|free_context|get_error_message|free_error_message\
|cc_set_default_name|cc_get_full_name|cc_get_principal|cc_close|cc_start_seq_get\
|cc_next_cred|cc_end_seq_get|cccol_cursor_new|cccol_cursor_next|cccol_cursor_free\
|unparse_name|free_unparsed_name|free_principal|free_cred_contents|free_string\
|parse_name|principal_compare|get_default_realm|free_default_realm\
|get_init_creds_password|get_init_creds_opt_alloc|get_init_creds_opt_free\
|get_init_creds_opt_set_forwardable|get_init_creds_opt_set_renew_life\
|get_init_creds_opt_set_anonymous|get_init_creds_opt_set_out_ccache\
|get_init_creds_opt_set_fast_ccache_name|get_init_creds_opt_set_pa|get_prompt_types\
|get_renewed_creds|cc_resolve|cc_default|cc_initialize|cc_store_cred|cc_new_unique\
|cc_cache_match|cc_support_switch|cc_switch|cc_get_type|cc_destroy\
|get_profile)\
|profile_(init_path|get_values|free_list|release)\
|gss_krb5_ccache_name";

/// The error codes telling apart why a ticket could not be had.
const CODES: &str = "KRB5_(FCC_NOFILE|CC_NOTFOUND|KDC_UNREACH|REALM_CANT_RESOLVE|REALM_UNKNOWN\
|ERR_HOST_REALM_UNKNOWN|LIBOS_CANTREADPWD|PREAUTH_FAILED|PROMPT_TYPE_[A-Z_]+)\
|KRB5KRB_AP_ERR_(TKT_EXPIRED|BAD_INTEGRITY|SKEW)|KRB5KDC_ERR_(S_PRINCIPAL_UNKNOWN\
|C_PRINCIPAL_UNKNOWN|PREAUTH_FAILED|KEY_EXP|CLIENT_REVOKED)";

fn main() {
    println!("cargo:rerun-if-env-changed=SGKTERM_KRB5_PREFIX");
    let mut bindings = bindgen::Builder::default()
        .header_contents(
            "kerberos.h",
            "#include <krb5.h>\n#include <profile.h>\n#include <gssapi/gssapi_krb5.h>\n",
        )
        .allowlist_function(FUNCTIONS)
        .allowlist_var(CODES)
        .layout_tests(false);

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // The libraries of macOS have the same names: without the embedded
        // build, they would be taken in silence.
        let prefix = env::var_os("SGKTERM_KRB5_PREFIX")
            .map(PathBuf::from)
            .filter(|prefix| prefix.join("lib/libkrb5.dylib").is_file())
            .unwrap_or_else(|| panic!("run scripts/build-kerberos.sh first"));
        let library = prefix.join("lib/libkrb5.dylib");
        println!("cargo:rerun-if-changed={}", library.display());
        println!(
            "cargo:rustc-link-search=native={}",
            prefix.join("lib").display()
        );
        bindings = bindings.clang_arg(format!("-I{}", prefix.join("include").display()));
    }
    println!("cargo:rustc-link-lib=dylib=gssapi_krb5");
    println!("cargo:rustc-link-lib=dylib=krb5");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo gives OUT_DIR"));
    bindings
        .generate()
        .expect("the headers of MIT Kerberos (libkrb5-dev on Debian)")
        .write_to_file(out.join("bindings.rs"))
        .expect("OUT_DIR can be written");
}
