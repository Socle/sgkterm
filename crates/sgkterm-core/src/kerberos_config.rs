// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Kerberos configuration written in SGKterm: a free text and the
//! certificates of the realm, kept in `kerberos.toml`, which can travel between
//! computers. Each computer keeps apart what it accepted
//! (`kerberos-device.toml`) and produces from both the file the library reads,
//! where `@cert:name` stands for the file of a certificate.

use std::{
    collections::BTreeSet,
    fmt, fs,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use data_encoding::{BASE64, HEXLOWER};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::files;

/// The file holding the text and the certificates.
pub const SHARED: &str = "kerberos.toml";
/// What this computer chose and accepted.
const DEVICE: &str = "kerberos-device.toml";
/// What stands, in the text, for the file of a certificate.
pub const MARKER: &str = "@cert:";
const LARGEST_TEXT: usize = 64 * 1024;
const LARGEST_CERTIFICATES: usize = 1024 * 1024;
const LONGEST_LINE: usize = 2_000;
const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// What a certificate is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// An authority that is trusted.
    Anchor,
    /// An authority between an anchor and the server.
    Intermediate,
}

/// A certificate of the realm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    /// What the text calls it.
    pub name: String,
    /// What it is used for.
    pub role: Role,
    /// The certificate itself.
    pub pem: String,
}

impl Certificate {
    /// The SHA-256 of what it holds, to compare with the one expected.
    pub fn fingerprint(&self) -> String {
        let held = decode(&self.pem).unwrap_or_default();
        let digits: Vec<String> = Sha256::digest(held)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        digits.join(":")
    }
}

/// Why a configuration or a certificate cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Larger than any configuration needs.
    TooLarge,
    /// That line, counted from 1, is too long.
    LineTooLong(usize),
    /// That line would load a library in the place of the file.
    Module(usize),
    /// A certificate cannot be called so.
    BadName(String),
    /// Two certificates are called so.
    Twice(String),
    /// Neither PEM nor DER certificates.
    NotACertificate,
    /// A private key is there, which has nothing to do here.
    PrivateKey,
    /// The text names a certificate that is not there.
    UnknownMarker(String),
    /// The library cannot read the text.
    Unreadable(String),
    /// The file kept is not as SGKterm writes it.
    Damaged,
    /// What was shown is not what is there now.
    Changed,
    /// The certificate does not have the fingerprint expected.
    Mismatch,
    /// A file could not be read or written.
    File(String),
    /// A server could not be asked, or did not answer as expected.
    Server(String),
    /// Not the name of a server.
    ServerName,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for Problem {}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::File(error.to_string())
    }
}

/// What a text may do beyond configuring Kerberos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Warning {
    /// It reads other files, which are not looked at.
    Includes,
    /// It loads code.
    Plugins,
    /// It names a file of this computer, which will not follow elsewhere.
    LocalFile,
    /// It moves the ticket where programs not reading the text do not look.
    TicketCache,
}

/// The text and the certificates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Configuration {
    /// Written as `krb5.conf` is.
    pub text: String,
    /// The certificates the text may name.
    pub certificates: Vec<Certificate>,
}

/// A beginning to complete, for the usual kinds of realm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    /// A `FreeIPA` realm.
    Ipa,
    /// An Active Directory domain.
    ActiveDirectory,
}

impl Template {
    fn text(self) -> &'static str {
        match self {
            Self::Ipa => {
                "[libdefaults]\n    default_realm = EXAMPLE.TEST\n\n[realms]\n    \
                 EXAMPLE.TEST = {\n        kdc = ipa.example.test\n        \
                 # pkinit_anchors = @cert:ca\n    }\n\n[domain_realm]\n    \
                 .example.test = EXAMPLE.TEST\n"
            }
            Self::ActiveDirectory => {
                "[libdefaults]\n    default_realm = EXAMPLE.TEST\n    \
                 dns_lookup_kdc = true\n\n[domain_realm]\n    \
                 .example.test = EXAMPLE.TEST\n"
            }
        }
    }
}

