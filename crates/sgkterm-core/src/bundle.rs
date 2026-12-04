// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The environment SGKterm starts itself anew with, before Kerberos reads it.
//!
//! In an application bundle of macOS, the embedded Kerberos was built to look for its plugins and configuration
//! where it was built. In a bundle, the environment of the process points it at
//! the files carried along. Everywhere, what SGKterm holds of the Kerberos
//! configuration is listed before that of the computer. The programs started for
//! the user get back their environment.

use std::path::{Path, PathBuf};

/// Set when the environment was already changed.
const MARKER: &str = "SGKTERM_BUNDLE";
/// Its value in a bundle, where all of [`CHANGED`] are.
const BUNDLE: &str = "1";
/// Its value elsewhere, where only the first is.
const SYSTEM: &str = "krb5";
/// Keeps what a variable held before.
const BEFORE: &str = "SGKTERM_BEFORE_";
/// The variables changed.
const CHANGED: [&str; 4] = [
    "KRB5_CONFIG",
    "GSS_MECH_CONFIG",
    "OPENSSL_CONF",
    "OPENSSL_MODULES",
];

/// The bundle a program runs from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    contents: PathBuf,
}

impl Bundle {
    /// The bundle holding an executable, if it is inside one.
    pub fn of(executable: &Path) -> Option<Self> {
        let programs = executable.parent()?;
        let contents = programs.parent()?;
        let application = contents.parent()?;
        let named = |path: &Path, name: &str| path.file_name().is_some_and(|found| found == name);
        let inside = named(programs, "MacOS")
            && named(contents, "Contents")
            && application.extension().is_some_and(|kind| kind == "app");
        inside.then(|| Self {
            contents: contents.to_path_buf(),
        })
    }

    /// The folder holding the licences of what the bundle carries.
    pub fn licences(&self) -> PathBuf {
        self.contents.join("Resources/Licenses")
    }

    /// The Kerberos configuration naming the plugins of the bundle.
    pub fn configuration(&self) -> String {
        format!(
            "[libdefaults]\n    plugin_base_dir = \"{}\"\n",
            self.contents.join("PlugIns/krb5").display()
        )
    }

    /// The variables to set so that Kerberos reads `plugins`, then what
    /// SGKterm holds (`application`), then the configuration of the computer.
    /// `None` when a path cannot be listed, `inherited` reading the current
    /// environment.
    pub fn environment(
        &self,
        plugins: &Path,
        application: &Path,
        inherited: impl Fn(&str) -> Option<String>,
    ) -> Option<Vec<(String, String)>> {
        // What MIT reads on macOS when nothing is designated.
        let usual = || {
            let home = original(&inherited, "HOME")
                .map(|home| format!("{home}/Library/Preferences/edu.mit.Kerberos:"))
                .unwrap_or_default();
            format!("{home}/Library/Preferences/edu.mit.Kerberos:/etc/krb5.conf")
        };
        let designated = original(&inherited, "KRB5_CONFIG").unwrap_or_else(usual);
        let modules = self.contents.join("Frameworks/ossl-modules");
        let values = [
            format!("{}:{}:{designated}", listed(plugins)?, listed(application)?),
            "/dev/null".to_owned(),
            "/dev/null".to_owned(),
            modules.to_str()?.to_owned(),
        ];
        Some(changed(BUNDLE, CHANGED.into_iter().zip(values), &inherited))
    }
}

/// A path that can be one of a list separated by colons.
fn listed(path: &Path) -> Option<&str> {
    path.to_str().filter(|path| !path.contains(':'))
}

/// What a variable held for the user, whatever an earlier start made of it.
fn original(inherited: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    let touched = match inherited(MARKER).as_deref() {
        Some(SYSTEM) => name == CHANGED[0],
        Some(_) => CHANGED.contains(&name),
        None => false,
    };
    if touched {
        inherited(&format!("{BEFORE}{name}"))
    } else {
        inherited(name)
    }
}

fn changed(
    marker: &str,
    values: impl Iterator<Item = (&'static str, String)>,
    inherited: &impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut set = vec![(MARKER.to_owned(), marker.to_owned())];
    for (name, value) in values {
        if let Some(before) = original(inherited, name) {
            set.push((format!("{BEFORE}{name}"), before));
        }
        set.push((name.to_owned(), value));
    }
    set
}

/// Without a bundle, on a system whose Kerberos is used: only the files it reads
/// change, what SGKterm holds coming first.
pub fn system_environment(
    application: &Path,
    inherited: impl Fn(&str) -> Option<String>,
) -> Option<Vec<(String, String)>> {
    let designated =
        original(&inherited, CHANGED[0]).unwrap_or_else(|| "/etc/krb5.conf".to_owned());
    let value = format!("{}:{designated}", listed(application)?);
    Some(changed(
        SYSTEM,
        std::iter::once((CHANGED[0], value)),
        &inherited,
    ))
}

/// Whether the environment already is the one wanted: starting anew would
/// change nothing.
pub fn is_set(wanted: &[(String, String)], inherited: impl Fn(&str) -> Option<String>) -> bool {
    wanted
        .iter()
        .all(|(name, value)| inherited(name).as_ref() == Some(value))
}

/// Whether the environment was already changed for the bundle.
pub fn entered(inherited: impl Fn(&str) -> Option<String>) -> bool {
    inherited(MARKER).is_some()
}

/// What to change back for a program started for the user: each variable with
/// its former value, or none to remove it.
pub fn restored(inherited: impl Fn(&str) -> Option<String>) -> Vec<(String, Option<String>)> {
    if !entered(&inherited) {
        return Vec::new();
    }
    let mut changes = vec![(MARKER.to_owned(), None)];
    let all = inherited(MARKER).as_deref() != Some(SYSTEM);
    for name in CHANGED
        .into_iter()
        .take(if all { CHANGED.len() } else { 1 })
    {
        let kept = format!("{BEFORE}{name}");
        changes.push((name.to_owned(), inherited(&kept)));
        changes.push((kept, None));
    }
    changes
}
