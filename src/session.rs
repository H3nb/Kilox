// SPDX-License-Identifier: GPL-3.0-only
//! Experimental session state for a closed package, scheduler and offscreen surface.

use std::borrow::Cow;

use sha2::{Digest, Sha256};

use crate::archive::{ArchiveError, PackageArchive};
use crate::execution::{
    CheckpointError, IntProgram, PackageProgramError, PrepareError, SchedulerMachine,
    SchedulerRunStop, SchedulerStep, MAX_CHECKPOINT_BYTES,
};
use crate::surface::{pixel_count, Surface, SurfaceError, MAX_PIXELS};

const MAGIC: &[u8; 8] = b"J2MSES\0\0";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 54;
const WORD_BYTES: usize = 4;
const CHECKSUM_BYTES: usize = 4;
const MAX_IMAGE_BYTES: usize =
    HEADER_BYTES + MAX_CHECKPOINT_BYTES + MAX_PIXELS * WORD_BYTES + CHECKSUM_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Archive(ArchiveError),
    Program(PackageProgramError),
    Scheduler(PrepareError),
    CoreCheckpoint(CheckpointError),
    Surface(SurfaceError),
    InvalidImage,
    UnsupportedVersion,
    ChecksumMismatch,
    PackageMismatch,
    AllocationFailed,
}

/// An isolated scheduler and mutable offscreen surface backed by one immutable JAR.
///
/// Package reads and raster operations are available to the embedding host.
/// The scheduler runs the explicitly selected roots in their supplied order.
pub struct HeadlessSession<'a> {
    archive: PackageArchive<'a>,
    package_digest: [u8; 32],
    scheduler: SchedulerMachine,
    surface: Surface,
}

impl<'a> HeadlessSession<'a> {
    pub fn new(
        jar: &'a [u8],
        roots: &[(&[u8], &[u8], &[u8])],
        surface: Surface,
    ) -> Result<Self, SessionError> {
        let archive = PackageArchive::open(jar).map_err(SessionError::Archive)?;
        let program = IntProgram::prepare_scheduler_bundle_from_archive(&archive, roots)
            .map_err(SessionError::Program)?;
        let scheduler = SchedulerMachine::new(program).map_err(SessionError::Scheduler)?;
        Ok(Self {
            archive,
            package_digest: Sha256::digest(jar).into(),
            scheduler,
            surface,
        })
    }

    /// Reads a package entry with the archive's bounds and integrity checks.
    pub fn resource(&self, name: &str) -> Result<Option<Cow<'a, [u8]>>, ArchiveError> {
        self.archive.read(name)
    }

    pub fn scheduler(&self) -> &SchedulerMachine {
        &self.scheduler
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    pub fn surface_mut(&mut self) -> &mut Surface {
        &mut self.surface
    }

    pub fn step(&mut self) -> SchedulerStep {
        self.scheduler.step()
    }

    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.scheduler.run(budget)
    }

    /// Captures scheduler and pixel state and binds it to the exact package bytes.
    pub fn checkpoint(&self) -> Result<Vec<u8>, SessionError> {
        let scheduler = self
            .scheduler
            .checkpoint()
            .map_err(SessionError::CoreCheckpoint)?;
        let (width, height) = self.surface.dimensions();
        let pixels = self.surface.pixels();
        let size = HEADER_BYTES + scheduler.len() + pixels.len() * WORD_BYTES + CHECKSUM_BYTES;
        let mut image = Vec::new();
        image
            .try_reserve_exact(size)
            .map_err(|_| SessionError::AllocationFailed)?;
        image.extend_from_slice(MAGIC);
        image.extend_from_slice(&VERSION.to_be_bytes());
        image.extend_from_slice(&self.package_digest);
        image.extend_from_slice(&(scheduler.len() as u32).to_be_bytes());
        image.extend_from_slice(&width.to_be_bytes());
        image.extend_from_slice(&height.to_be_bytes());
        image.extend_from_slice(&scheduler);
        for pixel in pixels {
            image.extend_from_slice(&pixel.to_be_bytes());
        }
        image.extend_from_slice(&rawzip::crc32(&image).to_be_bytes());
        Ok(image)
    }

    /// Stages the complete surface before asking the scheduler to restore.
    /// A failure preserves both the current scheduler and the current surface.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), SessionError> {
        let (scheduler, surface) = decode_image(image, &self.package_digest)?;
        self.scheduler
            .restore_checkpoint(scheduler)
            .map_err(SessionError::CoreCheckpoint)?;
        self.surface = surface;
        Ok(())
    }
}

fn decode_image<'a>(
    image: &'a [u8],
    package_digest: &[u8; 32],
) -> Result<(&'a [u8], Surface), SessionError> {
    if image.len() > MAX_IMAGE_BYTES {
        return Err(SessionError::InvalidImage);
    }
    let (body, checksum) = image
        .split_last_chunk::<CHECKSUM_BYTES>()
        .ok_or(SessionError::InvalidImage)?;
    let (header, payload) = body
        .split_first_chunk::<HEADER_BYTES>()
        .ok_or(SessionError::InvalidImage)?;
    if &header[..8] != MAGIC {
        return Err(SessionError::InvalidImage);
    }
    if header[8..10] != VERSION.to_be_bytes() {
        return Err(SessionError::UnsupportedVersion);
    }
    if rawzip::crc32(body) != u32::from_be_bytes(*checksum) {
        return Err(SessionError::ChecksumMismatch);
    }
    if &header[10..42] != package_digest {
        return Err(SessionError::PackageMismatch);
    }
    let scheduler_len =
        usize::try_from(read_word(&header[42..46])).map_err(|_| SessionError::InvalidImage)?;
    if scheduler_len > MAX_CHECKPOINT_BYTES {
        return Err(SessionError::InvalidImage);
    }
    let width = read_word(&header[46..50]);
    let height = read_word(&header[50..54]);
    let count = pixel_count(width, height).map_err(SessionError::Surface)?;
    let (scheduler, pixels) = payload
        .split_at_checked(scheduler_len)
        .ok_or(SessionError::InvalidImage)?;
    if pixels.len() != count * WORD_BYTES {
        return Err(SessionError::InvalidImage);
    }
    let mut words = Vec::new();
    words
        .try_reserve_exact(count)
        .map_err(|_| SessionError::AllocationFailed)?;
    words.extend(
        pixels
            .as_chunks::<WORD_BYTES>()
            .0
            .iter()
            .copied()
            .map(u32::from_be_bytes),
    );
    let surface = Surface::from_pixels(width, height, words.into_boxed_slice())
        .map_err(SessionError::Surface)?;
    Ok((scheduler, surface))
}

fn read_word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("fixed header word"))
}
