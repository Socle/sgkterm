// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The editions of the application, which keep their files apart: the one
//! published, and the builds made to try changes.

use std::path::{Path, PathBuf};

/// An edition of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// The one given to its users.
    Published,
    /// One built to be tried, which must not touch the files of the other.
    Trial,
}

impl Edition {
    /// Its name, which no language translates.
    pub fn name(self) -> &'static str {
        match self {
            Self::Published => "SGKterm",
            Self::Trial => "SGKterm Dev",
        }
    }

    /// What the system knows it by: macOS its bundle, a Linux desktop its
    /// windows.
    pub fn identifier(self) -> &'static str {
        match self {
            Self::Published => "com.sgkterm.desktop",
            Self::Trial => "com.sgkterm.desktop.dev",
        }
    }

    /// Its name where names are in lower case and hold no space.
    fn slug(self) -> &'static str {
        match self {
            Self::Published => "sgkterm",
            Self::Trial => "sgkterm-dev",
        }
    }

    /// The folder of its files on `os`, from the home of the user and, on Linux,
    /// from `XDG_CONFIG_HOME`.
    pub fn config_dir(self, os: &str, home: &Path, xdg_config_home: Option<&Path>) -> PathBuf {
        if os == "macos" {
            return home.join("Library/Application Support").join(self.name());
        }
        xdg_config_home
            .filter(|path| path.is_absolute())
            .map_or_else(|| home.join(".config"), Path::to_path_buf)
            .join(self.slug())
    }

    /// The folder a new folder of this edition may start from: for a build made
    /// to be tried, that of the published application.
    pub fn source(self, os: &str, home: &Path, xdg_config_home: Option<&Path>) -> Option<PathBuf> {
        match self {
            Self::Published => None,
            Self::Trial => Some(Self::Published.config_dir(os, home, xdg_config_home)),
        }
    }

    /// The folder this edition's files were kept in by mistake, to be taken
    /// over: the Linux packages of 0.1.0 were built as a build made to be tried.
    pub fn formerly(
        self,
        os: &str,
        home: &Path,
        xdg_config_home: Option<&Path>,
    ) -> Option<PathBuf> {
        (self == Self::Published && os == "linux")
            .then(|| Self::Trial.config_dir(os, home, xdg_config_home))
    }

    /// The folder of its log on `os`, from the home of the user and, on Linux,
    /// from `XDG_STATE_HOME`.
    pub fn log_dir(self, os: &str, home: &Path, xdg_state_home: Option<&Path>) -> PathBuf {
        if os == "macos" {
            return home.join("Library/Logs").join(self.name());
        }
        xdg_state_home
            .filter(|path| path.is_absolute())
            .map_or_else(|| home.join(".local/state"), Path::to_path_buf)
            .join(self.slug())
    }
}
