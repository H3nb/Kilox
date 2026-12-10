// SPDX-License-Identifier: GPL-3.0-only
use crate::profile::midp_arena::TAG_RECORD_STORE;
use crate::profile::natives;
use crate::profile::vm::MidpClass;
use crate::profile::vm::NativeFault;
use crate::profile::vm::{
    gc, heap_object, profile_handle, ArrayKind, ClassId, ExecutionError, IntFrame, IntMachine,
    MidpObjectArena, ObjectBody, ObjectRecord, SchedulerMachine, SessionServiceHandler, Value,
};
use kilox_vm::records::SessionRecords;

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(crate) fn invoke_native(
    id: natives::NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let locals = &machine.frames[frame_index].locals;
    let store_id = match locals.first().copied().flatten() {
        Some(Value::Object(id)) => id,
        Some(Value::Null) => return Err(NativeFault::Guest(ClassId::NullPointerException)),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    match id {
        natives::NativeId::RmsStoreVersion => {
            let require_open = match locals.get(1).copied().flatten() {
                Some(Value::Int(flag)) => flag != 0,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let Some(store) = machine.profile_record_store(store_id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(records) = services.and_then(SessionServiceHandler::rms_records) else {
                return Err(ExecutionError::SessionServiceUnavailable.into());
            };
            let version = if store.opens != 0 {
                records.store_version(&store.name).ok()
            } else {
                None
            };
            match version {
                Some(version) => Ok(Some(Value::Long(i64::from(version)))),
                None if require_open => Err(NativeFault::Guest(
                    machine.midp_id(MidpClass::RecordStoreNotOpenException),
                )),
                None => Ok(Some(Value::Long(-1))),
            }
        }
        natives::NativeId::RmsRecordIds => {
            let Some(store) = machine.profile_record_store(store_id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(records) = services.and_then(SessionServiceHandler::rms_records) else {
                return Err(ExecutionError::SessionServiceUnavailable.into());
            };
            if store.opens == 0 {
                return Err(NativeFault::Guest(
                    machine.midp_id(MidpClass::RecordStoreNotOpenException),
                ));
            }
            let snapshots = records.record_snapshots(&store.name, false).map_err(|_| {
                NativeFault::Guest(machine.midp_id(MidpClass::RecordStoreNotOpenException))
            })?;
            let mut ids = Vec::new();
            ids.try_reserve_exact(snapshots.len())
                .map_err(|_| ExecutionError::AllocationFailed)?;
            for (record_id, _) in snapshots {
                let id = i32::try_from(record_id).map_err(|_| ExecutionError::InvalidHeapState)?;
                ids.push(id);
            }
            let array_id = machine.install_int_array(ids)?;
            Ok(Some(Value::Object(array_id)))
        }
        natives::NativeId::RmsStoreListeners => {
            let Some(store) = machine.profile_record_store(store_id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if store.listeners.is_empty() {
                return Ok(Some(Value::Null));
            }
            let mut snapshot = Vec::new();
            snapshot
                .try_reserve_exact(store.listeners.len())
                .map_err(|_| ExecutionError::AllocationFailed)?;
            snapshot.extend_from_slice(&store.listeners);
            let array_class = machine
                .program
                .class_environment
                .id_for_name(b"[Ljavax/microedition/rms/RecordListener;")
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            machine.array_allocation_budget(ArrayKind::Reference, snapshot.len())?;
            machine
                .objects
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            let array_id = machine.available_object_id()?;
            machine.push_non_user_object(ObjectRecord {
                id: array_id,
                class: array_class,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::ReferenceArray(snapshot.into_boxed_slice()),
            })?;
            Ok(Some(Value::Object(array_id)))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn store_for<'a>(
    arena: &'a MidpObjectArena,
    objects: &[ObjectRecord],
    id: crate::profile::vm::ObjectId,
) -> Option<&'a crate::profile::vm::RecordStoreProfile> {
    let (tag, slot) = profile_handle(&heap_object(objects, id)?.body)?;
    if tag != TAG_RECORD_STORE {
        return None;
    }
    arena.record_store(slot)
}

pub(crate) fn record_ids_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    records: Option<&SessionRecords>,
) -> gc::AllocationNeed {
    let count = match frame.locals.first().copied().flatten() {
        Some(Value::Object(id)) => match store_for(arena, objects, id) {
            Some(store) if store.opens != 0 => {
                records.and_then(|records| records.record_count(&store.name).ok())
            }
            _ => None,
        },
        _ => None,
    };
    match count {
        Some(count) => {
            gc::AllocationNeed::Array(count.saturating_mul(ArrayKind::Int.element_bytes()))
        }
        None => gc::AllocationNeed::Object,
    }
}

pub(crate) fn store_listeners_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
) -> gc::AllocationNeed {
    let count = match frame.locals.first().copied().flatten() {
        Some(Value::Object(id)) => match store_for(arena, objects, id) {
            Some(store) if !store.listeners.is_empty() => Some(store.listeners.len()),
            _ => None,
        },
        _ => None,
    };
    match count {
        Some(count) => {
            gc::AllocationNeed::Array(count.saturating_mul(ArrayKind::Reference.element_bytes()))
        }
        None => gc::AllocationNeed::Object,
    }
}

pub(crate) fn record_read_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    records: Option<&SessionRecords>,
) -> Option<gc::AllocationNeed> {
    let data = match frame.stack.as_slice() {
        [.., Value::Object(receiver), Value::Int(id)] if *id > 0 => {
            match store_for(arena, objects, *receiver) {
                Some(store) if store.opens != 0 => {
                    records.and_then(|records| records.get(&store.name, *id as u32))
                }
                _ => None,
            }
        }
        _ => None,
    };
    match data {
        Some([]) => None,
        Some(data) => Some(gc::AllocationNeed::Array(data.len())),
        None => Some(gc::AllocationNeed::Object),
    }
}

pub trait RecordStoreExt {
    fn has_open_record_stores(&self) -> bool;
}

impl RecordStoreExt for SchedulerMachine {
    fn has_open_record_stores(&self) -> bool {
        let arena = self.engine.profile.arena();
        self.engine.objects.iter().any(|object| {
            matches!(profile_handle(&object.body), Some((TAG_RECORD_STORE, slot))
                if arena.record_store(slot).is_some_and(|store| store.opens != 0))
        })
    }
}
