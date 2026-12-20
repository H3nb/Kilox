// SPDX-License-Identifier: MPL-2.0
use crate::{
    ArchiveLimits, FfiError, MidletEntry, MidletError, MidletLimits, MidletPackageError,
    PackageMatchError,
};
use kilox::{
    archive::PackageArchive,
    session::{HeadlessSession, SuiteInfo},
};

/// Owned library metadata. Does not retain the JAR or certify playability.
#[derive(Debug)]
pub struct KiloxPackage {
    info: SuiteInfo,
    digest: [u8; 32],
    limits: ArchiveLimits,
}

impl KiloxPackage {
    /// Uses the same admission defaults as EngineConfig. No guest code runs.
    pub fn inspect(jar: &[u8], jad: Option<&[u8]>) -> Result<Self, FfiError> {
        Self::inspect_with_limits(jar, jad, MidletLimits::frontend_defaults().archive)
    }

    /// Uses caller-defined JAR limits. The JAD and manifest have independent bounds.
    pub fn inspect_with_limits(
        jar: &[u8],
        jad: Option<&[u8]>,
        limits: ArchiveLimits,
    ) -> Result<Self, FfiError> {
        let info = SuiteInfo::inspect(jar, jad, limits).map_err(FfiError::Midlet)?;
        Ok(Self {
            info,
            digest: HeadlessSession::content_digest(jar),
            limits,
        })
    }

    /// SHA-256 of the original JAR, identical to the engine's RMS identity.
    pub fn package_digest(&self) -> &[u8; 32] {
        &self.digest
    }
    pub fn name(&self) -> Option<&str> {
        self.info.name.as_deref()
    }
    pub fn vendor(&self) -> Option<&str> {
        self.info.vendor.as_deref()
    }
    pub fn version(&self) -> Option<&str> {
        self.info.version.as_deref()
    }
    /// Suite-level icon path before any entry-specific override.
    pub fn suite_icon(&self) -> Option<&str> {
        self.info.suite_icon.as_deref()
    }
    pub fn entries(&self) -> &[MidletEntry] {
        &self.info.entries
    }

    /// Reads encoded bytes for an entry or its suite fallback from the original
    /// JAR. Missing resources return None. Bound decoded dimensions separately.
    pub fn read_icon(
        &self,
        jar: &[u8],
        number: u16,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, FfiError> {
        let entry = self
            .entries()
            .iter()
            .find(|e| e.number == number)
            .ok_or(FfiError::Midlet(MidletError::Package(
                MidletPackageError::MissingEntry(number),
            )))?;
        let Some(path) = entry.icon.as_ref().or(self.info.suite_icon.as_ref()) else {
            return Ok(None);
        };
        let archive_error = |e| {
            FfiError::Midlet(MidletError::Package(MidletPackageError::Match(
                PackageMatchError::Archive(e),
            )))
        };
        let archive = PackageArchive::open_with_limits(jar, self.limits).map_err(archive_error)?;
        if HeadlessSession::content_digest(jar) != self.digest {
            return Err(FfiError::PackageMismatch);
        }
        archive
            .read_bounded(path.trim_start_matches('/'), max_bytes)
            .map(|bytes| bytes.map(|b| b.into_owned()))
            .map_err(archive_error)
    }
}
