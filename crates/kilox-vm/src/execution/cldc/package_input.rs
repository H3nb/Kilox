// SPDX-License-Identifier: GPL-3.0-only
use std::{borrow::Cow, sync::Arc};

use super::{
    byte_input::Call,
    byte_io::{integer, IoFault},
};
use crate::archive::MAX_ENTRY_BYTES;
use crate::execution::vm::{
    heap_object_mut, object_index, ClassId, ExecutionError, IntMachine, ObjectBody, ObjectId,
    ObjectRecord, SessionServiceHandler, Value,
};
pub(super) const NAME: &[u8] = b"org/kilox/internal/PackageInputStream";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    path: String,
    length: usize,
    position: usize,
    mark: usize,
    // Live streams for one entry share verified immutable bytes. An image
    // carries only the position and entry identity, and reopens before commit.
    bytes: Option<Arc<Vec<u8>>>,
}

impl State {
    pub fn metadata(&self) -> (&str, usize, usize, usize) {
        (&self.path, self.length, self.position, self.mark)
    }

    #[inline]
    pub fn read_byte_fast(&mut self) -> Option<i32> {
        let bytes = self.bytes.as_ref()?;
        if self.position >= self.length {
            return Some(-1);
        }
        let byte = *bytes.get(self.position)?;
        self.position += 1;
        Some(i32::from(byte))
    }

    #[inline]
    pub fn available_fast(&self) -> Option<i32> {
        self.bytes.as_ref()?;
        Some((self.length - self.position) as i32)
    }

    #[inline]
    pub fn skip_fast(&mut self, requested: i64) -> Option<i64> {
        self.bytes.as_ref()?;
        let remaining = (self.length - self.position) as i64;
        let count = requested.clamp(0, remaining);
        self.position += count as usize;
        Some(count)
    }

    #[inline]
    pub fn read_range_fast(&mut self, dst: &mut [i8], off: i32, len: i32) -> Option<i32> {
        if off < 0 || len < 0 {
            return None;
        }
        let bytes = self.bytes.as_ref()?;
        let off_u = off as usize;
        let len_u = len as usize;
        if off_u.checked_add(len_u)? > dst.len() {
            return None;
        }
        let remaining = self.length - self.position;
        if remaining == 0 {
            return Some(-1);
        }
        let count = remaining.min(len_u);
        let src_slice = bytes.get(self.position..self.position + count)?;
        for (d, &s) in dst[off_u..off_u + count].iter_mut().zip(src_slice) {
            *d = s as i8;
        }
        self.position += count;
        Some(count as i32)
    }

    pub fn from_restored(
        path: String,
        length: usize,
        position: usize,
        mark: usize,
        bytes: Arc<Vec<u8>>,
    ) -> Option<Self> {
        if bytes.len() != length || position > length || mark > length {
            return None;
        }
        Some(Self {
            path,
            length,
            position,
            mark,
            bytes: Some(bytes),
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

impl IntMachine {
    pub fn open_package_input(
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
        let record = self
            .objects
            .last_mut()
            .ok_or(ExecutionError::InternalInvariant("new package stream"))?;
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
                        .ok_or(ExecutionError::InternalInvariant("validated byte array"))?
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
