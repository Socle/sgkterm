// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows of the Kerberos configuration: the text and where it comes from,
//! the certificates, and what another computer sent. What is written stays a
//! draft until saved.

use super::{Dialog, Kind, Role, Table, Target, forms::Key};
use crate::{
    discovery::DirectoryError,
    i18n::{Language, Text},
    kerberos_config::{Configuration, Problem, Role as Use, Warning},
    ssh::printable,
    text_area::TextArea,
};

/// The lines of a difference shown, at most.
const LINES: usize = 12;

fn use_text(role: Use) -> Text {
    match role {
        Use::Anchor => Text::AnchorRole,
        Use::Intermediate => Text::IntermediateRole,
    }
}

fn warning_text(warning: Warning) -> Text {
    match warning {
        Warning::Includes => Text::KerberosIncludes,
        Warning::Plugins => Text::KerberosPlugins,
        Warning::LocalFile => Text::KerberosLocalFile,
        Warning::TicketCache => Text::KerberosTicketCache,
    }
}

/// What is written in the form of a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The name it is kept under.
    pub name: String,
    /// The file it is read from.
    pub file: String,
    /// The `FreeIPA` server it is downloaded from.
    pub server: String,
    /// The fingerprint it is to have, if one was given.
    pub expected: String,
    /// What it is used as.
    pub role: Use,
}

