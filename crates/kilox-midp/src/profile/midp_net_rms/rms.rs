// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    profile_handle, ClassId, ExecutionError, MidpObjectArena, ObjectId, ObjectRecord,
    SessionServiceHandler, TAG_RECORD_STORE,
};
use crate::records::{RecordError, SessionRecords};

pub(crate) mod native;
pub(crate) mod ops;

use crate::records::{RmsMutation, RmsServiceError};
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

pub(crate) fn session_records(services: &dyn SessionServiceHandler) -> Option<&SessionRecords> {
    services.profile_state()?.downcast_ref()
}

fn records(services: &dyn SessionServiceHandler) -> Result<&SessionRecords, RmsFault> {
    session_records(services).ok_or(ExecutionError::SessionServiceUnavailable.into())
}

fn mutate_records(
    services: &mut dyn SessionServiceHandler,
    mutation: RmsMutation<'_>,
) -> Result<Option<u32>, RmsServiceError> {
    if let Some(records) = services.profile_state_mut() {
        let records = records
            .downcast_mut::<SessionRecords>()
            .ok_or(RmsServiceError::Unavailable)?;
        return apply_rms_mutation(records, mutation).map_err(RmsServiceError::Record);
    }

    let mut candidate = session_records(services)
        .ok_or(RmsServiceError::Unavailable)?
        .staged_clone()
        .map_err(RmsServiceError::Record)?;
    let result = apply_rms_mutation(&mut candidate, mutation).map_err(RmsServiceError::Record)?;
    services
        .commit_profile_state(&mut candidate)
        .map_err(|_| RmsServiceError::Commit)?;
    Ok(result)
}

fn apply_rms_mutation(
    records: &mut SessionRecords,
    mutation: RmsMutation<'_>,
) -> Result<Option<u32>, RecordError> {
    match mutation {
        RmsMutation::Create(store) => records.create_store(store).map(|_| None),
        RmsMutation::DeleteStore(store) => records.delete_store(store).map(|_| None),
        RmsMutation::Add(store, payload) => records.add_record(store, payload).map(Some),
        RmsMutation::Set(store, id, payload) => {
            records.set_record(store, id, payload).map(|()| None)
        }
        RmsMutation::DeleteRecord(store, id) => records.delete_record(store, id).map(|()| None),
    }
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
