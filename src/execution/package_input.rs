// SPDX-License-Identifier: GPL-3.0-only
use std::{borrow::Cow, sync::Arc};

use super::{byte_input::Call, byte_io::integer, *};
use crate::archive::MAX_ENTRY_BYTES;
#[cfg(feature = "legacy-checkpoint")]
use crate::archive::MAX_NAME_BYTES;

pub(super) const NAME: &[u8] = b"org/kilox/internal/PackageInputStream";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct State {
    path: String,
    length: usize,
    position: usize,
    mark: usize,
    // Live streams for one entry share verified immutable bytes. An image
    // carries only the position and entry identity, and reopens before commit.
    bytes: Option<Arc<Vec<u8>>>,
}

impl State {
    pub(super) fn valid(&self) -> bool {
        self.bytes
            .as_ref()
            .is_some_and(|bytes| bytes.len() == self.length)
            && self.position <= self.length
            && self.mark <= self.length
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub(super) fn encode(&self, writer: &mut CheckpointWriter) -> Result<(), CheckpointError> {
        writer.u16(self.path.len())?;
        writer.push(self.path.as_bytes())?;
        writer.u32(self.length)?;
        writer.u32(self.position)?;
        writer.u32(self.mark)
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub(super) fn decode(reader: &mut CheckpointReader<'_>) -> Result<Self, CheckpointError> {
        let size = bounded_count(reader.u16()?, MAX_NAME_BYTES)?;
        let name = std::str::from_utf8(reader.take(size)?)
            .map_err(|_| CheckpointError::InvalidObjectGraph)?;
        let file = name.rsplit('/').next().expect("a path has a final segment");
        if file.ends_with(".class") || name.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let length = bounded_count(reader.u32()?, MAX_ENTRY_BYTES)?;
        let position = reader.u32()?;
        let mark = reader.u32()?;
        if position > length || mark > length {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let mut path = String::new();
        path.try_reserve_exact(size)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        path.push_str(name);
        Ok(Self {
            path,
            length,
            position,
            mark,
            bytes: None,
        })
    }
}

fn owned_bytes(bytes: Cow<'_, [u8]>) -> Result<Arc<Vec<u8>>, ExecutionError> {
    let bytes = match bytes {
        Cow::Owned(bytes) => bytes,
        Cow::Borrowed(slice) => {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(slice.len())
                .map_err(|_| ExecutionError::AllocationFailed)?;
            bytes.extend_from_slice(slice);
            bytes
        }
    };
    Ok(Arc::new(bytes))
}

fn cached_bytes(objects: &[ObjectRecord], path: &str) -> Option<Arc<Vec<u8>>> {
    objects.iter().find_map(|object| match &object.body {
        ObjectBody::PackageInput(state) if state.path == path => state.bytes.clone(),
        _ => None,
    })
}

pub(super) fn restore_backing(
    objects: &mut [ObjectRecord],
    archive: Option<&PackageArchive<'_>>,
) -> Result<(), CheckpointError> {
    for index in 0..objects.len() {
        let (previous, next) = objects.split_at_mut(index);
        let ObjectBody::PackageInput(state) = &mut next[0].body else {
            continue;
        };
        let archive = archive.ok_or(CheckpointError::InvalidObjectGraph)?;
        if archive.entry_size(&state.path) != Some(state.length) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let bytes = match cached_bytes(previous, &state.path) {
            Some(bytes) => bytes,
            None => {
                let bytes = archive
                    .read(&state.path)
                    .map_err(|error| match error {
                        crate::archive::ArchiveError::AllocationFailed => {
                            CheckpointError::AllocationFailed
                        }
                        _ => CheckpointError::InvalidObjectGraph,
                    })?
                    .ok_or(CheckpointError::InvalidObjectGraph)?;
                owned_bytes(bytes).map_err(|_| CheckpointError::AllocationFailed)?
            }
        };
        state.bytes = Some(bytes);
    }
    Ok(())
}

impl IntMachine {
    pub(super) fn open_package_input(
        &mut self,
        path: String,
        services: &dyn SessionServiceHandler,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        let bytes = match cached_bytes(&self.objects, &path) {
            Some(bytes) => bytes,
            None => {
                let Some(bytes) = services.read_resource(&path, MAX_ENTRY_BYTES)? else {
                    return Ok(None);
                };
                owned_bytes(bytes)?
            }
        };
        let id = self.allocate_object(ClassId::PackageInputStream)?;
        let record = self.objects.last_mut().expect("new package stream");
        record.body = ObjectBody::PackageInput(State {
            path,
            length: bytes.len(),
            position: 0,
            mark: 0,
            bytes: Some(bytes),
        });
        record.construction_complete = true;
        Ok(Some(id))
    }

    pub(super) fn call_package_input(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Option<Value>, IoFault> {
        let Value::Object(receiver) = args[0] else {
            return match args[0] {
                Value::Null => Err(IoFault::Guest(ClassId::NullPointerException)),
                _ => Err(ExecutionError::InvalidHeapState.into()),
            };
        };
        let index =
            object_index(&self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        let ObjectBody::PackageInput(state) = &self.objects[index].body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let bytes = state
            .bytes
            .as_ref()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let position = state.position;
        let remaining = state.length - position;
        let mut next = position;
        let result = match call {
            Call::Read if remaining == 0 => Some(Value::Int(-1)),
            Call::Read => {
                next += 1;
                Some(Value::Int(i32::from(bytes[position])))
            }
            Call::ReadRange => {
                let (destination, offset, requested) =
                    self.byte_array_range(args[1], integer(args[2]), integer(args[3]))?;
                if remaining == 0 {
                    return Ok(Some(Value::Int(-1)));
                }
                let count = remaining.min(requested as usize);
                let bytes = Arc::clone(bytes);
                let ObjectBody::ByteArray(destination) =
                    &mut heap_object_mut(&mut self.objects, destination)
                        .expect("validated byte array")
                        .body
                else {
                    unreachable!("validated byte array")
                };
                for (destination, &source) in destination[offset as usize..][..count]
                    .iter_mut()
                    .zip(&bytes[position..][..count])
                {
                    *destination = source as i8;
                }
                next += count;
                Some(Value::Int(count as i32))
            }
            Call::Skip => {
                let Value::Long(requested) = args[1] else {
                    unreachable!("verified skip")
                };
                let count = requested.clamp(0, remaining as i64);
                next += count as usize;
                Some(Value::Long(count))
            }
            Call::Available => Some(Value::Int(remaining as i32)),
            Call::MarkSupported => Some(Value::Int(1)),
            Call::Reset => {
                next = state.mark;
                None
            }
            Call::Close | Call::Mark => None,
            _ => unreachable!("package input operation"),
        };
        let ObjectBody::PackageInput(state) = &mut self.objects[index].body else {
            unreachable!()
        };
        if call == Call::Mark {
            state.mark = position;
        }
        state.position = next;
        Ok(result)
    }
}
