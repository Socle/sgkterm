// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! SGKterm domain logic.
//!
//! This crate never depends on a user interface, so that a future mobile
//! application can reuse it. `scripts/check-core-deps.sh` enforces it.

mod files;
mod selection;
mod server_address;

pub mod agent;
pub mod arrangement;
pub mod bar;
pub mod browser;
pub mod bundle;
pub mod command_end;
pub mod diagnosis;
pub mod dialog;
pub mod discovery;
pub mod edit;
pub mod edition;
pub mod file_list;
pub mod file_sync;
pub mod fonts;
pub mod frame;
pub mod geometry;
pub mod group_run;
pub mod highlight;
pub mod i18n;
pub mod import;
pub mod input;
pub mod instance;
pub mod inventory;
pub mod journal;
pub mod kerberos;
pub mod kerberos_config;
pub mod key_files;
pub mod links;
pub mod mcp;
pub mod menu;
pub mod openings;
pub mod origin;
pub mod package_update;
pub mod palette;
pub mod pane_choice;
pub mod panel;
pub mod password_prompt;
pub mod patterns;
pub mod placement;
pub mod recent;
pub mod recording;
pub mod scrollbar;
pub mod search;
pub mod session;
pub mod settings;
pub mod settings_page;
pub mod sftp;
pub mod shell_marks;
pub mod shortcut_list;
pub mod shortcuts;
pub mod side;
pub mod snippet_list;
pub mod snippets;
pub mod ssh;
pub mod summary;
pub mod sync;
pub mod tabs;
pub mod terminal;
pub mod text_area;
pub mod text_edit;
pub mod theme;
pub mod themes;
pub mod ticket;
pub mod tmux;
pub mod transfers;
pub mod tunnel_list;
pub mod tunnels;
pub mod unseen;
pub mod updates;
pub mod vault;
pub mod workspaces;

pub use server_address::{AddressError, ServerAddress};
