// SPDX-License-Identifier: GPL-3.0-only
//! Experimental bounded UTF-8 JAD metadata reader.

use std::collections::{btree_map::Entry, BTreeMap};

use crate::archive::{ArchiveError, ArchiveLimits, ManifestError, ManifestMain, PackageArchive};

pub const SUITE_IDENTITY: [&str; 3] = ["MIDlet-Name", "MIDlet-Version", "MIDlet-Vendor"];

#[derive(Debug, Clone, Default)]
pub struct AppProperties {
    manifest: BTreeMap<String, String>,
    descriptor: BTreeMap<Vec<u16>, String>,
}

impl AppProperties {
    pub fn new(manifest: &ManifestMain, descriptor: Option<&ApplicationDescriptor<'_>>) -> Self {
        let manifest = manifest
            .entries()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
            .collect();
        let descriptor = descriptor
            .into_iter()
            .flat_map(ApplicationDescriptor::entries)
            .map(|(name, value)| (name.encode_utf16().collect(), value.to_owned()))
            .collect();
        Self {
            manifest,
            descriptor,
        }
    }

    pub fn get_units(&self, key: &[u16]) -> Option<&str> {
        self.descriptor.get(key).map(String::as_str).or_else(|| {
            self.manifest
                .iter()
                .find(|(name, _)| manifest_key_matches(name, key))
                .map(|(_, value)| value.as_str())
        })
    }
}

fn manifest_key_matches(name: &str, key: &[u16]) -> bool {
    name.len() == key.len()
        && name.bytes().zip(key).all(|(name, unit)| {
            *unit <= u16::from(u8::MAX) && name == (*unit as u8).to_ascii_lowercase()
        })
}

const MAX_BYTES: usize = 256 * 1024;
const MAX_ATTRIBUTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorError {
    TooLarge,
    TooManyAttributes,
    InvalidEncoding,
    InvalidAttribute,
    DuplicateAttribute,
}

impl std::fmt::Display for DescriptorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "application descriptor exceeds the byte limit",
            Self::TooManyAttributes => "application descriptor exceeds the attribute limit",
            Self::InvalidEncoding => "application descriptor is not UTF-8",
            Self::InvalidAttribute => "invalid application descriptor attribute",
            Self::DuplicateAttribute => "duplicate application descriptor attribute",
        })
    }
}

impl std::error::Error for DescriptorError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageMatchError {
    MissingDescriptorAttribute(&'static str),
    InvalidJarSize,
    JarSizeMismatch,
    Archive(ArchiveError),
    Manifest(ManifestError),
    MissingManifest,
    IdentityMismatch(&'static str),
}

impl std::fmt::Display for PackageMatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingDescriptorAttribute(name) => {
                write!(f, "missing or empty descriptor attribute {name}")
            }
            Self::InvalidJarSize => f.write_str("invalid descriptor JAR size"),
            Self::JarSizeMismatch => f.write_str("descriptor JAR size differs from package bytes"),
            Self::Archive(error) => error.fmt(f),
            Self::Manifest(error) => error.fmt(f),
            Self::MissingManifest => f.write_str("package has no canonical manifest"),
            Self::IdentityMismatch(name) => {
                write!(f, "package identity differs at {name}")
            }
        }
    }
}

impl std::error::Error for PackageMatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Archive(error) => Some(error),
            Self::Manifest(error) => Some(error),
            _ => None,
        }
    }
}

/// Case-sensitive metadata borrowed from a UTF-8 application descriptor.
///
/// Parsing checks line syntax and duplicates. Required suite attributes,
/// attribute values, transport encodings, and JAR reconciliation need separate
/// validation before installation.
#[derive(Debug, PartialEq, Eq)]
pub struct ApplicationDescriptor<'a> {
    attributes: BTreeMap<&'a str, &'a str>,
}

