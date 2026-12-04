// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading a directory over LDAP, authenticated and encrypted by the Kerberos
//! ticket of the user.

use std::{fmt, time::Duration};

use ldap3::{
    Ldap, LdapConnAsync, LdapConnSettings, Scope, SearchEntry,
    adapters::{Adapter, EntriesOnly, PagedResults},
    controls::RawControl,
    ldap_escape,
};
use sgkterm_krb5::ThreadCache;

use super::{
    DirectoryKind, Entry, Part, Records,
    evaluate::{bare_sides, rights_cover},
    recognise,
};
use crate::ssh::printable;

/// Time allowed to reach the directory.
const CONNECT: Duration = Duration::from_secs(10);
/// Time allowed to each request.
const ANSWER: Duration = Duration::from_secs(60);
/// Entries asked for at a time: directories refuse to give them all at once.
const PAGE: i32 = 500;

/// A directory server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    /// Its full name, which Kerberos knows it by.
    pub name: String,
    /// Where to reach it, instead of at its name.
    pub address: Option<String>,
    /// Its LDAP port.
    pub port: u16,
}

impl Directory {
    /// A directory reached at its name, on the usual port.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            address: None,
            port: 389,
        }
    }
}

/// Why a directory could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryError {
    /// No directory is known for the realm.
    NotFound {
        /// The realm.
        realm: String,
    },
    /// The server cannot be reached.
    Unreachable {
        /// The server.
        server: String,
        /// What went wrong.
        reason: String,
    },
    /// The server did not accept the ticket, or could not prove who it is.
    Refused {
        /// The server.
        server: String,
        /// What went wrong.
        reason: String,
    },
    /// The server is a directory of a kind SGKterm does not read.
    Unsupported {
        /// The server.
        server: String,
    },
    /// The conversation broke.
    Failed {
        /// The server.
        server: String,
        /// What went wrong.
        reason: String,
    },
}

impl fmt::Display for DirectoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { realm } => write!(formatter, "no directory for {realm}"),
            Self::Unreachable { server, reason }
            | Self::Refused { server, reason }
            | Self::Failed { server, reason } => write!(formatter, "{server}: {reason}"),
            Self::Unsupported { server } => {
                write!(formatter, "{server}: unsupported directory")
            }
        }
    }
}

impl std::error::Error for DirectoryError {}

/// Reads what a FreeIPA directory tells the user of `principal`, with the
/// tickets of `cache`, or of the cache the computer designates. Blocks while it
/// does.
pub fn read(
    directory: &Directory,
    principal: &str,
    cache: Option<&str>,
) -> Result<Records, DirectoryError> {
    let kind = Some(DirectoryKind::FreeIpa);
    read_any(directory, principal, cache, kind).map(|(_, records)| records)
}

/// As [`read`], for a directory of any kind SGKterm reads: of the one `chosen`,
/// or else of the one the directory shows itself to be.
pub(super) fn read_any(
    directory: &Directory,
    principal: &str,
    cache: Option<&str>,
    chosen: Option<DirectoryKind>,
) -> Result<(DirectoryKind, Records), DirectoryError> {
    on_ticket(&directory.name, cache, fetch(directory, principal, chosen))
}

