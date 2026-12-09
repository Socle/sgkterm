// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings and the language the application runs with.

use std::{env, path::PathBuf};

use gpui::Global;
use sgkterm_core::{
    edition::Edition,
    i18n::Language,
    instance,
    journal::Event,
    settings::Settings,
    ssh::{Defaults, KnownHosts, RouteError, SshConfig, agent_socket},
};

use crate::logbook;

/// What the user chose, and what could not be applied.
pub struct Preferences {
    /// The settings.
    pub settings: Settings,
    /// Language of the interface.
    pub language: Language,
    /// A message to show when the settings file was not applied.
    pub problem: Option<String>,
}

impl Global for Preferences {}

/// The edition built: that of the users only when `scripts/package-macos.sh
/// --publish` or the Linux packaging workflow asked for it.
pub const EDITION: Edition = if option_env!("SGKTERM_PUBLISH").is_some() {
    Edition::Published
} else {
    Edition::Trial
};

/// Folder of the files of this edition, when the user has a home.
pub fn folder() -> Option<PathBuf> {
    folder_of(EDITION)
}

/// Folder of the files of an edition.
fn folder_of(edition: Edition) -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let xdg = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    Some(edition.config_dir(env::consts::OS, &home, xdg.as_deref()))
}

/// The folder this edition's files were kept in by mistake, when there is one.
pub fn former_folder() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let xdg = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    EDITION.formerly(env::consts::OS, &home, xdg.as_deref())
}

/// The folder of another version whose files this one may start from, when there
/// is one.
pub fn files_source() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let xdg = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    EDITION
        .source(env::consts::OS, &home, xdg.as_deref())
        .filter(|folder| instance::holds_files(folder))
}

/// Where the destinations connected to lately are kept, when the user has a home.
pub fn recent_file() -> Option<PathBuf> {
    Some(folder()?.join("recent.toml"))
}

/// What a typed destination leaves unsaid, from the environment of the user and
/// their SSH configuration, read anew each time.
pub fn ssh_defaults(settings: &Settings) -> Result<Defaults, RouteError> {
    let mut defaults = plain_defaults(settings);
    let home = &defaults.home;
    defaults.config = SshConfig::load(&home.join(".ssh/config"), home)
        .map_err(|error| RouteError::Unreadable(error.to_string()))?;
    Ok(defaults)
}

/// The same without the SSH configuration.
pub fn plain_defaults(settings: &Settings) -> Defaults {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    // The agent of the settings comes before the one the application inherited:
    // opened from the Dock, that is the agent of the system, not of a terminal.
    let agent = match settings
        .ssh_agent
        .as_deref()
        .filter(|agent| !agent.is_empty())
    {
        Some(written) => agent_socket(written, &home),
        None => env::var_os("SSH_AUTH_SOCK").map(PathBuf::from),
    };
    Defaults {
        user: env::var("USER").unwrap_or_default(),
        agent,
        home,
        config: Default::default(),
        delegation: settings.ticket_delegation.into(),
        directory: Default::default(),
        directory_user: None,
        catalog: Default::default(),
    }
}

/// Where server keys are recorded, when the user has a home.
pub fn known_hosts() -> Option<KnownHosts> {
    let home = PathBuf::from(env::var_os("HOME")?);
    Some(KnownHosts::standard(&home, &folder()?))
}

impl Preferences {
    /// Reads the settings file and the language of the system.
    pub fn load() -> Self {
        let loaded = folder()
            .map(|folder| Settings::load(&folder.join("settings.toml")))
            .unwrap_or_else(|| Ok(Settings::default()));
        let (settings, error) = match loaded {
            Ok(settings) => (settings, None),
            Err(error) => {
                logbook::note(&Event::FileRefused {
                    file: "settings.toml",
                });
                (Settings::default(), Some(error))
            }
        };
        let language = settings.language.unwrap_or_else(|| {
            Language::from_locale(&sys_locale::get_locale().unwrap_or_default())
        });
        Self {
            settings,
            language,
            problem: error.map(|error| language.invalid_settings(&error.to_string())),
        }
    }
}