impl<'a> ApplicationDescriptor<'a> {
    /// Reads up to 256 KiB and 4,096 attributes. Each nonempty line must end in
    /// LF or CRLF. Blank lines are ignored. Space and tab around values are
    /// removed, and names retain their exact case.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, DescriptorError> {
        if bytes.len() > MAX_BYTES {
            return Err(DescriptorError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| DescriptorError::InvalidEncoding)?;
        if !text.is_empty() && !text.ends_with('\n') {
            return Err(DescriptorError::InvalidAttribute);
        }
        let mut attributes = BTreeMap::new();
        for line in text.split_terminator('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once(':')
                .ok_or(DescriptorError::InvalidAttribute)?;
            if name.is_empty()
                || name
                    .chars()
                    .any(|ch| ch <= '\u{20}' || ch == '\u{7f}' || "()<>@,;:'\"/[]?={}".contains(ch))
                || value
                    .chars()
                    .any(|ch| ch < '\u{20}' && ch != '\t' || ch == '\u{7f}')
            {
                return Err(DescriptorError::InvalidAttribute);
            }
            if attributes.len() == MAX_ATTRIBUTES {
                return Err(DescriptorError::TooManyAttributes);
            }
            match attributes.entry(name) {
                Entry::Vacant(entry) => {
                    entry.insert(value.trim_matches([' ', '\t']));
                }
                Entry::Occupied(_) => return Err(DescriptorError::DuplicateAttribute),
            }
        }
        Ok(Self { attributes })
    }

    pub fn get(&self, name: &str) -> Option<&'a str> {
        self.attributes.get(name).copied()
    }

    pub fn entries(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.attributes.iter().map(|(&name, &value)| (name, value))
    }

    /// Opens caller-supplied JAR bytes after checking descriptor presence,
    /// exact byte length and name/version/vendor agreement with its manifest.
    ///
    /// Requires nonempty values for the five mandatory descriptor attributes.
    /// The URL remains metadata. Transport, version syntax, signatures,
    /// profile requirements and MIDlet entry selection need separate checks.
    pub fn open_matching_archive<'jar>(
        &self,
        jar: &'jar [u8],
    ) -> Result<PackageArchive<'jar>, PackageMatchError> {
        self.open_matching_suite(jar).map(|(archive, _)| archive)
    }

    pub fn open_matching_suite<'jar>(
        &self,
        jar: &'jar [u8],
    ) -> Result<(PackageArchive<'jar>, ManifestMain), PackageMatchError> {
        self.open_matching_suite_with_limits(jar, ArchiveLimits::default())
    }

    pub fn open_matching_suite_with_limits<'jar>(
        &self,
        jar: &'jar [u8],
        limits: ArchiveLimits,
    ) -> Result<(PackageArchive<'jar>, ManifestMain), PackageMatchError> {
        for name in SUITE_IDENTITY.into_iter().chain(["MIDlet-Jar-URL"]) {
            if self.get(name).is_none_or(str::is_empty) {
                return Err(PackageMatchError::MissingDescriptorAttribute(name));
            }
        }
        let size = self
            .get("MIDlet-Jar-Size")
            .filter(|size| !size.is_empty())
            .ok_or(PackageMatchError::MissingDescriptorAttribute(
                "MIDlet-Jar-Size",
            ))?;
        if !size.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(PackageMatchError::InvalidJarSize);
        }
        let size = size
            .parse::<u64>()
            .map_err(|_| PackageMatchError::InvalidJarSize)?;
        if size != jar.len() as u64 {
            return Err(PackageMatchError::JarSizeMismatch);
        }
        let (archive, manifest) = open_suite_archive_with_limits(jar, limits)?;
        for name in SUITE_IDENTITY {
            if manifest.get(name) != self.get(name) {
                return Err(PackageMatchError::IdentityMismatch(name));
            }
        }
        Ok((archive, manifest))
    }
}

pub fn open_suite_archive(
    jar: &[u8],
) -> Result<(PackageArchive<'_>, ManifestMain), PackageMatchError> {
    open_suite_archive_with_limits(jar, ArchiveLimits::default())
}