async fn fetch(
    directory: &Directory,
    principal: &str,
    chosen: Option<DirectoryKind>,
) -> Result<(DirectoryKind, Records), DirectoryError> {
    let server = directory.name.clone();
    let reason = |error: &dyn fmt::Display| printable(&error.to_string());
    let mut ldap = bound(directory).await?;

    let failed = |error: ldap3::LdapError| DirectoryError::Failed {
        server: server.clone(),
        reason: reason(&error),
    };
    let (root, base) = root(&mut ldap, principal).await.map_err(failed)?;
    let kind = match chosen {
        Some(kind) => kind,
        None => {
            let accounts = holds(&mut ldap, &format!("cn=accounts,{base}"))
                .await
                .map_err(failed)?;
            recognise(&root, accounts).ok_or_else(|| DirectoryError::Unsupported {
                server: server.clone(),
            })?
        }
    };
    let mut records = Records::default();
    if kind == DirectoryKind::ActiveDirectory {
        let (entries, whole) = search(
            &mut ldap,
            &base,
            "(objectCategory=computer)",
            &[
                "dNSHostName",
                "operatingSystem",
                "userAccountControl",
                "memberOf",
            ],
        )
        .await
        .map_err(failed)?;
        if !whole {
            records.cut.push(Part::Hosts);
        }
        records.hosts = entries;
        let _ = ldap.unbind().await;
        return Ok((kind, records));
    }
    let account = principal.split('@').next().unwrap_or(principal);
    let user = format!(
        "(&(objectClass=posixAccount)(uid={}))",
        ldap_escape(account)
    );
    let hbac = format!("cn=hbac,{base}");
    for (part, root, filter, attributes) in [
        (
            Part::User,
            format!("cn=users,cn=accounts,{base}"),
            user.as_str(),
            &["uid", "memberOf"][..],
        ),
        (
            Part::Hosts,
            format!("cn=computers,cn=accounts,{base}"),
            "(objectClass=ipaHost)",
            &["fqdn", "memberOf", "ipaSshPubKey"],
        ),
        (
            Part::HostGroups,
            format!("cn=hostgroups,cn=accounts,{base}"),
            "(objectClass=ipaHostGroup)",
            &["cn", "member", "memberOf"],
        ),
        (
            Part::Rules,
            hbac.clone(),
            "(objectClass=ipaHBACRule)",
            &[
                "cn",
                "ipaEnabledFlag",
                "accessRuleType",
                "userCategory",
                "hostCategory",
                "serviceCategory",
                "memberUser",
                "memberHost",
                "memberService",
            ],
        ),
        (
            Part::Services,
            format!("cn=hbacservices,{hbac}"),
            "(objectClass=ipaHBACService)",
            &["cn", "memberOf"],
        ),
        (
            Part::ServiceGroups,
            format!("cn=hbacservicegroups,{hbac}"),
            "(objectClass=ipaHBACServiceGroup)",
            &["cn", "member"],
        ),
    ] {
        let (entries, whole) = search(&mut ldap, &root, filter, attributes)
            .await
            .map_err(failed)?;
        if !whole {
            records.cut.push(part);
        }
        match part {
            Part::User => records.user = entries.into_iter().next(),
            Part::Hosts => records.hosts = entries,
            Part::HostGroups => records.host_groups = entries,
            Part::Rules => records.rules = entries,
            Part::Services => records.services = entries,
            Part::ServiceGroups => records.service_groups = entries,
        }
    }
    // A side of a rule that shows nothing is empty, or hidden: the directory
    // tells which.
    if let Some(user) = records.user.as_ref().map(|user| user.dn.clone()) {
        for (rule, side) in bare_sides(&records) {
            let read = may_read(&mut ldap, &user, &rule, &side.attributes())
                .await
                .map_err(failed)?;
            if read {
                records.empty.insert((rule, side));
            }
        }
    }
    // Nothing depends on the goodbye.
    let _ = ldap.unbind().await;
    Ok((kind, records))
}

/// The certificates of the authorities a directory publishes, in DER, with the
/// tickets of `cache`: those of `FreeIPA`, or else of Active Directory. Blocks
/// while it does.
pub(super) fn read_authorities(
    directory: &Directory,
    principal: &str,
    cache: Option<&str>,
) -> Result<Vec<Vec<u8>>, DirectoryError> {
    on_ticket(&directory.name, cache, authorities_of(directory, principal))
}

/// The most certificates taken from a directory.
const AUTHORITIES: usize = 32;

