// SPDX-License-Identifier: GPL-3.0-only
use std::borrow::Cow;

use crate::archive::{ArchiveError, PackageArchive};
#[allow(unused_imports)]
use crate::profile::extensions::*;

const MAX_STREAMS: usize = 16;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const EXHAUSTED_ID: u32 = i32::MAX as u32 + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResourceStreamError {
    Archive(ArchiveError),
    MissingEntry,
    InvalidHandle,
    LimitExceeded,
    AllocationFailed,
}

struct Stream {
    id: u32,
    bytes: Vec<u8>,
    position: usize,
}

pub(super) struct ResourceStreams {
    streams: Vec<Stream>,
    expanded_bytes: usize,
    next_id: u32,
}

impl Default for ResourceStreams {
    fn default() -> Self {
        Self {
            streams: Vec::new(),
            expanded_bytes: 0,
            next_id: 1,
        }
    }
}

impl ResourceStreams {
    pub(super) fn open(
        &mut self,
        archive: &PackageArchive<'_>,
        name: &str,
    ) -> Result<i32, ResourceStreamError> {
        let id = self.next_id;
        if id == EXHAUSTED_ID {
            return Err(ResourceStreamError::LimitExceeded);
        }
        if self.streams.len() == MAX_STREAMS {
            return Err(ResourceStreamError::LimitExceeded);
        }
        let bytes = archive
            .read_bounded(name, MAX_BYTES - self.expanded_bytes)
            .map_err(ResourceStreamError::Archive)?
            .ok_or(ResourceStreamError::MissingEntry)?;
        let owned_bytes = match bytes {
            Cow::Owned(vec) => vec,
            Cow::Borrowed(slice) => {
                let mut vec = Vec::new();
                vec.try_reserve_exact(slice.len())
                    .map_err(|_| ResourceStreamError::AllocationFailed)?;
                vec.extend_from_slice(slice);
                vec
            }
        };
        self.streams
            .try_reserve(1)
            .map_err(|_| ResourceStreamError::AllocationFailed)?;
        self.expanded_bytes += owned_bytes.len();
        self.streams.push(Stream {
            id,
            bytes: owned_bytes,
            position: 0,
        });
        self.next_id += 1;
        Ok(id as i32)
    }

    pub(super) fn close(&mut self, handle: i32) -> Result<(), ResourceStreamError> {
        let index = self.index(handle)?;
        let stream = self.streams.remove(index);
        self.expanded_bytes -= stream.bytes.len();
        Ok(())
    }

    pub(super) fn read_byte(&mut self, handle: i32) -> Result<i32, ResourceStreamError> {
        let index = self.index(handle)?;
        let stream = &mut self.streams[index];
        let Some(&byte) = stream.bytes.get(stream.position) else {
            return Ok(-1);
        };
        stream.position += 1;
        Ok(i32::from(byte))
    }

    fn index(&self, handle: i32) -> Result<usize, ResourceStreamError> {
        self.streams
            .binary_search_by_key(&(handle as u32), |stream| stream.id)
            .map_err(|_| ResourceStreamError::InvalidHandle)
    }

    pub(super) fn write_snapshot(
        &self,
        enc: &mut kilox_vm::snapshot::Encoder<'_>,
    ) -> Result<(), kilox_vm::snapshot::SnapshotError> {
        enc.write_u32(self.next_id)?;
        enc.write_usize(self.streams.len())?;
        for stream in &self.streams {
            enc.write_u32(stream.id)?;
            enc.write_usize(stream.position)?;
            enc.write_len_bytes(&stream.bytes)?;
        }
        Ok(())
    }

    pub(super) fn read_snapshot(
        dec: &mut kilox_vm::snapshot::Decoder<'_>,
    ) -> Result<Self, kilox_vm::snapshot::SnapshotError> {
        let next_id = dec.read_u32()?;
        if next_id == 0 || next_id > EXHAUSTED_ID {
            return Err(kilox_vm::snapshot::SnapshotError::InvalidState);
        }
        let len = dec.read_usize(MAX_STREAMS)?;
        let mut streams = Vec::new();
        streams
            .try_reserve_exact(len)
            .map_err(|_| kilox_vm::snapshot::SnapshotError::AllocationFailed)?;
        let mut expanded_bytes = 0usize;
        let mut prev_id = 0u32;
        for _ in 0..len {
            let id = dec.read_u32()?;
            if id == 0 || id <= prev_id || id >= next_id {
                return Err(kilox_vm::snapshot::SnapshotError::InvalidState);
            }
            prev_id = id;
            let position = dec.read_usize(MAX_BYTES)?;
            let bytes = dec.read_len_bytes(MAX_BYTES.saturating_sub(expanded_bytes))?;
            if position > bytes.len() {
                return Err(kilox_vm::snapshot::SnapshotError::InvalidState);
            }
            expanded_bytes = expanded_bytes
                .checked_add(bytes.len())
                .filter(|&total| total <= MAX_BYTES)
                .ok_or(kilox_vm::snapshot::SnapshotError::LimitExceeded)?;
            streams.push(Stream {
                id,
                bytes,
                position,
            });
        }
        Ok(Self {
            streams,
            expanded_bytes,
            next_id,
        })
    }
}