pub fn open_suite_archive_with_limits(
    jar: &[u8],
    limits: ArchiveLimits,
) -> Result<(PackageArchive<'_>, ManifestMain), PackageMatchError> {
    let archive =
        PackageArchive::open_with_limits(jar, limits).map_err(PackageMatchError::Archive)?;
    let manifest = archive
        .suite_manifest_main()
        .map_err(PackageMatchError::Manifest)?
        .ok_or(PackageMatchError::MissingManifest)?;
    Ok((archive, manifest))
}

/// Opens a standalone JAR without a JAD using lenient manifest parsing so
/// real-world JARs with minor header quirks (missing space after `:`, duplicate
/// headers, non-UTF-8 titles, or lowercase `meta-inf/manifest.mf`) still launch.
pub fn open_standalone_suite_archive_with_limits(
    jar: &[u8],
    limits: ArchiveLimits,
) -> Result<(PackageArchive<'_>, ManifestMain), PackageMatchError> {
    let archive =
        PackageArchive::open_with_limits(jar, limits).map_err(PackageMatchError::Archive)?;
    let manifest = archive
        .lenient_suite_manifest_main()
        .map_err(PackageMatchError::Manifest)?
        .ok_or(PackageMatchError::MissingManifest)?;
    Ok((archive, manifest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_preserve_case_and_values_preserve_internal_whitespace() {
        let bytes = "MIDlet-Name:\t Proof \t\r\nmidlet-name:other\n\nJudul-名: dua \t tiga \n";
        let descriptor = ApplicationDescriptor::parse(bytes.as_bytes()).unwrap();
        assert_eq!(descriptor.get("MIDlet-Name"), Some("Proof"));
        assert_eq!(descriptor.get("midlet-name"), Some("other"));
        assert_eq!(descriptor.get("MIDLET-NAME"), None);
        assert_eq!(descriptor.get("Judul-名"), Some("dua \t tiga"));
    }

    #[test]
    fn archive_matching_rejects_missing_or_blank_jar_size() {
        let required = "MIDlet-Name: Proof\nMIDlet-Version: 1.0\nMIDlet-Vendor: Project\nMIDlet-Jar-URL: proof.jar\n";
        for size in ["", "MIDlet-Jar-Size: \t\n"] {
            let jad = format!("{required}{size}");
            let descriptor = ApplicationDescriptor::parse(jad.as_bytes()).unwrap();
            assert_eq!(
                descriptor.open_matching_archive(&[]).unwrap_err(),
                PackageMatchError::MissingDescriptorAttribute("MIDlet-Jar-Size")
            );
        }
    }

    #[test]
    fn malformed_lines_and_duplicate_names_fail_explicitly() {
        for bytes in [
            b"Name:value".as_slice(),
            b"Name:value\r",
            b"Name:value\rOther:value\n",
            b" Name:value\n",
            b"Name value:value\n",
            b"Name{value}:value\n",
            b"Name:value\n continued\n",
            b":value\n",
            b"Name:bad\0value\n",
            b"Name:bad\x7fvalue\n",
        ] {
            assert_eq!(
                ApplicationDescriptor::parse(bytes),
                Err(DescriptorError::InvalidAttribute)
            );
        }
        assert_eq!(
            ApplicationDescriptor::parse(b"Name:first\nName:second\n"),
            Err(DescriptorError::DuplicateAttribute)
        );
        assert_eq!(
            ApplicationDescriptor::parse(b"Name:\xff\n"),
            Err(DescriptorError::InvalidEncoding)
        );
    }

    #[test]
    fn size_and_attribute_bounds_are_enforced() {
        assert_eq!(
            ApplicationDescriptor::parse(&vec![b'\n'; MAX_BYTES + 1]),
            Err(DescriptorError::TooLarge)
        );
        let mut text = String::new();
        for index in 0..MAX_ATTRIBUTES {
            text.push_str(&format!("Key-{index}:\n"));
        }
        assert_eq!(
            ApplicationDescriptor::parse(text.as_bytes())
                .unwrap()
                .get("Key-4095"),
            Some("")
        );
        text.push_str("Extra:\n");
        assert_eq!(
            ApplicationDescriptor::parse(text.as_bytes()),
            Err(DescriptorError::TooManyAttributes)
        );
    }
}