async fn authorities_of(
    directory: &Directory,
    principal: &str,
) -> Result<Vec<Vec<u8>>, DirectoryError> {
    let mut ldap = bound(directory).await?;
    let failed = |error: ldap3::LdapError| DirectoryError::Failed {
        server: directory.name.clone(),
        reason: printable(&error.to_string()),
    };
    let (root, base) = root(&mut ldap, principal).await.map_err(failed)?;
    let mut places = vec![format!("cn=certificates,cn=ipa,cn=etc,{base}")];
    if let Some(configuration) = root.first("configurationNamingContext") {
        places.push(format!(
            "CN=Certification Authorities,CN=Public Key Services,CN=Services,{configuration}"
        ));
    }
    let mut found: Vec<Vec<u8>> = Vec::new();
    for place in places {
        let answer = ldap
            .with_timeout(ANSWER)
            .search(
                &place,
                Scope::Subtree,
                "(objectClass=*)",
                ["cACertificate;binary", "cACertificate"],
            )
            .await
            .map_err(failed)?;
        // A place that does not exist says so in its result.
        let Ok((entries, _)) = answer.success() else {
            continue;
        };
        for entry in entries {
            let entry = SearchEntry::construct(entry);
            let named = |name: &str| name.to_ascii_lowercase().starts_with("cacertificate");
            let binary = entry
                .bin_attrs
                .into_iter()
                .filter(|(name, _)| named(name))
                .flat_map(|(_, values)| values);
            // Bytes that happen to be text are given apart.
            let textual = entry
                .attrs
                .into_iter()
                .filter(|(name, _)| named(name))
                .flat_map(|(_, values)| values.into_iter().map(String::into_bytes));
            for certificate in binary.chain(textual) {
                if found.len() < AUTHORITIES && !found.contains(&certificate) {
                    found.push(certificate);
                }
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    // Nothing depends on the goodbye.
    let _ = ldap.unbind().await;
    Ok(found)
}

/// Runs an exchange with a directory, on one thread, with the tickets chosen.
fn on_ticket<T>(
    server: &str,
    cache: Option<&str>,
    exchange: impl Future<Output = Result<T, DirectoryError>>,
) -> Result<T, DirectoryError> {
    let failed = |reason: String| DirectoryError::Failed {
        server: server.to_owned(),
        reason: printable(&reason),
    };
    // The whole exchange stays on this thread, which the choice of cache is for.
    let _cache = ThreadCache::set(cache).map_err(|error| failed(error.to_string()))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| failed(error.to_string()))?;
    runtime.block_on(exchange)
}

/// A connection to a directory, mutually authenticated and encrypted.
async fn bound(directory: &Directory) -> Result<Ldap, DirectoryError> {
    let server = directory.name.clone();
    let reason = |error: &dyn fmt::Display| printable(&error.to_string());
    let address = directory.address.as_ref().unwrap_or(&directory.name);
    let url = if address.contains(':') {
        format!("ldap://[{address}]:{}", directory.port)
    } else {
        format!("ldap://{address}:{}", directory.port)
    };
    let settings = LdapConnSettings::new().set_conn_timeout(CONNECT);
    let (connection, mut ldap) =
        LdapConnAsync::with_settings(settings, &url)
            .await
            .map_err(|error| DirectoryError::Unreachable {
                server: server.clone(),
                reason: reason(&error),
            })?;
    ldap3::drive!(connection);

    // Mutual authentication, then everything travels encrypted.
    let refused = |error: ldap3::LdapError| DirectoryError::Refused {
        server: server.clone(),
        reason: reason(&error),
    };
    ldap.with_timeout(ANSWER)
        .sasl_gssapi_bind(&directory.name)
        .await
        .map_err(refused)?
        .success()
        .map_err(refused)?;
    Ok(ldap)
}

/// The control of 389 Directory Server, the server of FreeIPA, that asks what an
/// account may read of an entry, even of attributes the entry lacks.
const EFFECTIVE_RIGHTS: &str = "1.3.6.1.4.1.42.2.27.9.5.2";

/// Whether the directory says that `user` may read all these attributes of an
/// entry; not when it does not say.
async fn may_read(
    ldap: &mut Ldap,
    user: &str,
    entry: &str,
    attributes: &[&str],
) -> Result<bool, ldap3::LdapError> {
    let control = RawControl {
        ctype: EFFECTIVE_RIGHTS.to_owned(),
        crit: true,
        val: Some(format!("dn:{user}").into_bytes()),
    };
    let found = ldap
        .with_timeout(ANSWER)
        .with_controls(control)
        .search(entry, Scope::Base, "(objectClass=*)", attributes.to_vec())
        .await?;
    // A server that cannot tell says so in its result.
    Ok(found.success().is_ok_and(|(entries, _)| {
        entries.into_iter().next().is_some_and(|found| {
            let found = read_entry(SearchEntry::construct(found));
            rights_cover(found.values("attributeLevelRights"), attributes)
        })
    }))
}

/// What the directory says of itself, and where its entries start: what it
/// announces, or what the realm suggests.
async fn root(ldap: &mut Ldap, principal: &str) -> Result<(Entry, String), ldap3::LdapError> {
    let (entries, _) = ldap
        .with_timeout(ANSWER)
        .search(
            "",
            Scope::Base,
            "(objectClass=*)",
            [
                "defaultNamingContext",
                "namingContexts",
                "supportedCapabilities",
                "configurationNamingContext",
            ],
        )
        .await?
        .success()?;
    let root = entries.into_iter().next().map_or_else(
        || Entry::new(String::new(), []),
        |entry| read_entry(SearchEntry::construct(entry)),
    );
    let announced = root
        .first("defaultNamingContext")
        .or_else(|| {
            let contexts = root.values("namingContexts");
            contexts
                .iter()
                .find(|context| context.to_ascii_lowercase().starts_with("dc="))
                .map(String::as_str)
        })
        .map(str::to_owned);
    let base = announced.unwrap_or_else(|| {
        let realm = principal.rsplit('@').next().unwrap_or_default();
        realm
            .split('.')
            .map(|part| format!("dc={}", part.to_ascii_lowercase()))
            .collect::<Vec<_>>()
            .join(",")
    });
    Ok((root, base))
}

/// Whether the directory shows an entry of this name.
async fn holds(ldap: &mut Ldap, dn: &str) -> Result<bool, ldap3::LdapError> {
    let found = ldap
        .with_timeout(ANSWER)
        .search(dn, Scope::Base, "(objectClass=*)", ["1.1"])
        .await?;
    // A server that knows no such entry says so in its result.
    Ok(found
        .success()
        .is_ok_and(|(entries, _)| !entries.is_empty()))
}

fn read_entry(entry: SearchEntry) -> Entry {
    let values = entry
        .attrs
        .into_iter()
        .flat_map(|(name, values)| values.into_iter().map(move |value| (name.clone(), value)));
    Entry::new(entry.dn, values)
}

/// The entries under `root` matching a filter, and whether the server gave them
/// all.
async fn search(
    ldap: &mut Ldap,
    root: &str,
    filter: &str,
    attributes: &[&str],
) -> Result<(Vec<Entry>, bool), ldap3::LdapError> {
    let adapters: Vec<Box<dyn Adapter<_, _>>> = vec![
        Box::new(EntriesOnly::new()),
        Box::new(PagedResults::new(PAGE)),
    ];
    let mut stream = ldap
        .with_timeout(ANSWER)
        .streaming_search_with(adapters, root, Scope::Subtree, filter, attributes.to_vec())
        .await?;
    let mut entries = Vec::new();
    while let Some(entry) = stream.next().await? {
        entries.push(read_entry(SearchEntry::construct(entry)));
    }
    // A limit reached, or a subtree refused, shows in the final result.
    let whole = stream.finish().await.rc == 0;
    Ok((entries, whole))
}
