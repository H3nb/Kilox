// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    profile_handle, ClassId, ExecutionError, MidpObjectArena, ObjectId, ObjectRecord,
    SessionServiceHandler, TAG_RECORD_STORE,
};
use kilox_vm::records::{RecordError, SessionRecords};

pub(crate) mod native;
pub(crate) mod ops;

pub use kilox_vm::execution::{RmsMutation, RmsServiceError};
pub(crate) enum RmsFault {
    Guest(ClassId),
    Profile(MidpClass),
    Host(ExecutionError),
}

impl From<ExecutionError> for RmsFault {
    fn from(reason: ExecutionError) -> Self {
        Self::Host(reason)
    }
}

impl From<RmsServiceError> for RmsFault {
    fn from(reason: RmsServiceError) -> Self {
        let class = match reason {
            RmsServiceError::Unavailable => {
                return Self::Host(ExecutionError::SessionServiceUnavailable)
            }
            RmsServiceError::Record(RecordError::LimitExceeded) => {
                MidpClass::RecordStoreFullException
            }
            RmsServiceError::Record(_) | RmsServiceError::Commit => MidpClass::RecordStoreException,
        };
        Self::Profile(class)
    }
}

const MAX_NAME_CHARS: usize = 32;

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_CHARS
}

fn records(services: &dyn SessionServiceHandler) -> Result<&SessionRecords, RmsFault> {
    services
        .rms_records()
        .ok_or(ExecutionError::SessionServiceUnavailable.into())
}

fn open_handle(
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    target: &str,
) -> Option<ObjectId> {
    objects.iter().find_map(|object| {
        let (tag, slot) = profile_handle(&object.body)?;
        let store = arena.record_store(slot)?;
        (tag == TAG_RECORD_STORE && store.opens != 0 && store.name == target).then_some(object.id)
    })
}

pub(crate) use native::{
    invoke_native, record_ids_allocation, record_read_allocation, store_listeners_allocation,
};