/// The lines that are not comments, trimmed.
fn said(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(rank, line)| (rank + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with(['#', ';']))
}

impl Configuration {
    /// Reads what [`Self::to_toml`] wrote.
    pub fn parse(content: &str) -> Result<Self, Problem> {
        toml::from_str(content).map_err(|_| Problem::Damaged)
    }

    /// As it is kept.
    pub fn to_toml(&self) -> String {
        // Strings and a list of strings: nothing that cannot be written.
        toml::to_string(self).unwrap_or_default()
    }

    /// Whether nothing was written.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.certificates.is_empty()
    }

    /// Changes with anything it holds.
    pub fn revision(&self) -> String {
        HEXLOWER.encode(&Sha256::digest(self.to_toml()))
    }

    /// Whether it can be used, and what to warn of.
    pub fn check(&self) -> Result<Vec<Warning>, Problem> {
        let certificates: usize = self.certificates.iter().map(|held| held.pem.len()).sum();
        if self.text.len() > LARGEST_TEXT || certificates > LARGEST_CERTIFICATES {
            return Err(Problem::TooLarge);
        }
        if let Some(rank) = self.text.lines().position(|line| line.len() > LONGEST_LINE) {
            return Err(Problem::LineTooLong(rank + 1));
        }
        // Only the head of the file may name a module.
        if let Some((rank, line)) = said(&self.text).next()
            && line.split_whitespace().next() == Some("module")
        {
            return Err(Problem::Module(rank));
        }
        let mut names = BTreeSet::new();
        for held in &self.certificates {
            let name = &held.name;
            let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if name.is_empty() || !name.chars().all(allowed) {
                return Err(Problem::BadName(name.clone()));
            }
            // Two names alike but for the case would share a file on macOS.
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(Problem::Twice(name.clone()));
            }
            // What was received is as little trusted as a chosen file.
            if certificates_of(held.pem.as_bytes())?.len() != 1 {
                return Err(Problem::NotACertificate);
            }
        }
        let mut warnings = BTreeSet::new();
        for (_, line) in said(&self.text) {
            let first = line.split_whitespace().next().unwrap_or_default();
            if first == "include" || first == "includedir" {
                warnings.insert(Warning::Includes);
            }
            if line.starts_with("[plugins]")
                || line.starts_with("plugin_base_dir")
                || line.contains("PKCS11:")
                || first == "module"
            {
                warnings.insert(Warning::Plugins);
            }
            // The cache is a file of each computer's own: said apart.
            if line.starts_with("default_ccache_name") {
                warnings.insert(Warning::TicketCache);
            } else if line.contains("FILE:") || line.contains("DIR:") {
                warnings.insert(Warning::LocalFile);
            }
        }
        Ok(warnings.into_iter().collect())
    }

    /// Whether it calls for a warning that `shown` did not.
    pub fn warns_more_than(&self, shown: &Self) -> bool {
        let told = shown.check().unwrap_or_default();
        self.check()
            .is_ok_and(|warnings| warnings.iter().any(|warning| !told.contains(warning)))
    }

    /// Adds a template after what is written.
    pub fn insert(&mut self, template: Template) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.text.push_str(template.text());
    }

    /// As [`add`](Self::add), for certificates each given apart.
    pub fn add_each(
        &mut self,
        name: &str,
        role: Role,
        certificates: &[Vec<u8>],
        expected: &str,
    ) -> Result<(), Problem> {
        let mut together = String::new();
        for bytes in certificates {
            for pem in certificates_of(bytes)? {
                together.push_str(&pem);
                together.push('\n');
            }
        }
        let name = if name.is_empty() { "ca" } else { name };
        self.add(name, role, together.as_bytes(), expected)
    }

    /// Adds the certificates of a file, under `name`, then `name-2` and so on.
    /// Those already held are left as they are; with a fingerprint `expected`,
    /// one of them must have it.
    pub fn add(
        &mut self,
        name: &str,
        role: Role,
        bytes: &[u8],
        expected: &str,
    ) -> Result<(), Problem> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if name.is_empty() || !name.chars().all(allowed) {
            return Err(Problem::BadName(name.to_owned()));
        }
        let found: Vec<Certificate> = certificates_of(bytes)?
            .into_iter()
            .map(|pem| Certificate {
                name: String::new(),
                role,
                pem,
            })
            .collect();
        let digits = |text: &str| -> String {
            text.chars()
                .filter(char::is_ascii_hexdigit)
                .map(|c| c.to_ascii_uppercase())
                .collect()
        };
        let expected = digits(expected);
        if !expected.is_empty()
            && !found
                .iter()
                .any(|held| digits(&held.fingerprint()) == expected)
        {
            return Err(Problem::Mismatch);
        }
        for mut new in found {
            if self.certificates.iter().any(|held| held.pem == new.pem) {
                continue;
            }
            let taken = |name: &str| {
                self.certificates
                    .iter()
                    .any(|held| held.name.eq_ignore_ascii_case(name))
            };
            new.name = std::iter::once(name.to_owned())
                .chain((2..).map(|rank| format!("{name}-{rank}")))
                .find(|name| !taken(name))
                .unwrap_or_default();
            self.certificates.push(new);
        }
        Ok(())
    }

    /// The text with each marker replaced by the file of its certificate, in
    /// `folder`.
    pub fn resolve(&self, folder: &Path) -> Result<String, Problem> {
        let mut parts = self.text.split(MARKER);
        let mut resolved = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let end = part
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(part.len());
            let (name, rest) = part.split_at(end);
            if !self.certificates.iter().any(|held| held.name == name) {
                return Err(Problem::UnknownMarker(name.to_owned()));
            }
            let file = folder.join(format!("{name}.pem"));
            resolved.push_str("FILE:");
            resolved.push_str(&file.to_string_lossy());
            resolved.push_str(rest);
        }
        Ok(resolved)
    }

    /// Whether the text says which authority to trust.
    pub fn names_an_anchor(&self) -> bool {
        said(&self.text).any(|(_, line)| line.starts_with("pkinit_anchors"))
    }
}

