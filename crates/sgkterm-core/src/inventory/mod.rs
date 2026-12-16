// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inventory: the servers a directory announces, those the user adds, and
//! the order the user puts them in.

mod catalog;
mod discovered;
mod identity;
mod organisation;
mod query;
mod settings;

pub(crate) use settings::{is_agent, variables};

pub use catalog::{
    Alert, AlertLabel, Catalog, Effective, Entry, Group, Inherited, JumpError, Source, Sudo,
};
pub(crate) use catalog::{folder_place, identity_place, server_place};
pub use discovered::{Changes, DirectorySettings, Inventory, InventoryServer, Schedule};
pub use identity::{Applied, Identity, IdentityError, IdentityScope, Known};
pub use organisation::exchange::{Bundle, DirectoryServers, Import, Imported, Selection};
pub(crate) use organisation::is_tag;
pub use organisation::{
    Criterion, Duplicate, FilingRule, Folder, LoadError, ManualServer, NewServer, Note,
    Organisation, OrganisationError, SmartView, SudoScope, TagRule, check_identity,
};
pub use query::Query;
pub(crate) use query::{folder_term, searched};
pub use settings::{AlertColour, FolderId, Jump, MethodGroup, ServerId, ServerSettings};