impl Dialog {
    /// The configuration as it is written.
    pub fn kerberos_window(
        language: Language,
        configuration: &Configuration,
        computer_only: bool,
    ) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::Kerberos, language.text(Text::KerberosTitle)).buttons(
            language,
            &[
                (Text::Save, Role::Accept),
                (Text::CertificatesButton, Role::Certificates),
                (Text::TemplateIpa, Role::TemplateIpa),
                (Text::TemplateAd, Role::TemplateAd),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.body.push(label(Text::KerberosExplanation));
        for held in &configuration.certificates {
            dialog.body.push(format!(
                "@cert:{} — {}",
                printable(&held.name),
                label(use_text(held.role))
            ));
        }
        let warnings = configuration.check().unwrap_or_default();
        dialog.body.extend(
            warnings
                .into_iter()
                .map(|warning| label(warning_text(warning))),
        );
        let mut area = TextArea::default();
        area.preset(&configuration.text);
        dialog.area = Some(area);
        dialog.area_label = Some(label(Text::KerberosTextLabel));
        dialog = dialog.choosing(
            &label(Text::KerberosSource),
            Key::Setting,
            vec![
                label(Text::KerberosFirst),
                label(Text::KerberosComputerOnly),
            ],
            usize::from(computer_only),
        );
        dialog.language = Some(language);
        dialog.focus(Target::Area);
        dialog
    }

    /// `base` with the text of the window, and whether this computer is to use
    /// its own configuration alone.
    pub fn kerberos_form(&mut self, base: &Configuration) -> (Configuration, bool) {
        let mut written = base.clone();
        if let Some(area) = &self.area {
            written.text = area.text().to_owned();
        }
        let alone = self
            .choices
            .first()
            .is_some_and(|choice| choice.chosen == 1);
        (written, alone)
    }

    /// Says why a configuration or a certificate cannot be used.
    pub fn refuse(&mut self, problem: &Problem) {
        if let Some(language) = self.language {
            self.error = Some(language.kerberos_problem(problem));
        }
    }

    /// The certificates, the one of rank `current` under the keyboard.
    pub fn kerberos_certificates(
        language: Language,
        configuration: &Configuration,
        current: usize,
    ) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(Kind::Certificates, language.text(Text::CertificatesTitle))
            .buttons(
                language,
                &[
                    (Text::AddWord, Role::AddRule),
                    (Text::RemoveWord, Role::RemoveRule),
                    (Text::CopyMarker, Role::CopyMarker),
                    (Text::CopyFingerprint, Role::CopyFingerprint),
                    (Text::Done, Role::Cancel),
                ],
            );
        let rows = configuration
            .certificates
            .iter()
            .enumerate()
            .map(|(rank, held)| {
                let cells = vec![printable(&held.name), label(use_text(held.role))];
                (rank as u64, cells)
            })
            .collect();
        let headings = vec![label(Text::CertificateName), label(Text::CertificateRole)];
        let mut table = Table::new(language, headings, rows);
        table.select(current);
        dialog.table = Some(table);
        dialog.body.push(label(Text::CertificatesExplanation));
        for held in &configuration.certificates {
            let told = held.fingerprint();
            let (first, second) = told.split_at(told.len().min(48));
            dialog.body.push(format!(
                "{} — {} :",
                printable(&held.name),
                label(Text::FingerprintHeading)
            ));
            dialog.body.push(first.to_owned());
            dialog.body.push(second.to_owned());
        }
        dialog.language = Some(language);
        dialog.focus(Target::Table);
        dialog
    }

    /// The ranks of the certificates acted on.
    pub fn chosen_certificates(&self) -> Vec<usize> {
        self.chosen_words()
    }

    /// A certificate to be read from a file, downloaded from a `FreeIPA` server
    /// or read in the directory. `known` is a file already given to SGKterm.
    pub fn certificate_form(language: Language, known: Option<&str>) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(
            Kind::CertificateForm,
            language.text(Text::AddCertificateTitle),
        )
        .field(label(Text::CertificateNameHere), false)
        .field(label(Text::CertificateFile), false)
        .field(label(Text::CertificateServer), false)
        .field(label(Text::ExpectedFingerprint), false)
        .buttons(
            language,
            &[
                (Text::AddButton, Role::Accept),
                (Text::DownloadButton, Role::Download),
                (Text::ReadDirectoryButton, Role::ReadDirectory),
                (Text::Cancel, Role::Cancel),
            ],
        );
        dialog.fields[1].picks_file = true;
        dialog = dialog.choosing(
            &label(Text::CertificateRole),
            Key::Setting,
            vec![label(Text::AnchorRole), label(Text::IntermediateRole)],
            0,
        );
        dialog.body.push(label(Text::CertificateSources));
        if let Some(file) = known {
            let name: String = std::path::Path::new(file)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            dialog.fields[0].input.preset(&name);
            dialog.fields[1].input.preset(file);
        }
        dialog.language = Some(language);
        dialog
    }

    /// Says why the directory could not give its certificates.
    pub fn refuse_directory(&mut self, error: &DirectoryError) {
        if let Some(language) = self.language {
            self.error = Some(language.directory_error(error));
        }
    }

    /// Says something of the certificate being fetched.
    pub fn tell(&mut self, text: Text) {
        if let Some(language) = self.language {
            self.error = Some(language.text(text).to_owned());
        }
    }

    /// What is written in the form of a certificate.
    pub fn certificate_written(&self) -> Written {
        let typed = |rank: usize| {
            self.fields
                .get(rank)
                .map_or_else(String::new, |field| field.input.text().trim().to_owned())
        };
        let role = if self
            .choices
            .first()
            .is_some_and(|choice| choice.chosen == 1)
        {
            Use::Intermediate
        } else {
            Use::Anchor
        };
        Written {
            name: typed(0),
            file: typed(1),
            server: typed(2),
            expected: typed(3),
            role,
        }
    }

    /// What another computer sent, beside what is in use here (`used`).
    pub fn kerberos_received(language: Language, received: &Configuration, used: &str) -> Self {
        let label = |text| language.text(text).to_owned();
        let mut dialog = Self::new(
            Kind::KerberosReceived,
            language.text(Text::KerberosReceivedTitle),
        )
        .buttons(
            language,
            &[
                (Text::UseReceived, Role::Accept),
                (Text::Later, Role::Cancel),
            ],
        );
        dialog.body.push(label(Text::KerberosReceivedExplanation));
        // Markers show as written: the paths they become are those of here.
        let said = |text: &str| -> Vec<String> {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (new, old) = (said(&received.text), said(used));
        let added = new.iter().filter(|line| !old.contains(line));
        let removed = old.iter().filter(|line| !new.contains(line));
        let changes: Vec<String> = added
            .map(|line| format!("+ {}", printable(line)))
            .chain(removed.map(|line| format!("- {}", printable(line))))
            .collect();
        let more = changes.len().saturating_sub(LINES);
        dialog.body.extend(changes.into_iter().take(LINES));
        if more > 0 {
            dialog.body.push(format!("… (+{more})"));
        }
        for held in &received.certificates {
            dialog.body.push(format!(
                "{} — {} — {}",
                printable(&held.name),
                label(use_text(held.role)),
                held.fingerprint()
            ));
        }
        match received.check() {
            Ok(warnings) => dialog.body.extend(
                warnings
                    .into_iter()
                    .map(|warning| label(warning_text(warning))),
            ),
            Err(problem) => dialog.error = Some(language.kerberos_problem(&problem)),
        }
        // The whole text can be read, whatever the lines above leave out.
        let mut area = TextArea::default();
        area.preset(&received.text);
        dialog.area = Some(area);
        dialog.area_label = Some(label(Text::KerberosTextLabel));
        dialog.language = Some(language);
        dialog
    }
}