/// Whether bytes have the outer shape of a certificate in DER: one sequence, as
/// long as they are, beginning with another. The library judges the rest.
fn shaped(bytes: &[u8]) -> bool {
    let Some((&0x30, rest)) = bytes.split_first() else {
        return false;
    };
    let Some((&first, rest)) = rest.split_first() else {
        return false;
    };
    let (length, content) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 3 || rest.len() < count {
            return false;
        }
        let (length, content) = rest.split_at(count);
        let length = length
            .iter()
            .fold(0, |total, byte| (total << 8) | usize::from(*byte));
        (length, content)
    };
    content.len() == length && content.first() == Some(&0x30)
}

/// What the first PEM block holds.
fn decode(pem: &str) -> Option<Vec<u8>> {
    let (_, after) = pem.split_once(BEGIN)?;
    let (body, _) = after.split_once(END)?;
    let body: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    BASE64.decode(body.as_bytes()).ok()
}

fn encode(der: &[u8]) -> String {
    let body = BASE64.encode(der);
    let mut pem = format!("{BEGIN}\n");
    for line in body.as_bytes().chunks(64) {
        pem.extend(line.iter().map(|&byte| char::from(byte)));
        pem.push('\n');
    }
    pem.push_str(END);
    pem.push('\n');
    pem
}

