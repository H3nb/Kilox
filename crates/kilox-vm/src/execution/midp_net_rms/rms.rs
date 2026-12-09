// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::vm::{
    ClassId, ExecutionError, ObjectBody, ObjectId, ObjectRecord, SessionServiceHandler,
};
use crate::records::{RecordError, SessionRecords};

mod native;
mod ops;

pub enum RmsMutation<'a> {
    Create(&'a str),
    DeleteStore(&'a str),
    Add(&'a str, &'a [u8]),
    Set(&'a str, u32, &'a [u8]),
    DeleteRecord(&'a str, u32),
}

pub enum RmsServiceError {
    Unavailable,
    Record(RecordError),
    Commit,
}

enum RmsFault {
    Guest(ClassId),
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
                ClassId::RecordStoreFullException
            }
            RmsServiceError::Record(_) | RmsServiceError::Commit => ClassId::RecordStoreException,
        };
        Self::Guest(class)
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

fn open_handle(objects: &[ObjectRecord], target: &str) -> Option<ObjectId> {
    objects.iter().find_map(|object| match &object.body {
        ObjectBody::RecordStore { name, opens, .. } if *opens != 0 && name == target => {
            Some(object.id)
        }
        _ => None,
    })
}

pub(in crate::execution) use native::{
    invoke_native, record_ids_allocation, record_read_allocation, store_listeners_allocation,
};
