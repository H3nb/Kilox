// SPDX-License-Identifier: MPL-2.0
//! Shared numbered MIDlet admission for inspection and startup.

use super::{
    midlet_types::{parse_entry, trim_attribute},
    MidletError, MidletPackageError as PackageError,
};
use crate::archive::{ArchiveLimits, ManifestMain, PackageArchive};
use crate::descriptor::{
    open_standalone_suite_archive_with_limits, ApplicationDescriptor, SUITE_IDENTITY,
};

pub(super) struct Suite<'a> {
    pub(super) manifest: ManifestMain,
    pub(super) descriptor: Option<ApplicationDescriptor<'a>>,
}

impl Suite<'_> {
    pub(super) fn attribute(&self, name: &str) -> Option<&str> {
        self.descriptor
            .as_ref()
            .and_then(|d| d.get(name))
            .or_else(|| self.manifest.get(name))
            .map(trim_attribute)
    }
}

pub(super) fn open<'jar, 'jad>(
    jar: &'jar [u8],
    jad: Option<&'jad [u8]>,
    limits: ArchiveLimits,
) -> Result<(PackageArchive<'jar>, Suite<'jad>), MidletError> {
    let descriptor = jad
        .map(ApplicationDescriptor::parse)
        .transpose()
        .map_err(|error| MidletError::Package(PackageError::Descriptor(error)))?;
    let (archive, manifest) = match &descriptor {
        Some(descriptor) => descriptor.open_matching_suite_with_limits(jar, limits),
        None => open_standalone_suite_archive_with_limits(jar, limits),
    }
    .map_err(|error| MidletError::Package(PackageError::Match(error)))?;
    if descriptor.is_some() {
        for name in SUITE_IDENTITY {
            if manifest
                .get(name)
                .map(trim_attribute)
                .is_none_or(str::is_empty)
            {
                return Err(MidletError::Package(PackageError::MissingAttribute(name)));
            }
        }
    }

    let suite = Suite {
        manifest,
        descriptor,
    };
    let attribute = |name: &str| suite.attribute(name);
    let config = attribute("MicroEdition-Configuration").filter(|value| !value.is_empty());
    let profile = attribute("MicroEdition-Profile").filter(|value| !value.is_empty());
    // Some standalone suites omit both prefixes. Match only observed pairs
    // here so getAppProperty still sees the original manifest values.
    let numeric_pair = suite.descriptor.is_none()
        && config == Some("1.0")
        && matches!(profile, Some("1.0" | "2.0"));
    match config {
        _ if numeric_pair => {}
        None if suite.descriptor.is_none() => {}
        None => {
            return Err(MidletError::Package(PackageError::MissingAttribute(
                "MicroEdition-Configuration",
            )));
        }
        Some(v)
            if ["CLDC-1.0", "CLDC-1.1", "CLDC-1.1.1", "CLDC 1.0", "CLDC 1.1"]
                .iter()
                .any(|c| v.eq_ignore_ascii_case(c)) => {}
        Some(_) => return Err(MidletError::Package(PackageError::UnsupportedConfiguration)),
    }
    match profile.map(|v| {
        if v.contains(':') && v.is_char_boundary(8) {
            &v[..8]
        } else {
            v
        }
    }) {
        _ if numeric_pair => {}
        None if suite.descriptor.is_none() => {}
        None => {
            return Err(MidletError::Package(PackageError::MissingAttribute(
                "MicroEdition-Profile",
            )));
        }
        Some(v)
            if ["MIDP-1.0", "MIDP-2.0", "MIDP 1.0", "MIDP 2.0"]
                .iter()
                .any(|p| v.eq_ignore_ascii_case(p)) => {}
        Some(v) if v.eq_ignore_ascii_case("MIDP-2.1") || v.eq_ignore_ascii_case("MIDP 2.1") => {
            if attribute("Runtime-Execution-Environment").unwrap_or("MIDP.CLDC") != "MIDP.CLDC" {
                return Err(MidletError::Package(
                    PackageError::UnsupportedRuntimeEnvironment,
                ));
            }
        }
        Some(_) => return Err(MidletError::Package(PackageError::UnsupportedProfile)),
    }
    Ok((archive, suite))
}

/// One declared entry. Class names use VM slash notation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidletEntry {
    pub number: u16,
    pub name: String,
    pub class_name: String,
    /// Entry-specific icon, before suite fallback.
    pub icon: Option<String>,
}

/// Declared metadata only. Does not load guest classes or allocate a runtime.
#[derive(Debug)]
#[non_exhaustive]
pub struct SuiteInfo {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub suite_icon: Option<String>,
    pub entries: Vec<MidletEntry>,
}

impl SuiteInfo {
    /// Reads consecutive entries, stopping at the first missing ordinal.
    pub fn inspect(
        jar: &[u8],
        jad: Option<&[u8]>,
        limits: ArchiveLimits,
    ) -> Result<Self, MidletError> {
        let (_, suite) = open(jar, jad, limits)?;
        let metadata = |key| {
            suite
                .attribute(key)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let mut entries = Vec::new();
        for number in 1..=u16::MAX {
            let Some(entry) = suite.attribute(&format!("MIDlet-{number}")) else {
                break;
            };
            let (name, icon, class) = parse_entry(entry)
                .ok_or(MidletError::Package(PackageError::InvalidEntry(number)))?;
            entries.push(MidletEntry {
                number,
                name: name.to_owned(),
                class_name: class.replace('.', "/"),
                icon: if icon.is_empty() {
                    None
                } else {
                    Some(icon.to_owned())
                },
            });
        }
        if entries.is_empty() {
            return Err(MidletError::Package(PackageError::MissingEntry(1)));
        }
        Ok(Self {
            name: metadata("MIDlet-Name"),
            vendor: metadata("MIDlet-Vendor"),
            version: metadata("MIDlet-Version"),
            suite_icon: metadata("MIDlet-Icon"),
            entries,
        })
    }
}