/// The certificates of a file, PEM or DER, each written in PEM.
pub fn certificates_of(bytes: &[u8]) -> Result<Vec<String>, Problem> {
    if bytes.len() > LARGEST_CERTIFICATES {
        return Err(Problem::TooLarge);
    }
    if shaped(bytes) {
        return Ok(vec![encode(bytes)]);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Problem::NotACertificate)?;
    if text.contains("PRIVATE KEY-----") {
        return Err(Problem::PrivateKey);
    }
    let found = text
        .split(BEGIN)
        .skip(1)
        .map(|block| {
            decode(&format!("{BEGIN}{block}"))
                .filter(|der| shaped(der))
                .map(|der| encode(&der))
                .ok_or(Problem::NotACertificate)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if found.is_empty() {
        return Err(Problem::NotACertificate);
    }
    Ok(found)
}

/// The authority a `FreeIPA` server publishes, over plain HTTP: nothing but its
/// fingerprint says it is the right one.
pub fn download(server: &str) -> Result<Vec<u8>, Problem> {
    download_from(server, 80, Duration::from_secs(10))
}

/// As [`download`], from that port, within `patience`.
pub fn download_from(server: &str, port: u16, patience: Duration) -> Result<Vec<u8>, Problem> {
    let named = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    if server.is_empty() || !server.chars().all(named) {
        return Err(Problem::ServerName);
    }
    let deadline = Instant::now() + patience;
    let failed = |error: io::Error| Problem::Server(error.to_string());
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| Problem::Server("too slow".to_owned()))
    };
    let mut last = Problem::Server("no address".to_owned());
    let mut connected = None;
    for address in (server, port).to_socket_addrs().map_err(failed)? {
        match TcpStream::connect_timeout(&address, left()?) {
            Ok(stream) => {
                connected = Some(stream);
                break;
            }
            Err(error) => last = failed(error),
        }
    }
    let Some(mut stream) = connected else {
        return Err(last);
    };
    // HTTP/1.0: the answer ends with the connection, never in chunks.
    let request = format!("GET /ipa/config/ca.crt HTTP/1.0\r\nHost: {server}\r\n\r\n");
    stream.set_write_timeout(Some(left()?)).map_err(failed)?;
    stream.write_all(request.as_bytes()).map_err(failed)?;
    let mut answer = Vec::new();
    let mut part = [0; 4096];
    loop {
        stream.set_read_timeout(Some(left()?)).map_err(failed)?;
        let read = stream.read(&mut part).map_err(failed)?;
        if read == 0 {
            break;
        }
        answer.extend_from_slice(&part[..read]);
        if answer.len() > LARGEST_CERTIFICATES {
            return Err(Problem::TooLarge);
        }
    }
    let body = body(&answer).ok_or_else(|| {
        let first = answer
            .split(|&byte| byte == b'\r')
            .next()
            .unwrap_or_default();
        Problem::Server(String::from_utf8_lossy(&first[..first.len().min(80)]).into_owned())
    })?;
    certificates_of(body)?;
    Ok(body.to_vec())
}

/// The whole body of a successful answer; redirections are not followed.
fn body(answer: &[u8]) -> Option<&[u8]> {
    let end = answer.windows(4).position(|four| four == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&answer[..end]).ok()?;
    let mut lines = head.lines();
    let status = lines.next()?;
    if !status.starts_with("HTTP/1.") || status.split_whitespace().nth(1)? != "200" {
        return None;
    }
    let body = &answer[end + 4..];
    let length = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())?
    });
    length
        .is_none_or(|length| length == body.len())
        .then_some(body)
}

/// What one computer chose.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    computer_only: bool,
    /// The revision accepted here.
    accepted: Option<String>,
}

/// The files of the configuration, in the folder of SGKterm.
#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
}

