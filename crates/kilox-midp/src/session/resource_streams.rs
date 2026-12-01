// SPDX-License-Identifier: GPL-3.0-only
use std::borrow::Cow;

use crate::archive::{ArchiveError, PackageArchive, MAX_NAME_BYTES};

const MAX_STREAMS: usize = 16;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const EXHAUSTED_ID: u32 = i32::MAX as u32 + 1;
const STREAM_HEADER_BYTES: usize = 4 + 4 + 2;
pub(super) const MAX_WIRE_BYTES: usize = 6 + MAX_STREAMS * (STREAM_HEADER_BYTES + MAX_NAME_BYTES);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResourceStreamError {
    Archive(ArchiveError),
    MissingEntry,
    InvalidHandle,
    LimitExceeded,
    AllocationFailed,
    InvalidImage,
}

struct Stream {
    id: u32,
    name: String,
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
        self.append(archive, id, name, 0)?;
        self.next_id += 1;
        Ok(id as i32)
    }

    fn append(
        &mut self,
        archive: &PackageArchive<'_>,
        id: u32,
        name: &str,
        position: usize,
    ) -> Result<(), ResourceStreamError> {
        if self.streams.len() == MAX_STREAMS {
            return Err(ResourceStreamError::LimitExceeded);
        }
        let bytes = archive
            .read_bounded(name, MAX_BYTES - self.expanded_bytes)
            .map_err(ResourceStreamError::Archive)?
            .ok_or(ResourceStreamError::MissingEntry)?;
        if position > bytes.len() {
            return Err(ResourceStreamError::InvalidImage);
        }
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
        let mut owned_name = String::new();
        owned_name
            .try_reserve_exact(name.len())
            .map_err(|_| ResourceStreamError::AllocationFailed)?;
        owned_name.push_str(name);
        self.streams
            .try_reserve(1)
            .map_err(|_| ResourceStreamError::AllocationFailed)?;
        self.expanded_bytes += owned_bytes.len();
        self.streams.push(Stream {
            id,
            name: owned_name,
            bytes: owned_bytes,
            position,
        });
        Ok(())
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

    pub(super) fn was_used(&self) -> bool {
        self.next_id != 1
    }

    pub(super) fn wire_len(&self) -> usize {
        6 + self
            .streams
            .iter()
            .map(|stream| STREAM_HEADER_BYTES + stream.name.len())
            .sum::<usize>()
    }

    pub(super) fn encode_into(&self, image: &mut Vec<u8>) {
        image.extend_from_slice(&self.next_id.to_be_bytes());
        image.extend_from_slice(&(self.streams.len() as u16).to_be_bytes());
        for stream in &self.streams {
            image.extend_from_slice(&stream.id.to_be_bytes());
            image.extend_from_slice(&(stream.position as u32).to_be_bytes());
            image.extend_from_slice(&(stream.name.len() as u16).to_be_bytes());
            image.extend_from_slice(stream.name.as_bytes());
        }
    }

    pub(super) fn decode<'image>(
        mut image: &'image [u8],
        archive: &PackageArchive<'_>,
    ) -> Result<(Self, &'image [u8]), ResourceStreamError> {
        let next_id = u32::from_be_bytes(take(&mut image)?);
        let count = usize::from(u16::from_be_bytes(take(&mut image)?));
        if !(2..=EXHAUSTED_ID).contains(&next_id) || count > MAX_STREAMS {
            return Err(ResourceStreamError::InvalidImage);
        }
        let mut result = Self {
            next_id,
            ..Self::default()
        };
        let mut previous = 0;
        for _ in 0..count {
            let id = u32::from_be_bytes(take(&mut image)?);
            let position = u32::from_be_bytes(take(&mut image)?) as usize;
            let name_len = usize::from(u16::from_be_bytes(take(&mut image)?));
            if id <= previous || id >= next_id || !(1..=MAX_NAME_BYTES).contains(&name_len) {
                return Err(ResourceStreamError::InvalidImage);
            }
            let (name, tail) = image
                .split_at_checked(name_len)
                .ok_or(ResourceStreamError::InvalidImage)?;
            image = tail;
            let name = std::str::from_utf8(name).map_err(|_| ResourceStreamError::InvalidImage)?;
            result.append(archive, id, name, position)?;
            previous = id;
        }
        Ok((result, image))
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], ResourceStreamError> {
    let (value, tail) = bytes
        .split_first_chunk()
        .ok_or(ResourceStreamError::InvalidImage)?;
    *bytes = tail;
    Ok(*value)
}