impl Store {
    /// The files of that folder.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
        }
    }

    /// The file the library is to read.
    pub fn produced(&self) -> PathBuf {
        self.folder.join("krb5/app.conf")
    }

    /// What is kept; nothing when never written.
    pub fn load(&self) -> Result<Configuration, Problem> {
        match fs::read_to_string(self.folder.join(SHARED)) {
            Ok(content) => Configuration::parse(&content),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Configuration::default()),
            Err(error) => Err(error.into()),
        }
    }

    fn device(&self) -> Device {
        // Lost or damaged, nothing counts as accepted.
        fs::read_to_string(self.folder.join(DEVICE))
            .ok()
            .and_then(|content| toml::from_str(&content).ok())
            .unwrap_or_default()
    }

    fn keep_device(&self, device: &Device) -> Result<(), Problem> {
        let content = toml::to_string(device).unwrap_or_default();
        Ok(files::replace(
            &self.folder.join(DEVICE),
            content.as_bytes(),
        )?)
    }

    /// Whether what is in use says which authority to trust.
    pub fn names_an_anchor(&self) -> bool {
        fs::read_to_string(self.produced()).is_ok_and(|text| {
            Configuration {
                text,
                certificates: Vec::new(),
            }
            .names_an_anchor()
        })
    }

    /// Whether this computer uses its own configuration alone.
    pub fn computer_only(&self) -> bool {
        self.device().computer_only
    }

    /// Whether what is kept was not accepted on this computer.
    pub fn pending(&self) -> bool {
        let accepted = self.device().accepted;
        match self.load() {
            Ok(kept) if kept.is_empty() && accepted.is_none() => false,
            Ok(kept) => accepted != Some(kept.revision()),
            Err(_) => true,
        }
    }

    /// Keeps what the user wrote here, which needs no other agreement, and puts
    /// it to use.
    pub fn save(&self, written: &Configuration) -> Result<(), Problem> {
        self.verify(written)?;
        files::replace(&self.folder.join(SHARED), written.to_toml().as_bytes())?;
        self.agree(written)
    }

    /// Puts to use what is kept, once the user agreed to the revision shown.
    pub fn accept(&self, shown: &str) -> Result<(), Problem> {
        let kept = self.load()?;
        if kept.revision() != shown {
            return Err(Problem::Changed);
        }
        self.verify(&kept)?;
        self.agree(&kept)
    }

    /// Chooses whether this computer leaves aside what SGKterm holds.
    pub fn use_computer_only(&self, alone: bool) -> Result<(), Problem> {
        let mut device = self.device();
        device.computer_only = alone;
        self.keep_device(&device)?;
        if alone {
            return Ok(files::replace(&self.produced(), b"")?);
        }
        // Only what was accepted comes back.
        match self.load() {
            Ok(kept) if device.accepted == Some(kept.revision()) => self.produce(&kept),
            _ => Ok(()),
        }
    }

    fn agree(&self, configuration: &Configuration) -> Result<(), Problem> {
        let mut device = self.device();
        device.accepted = Some(configuration.revision());
        self.keep_device(&device)?;
        if device.computer_only {
            return Ok(files::replace(&self.produced(), b"")?);
        }
        self.produce(configuration)
    }

    fn certificates(&self) -> PathBuf {
        self.folder.join("krb5/certs")
    }

    /// Whether it can be used, the library reading it from a copy.
    fn verify(&self, configuration: &Configuration) -> Result<(), Problem> {
        configuration.check()?;
        let resolved = configuration.resolve(&self.certificates())?;
        let trial = self.folder.join("krb5/trial.conf");
        files::replace(&trial, resolved.as_bytes())?;
        let read = sgkterm_krb5::check_profile(&trial);
        fs::remove_file(&trial)?;
        read.map_err(|error| Problem::Unreadable(error.to_string()))
    }

    /// Writes the certificates, then the file naming them.
    fn produce(&self, configuration: &Configuration) -> Result<(), Problem> {
        let folder = self.certificates();
        let resolved = configuration.resolve(&folder)?;
        for held in &configuration.certificates {
            let file = folder.join(format!("{}.pem", held.name));
            files::replace(&file, held.pem.as_bytes())?;
        }
        files::replace(&self.produced(), resolved.as_bytes())?;
        // Those no longer held.
        let kept: BTreeSet<String> = configuration
            .certificates
            .iter()
            .map(|held| format!("{}.pem", held.name))
            .collect();
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if !kept.contains(&entry.file_name().to_string_lossy().into_owned()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}
