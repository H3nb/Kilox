// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::midp_ui::lcdui::LcduiFault;
use crate::execution::natives;
use crate::execution::vm::{
    gc, heap_object, ArrayKind, ClassId, ExecutionError, IntFrame, IntMachine, ObjectBody,
    ObjectRecord, SchedulerMachine, SessionServiceHandler, Value,
};
use crate::records::SessionRecords;

pub(in crate::execution) fn invoke_native(
    id: natives::NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame_index].locals;
    let store_id = match locals.first().copied().flatten() {
        Some(Value::Object(id)) => id,
        Some(Value::Null) => return Err(LcduiFault::Guest(ClassId::NullPointerException)),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    match id {
        natives::NativeId::RmsStoreVersion => {
            let require_open = match locals.get(1).copied().flatten() {
                Some(Value::Int(flag)) => flag != 0,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let Some(ObjectRecord {
                body: ObjectBody::RecordStore { name, opens, .. },
                ..
            }) = heap_object(&machine.objects, store_id)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(records) = services.and_then(SessionServiceHandler::rms_records) else {
                return Err(ExecutionError::SessionServiceUnavailable.into());
            };
            let version = if *opens != 0 {
                records.store_version(name).ok()
            } else {
                None
            };
            match version {
                Some(version) => Ok(Some(Value::Long(i64::from(version)))),
                None if require_open => {
                    Err(LcduiFault::Guest(ClassId::RecordStoreNotOpenException))
                }
                None => Ok(Some(Value::Long(-1))),
            }
        }
        natives::NativeId::RmsRecordIds => {
            let Some(ObjectRecord {
                body: ObjectBody::RecordStore { name, opens, .. },
                ..
            }) = heap_object(&machine.objects, store_id)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(records) = services.and_then(SessionServiceHandler::rms_records) else {
                return Err(ExecutionError::SessionServiceUnavailable.into());
            };
            if *opens == 0 {
                return Err(LcduiFault::Guest(ClassId::RecordStoreNotOpenException));
            }
            let snapshots = records
                .record_snapshots(name, false)
                .map_err(|_| LcduiFault::Guest(ClassId::RecordStoreNotOpenException))?;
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
            let Some(ObjectRecord {
                body: ObjectBody::RecordStore { listeners, .. },
                ..
            }) = heap_object(&machine.objects, store_id)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if listeners.is_empty() {
                return Ok(Some(Value::Null));
            }
            let mut snapshot = Vec::new();
            snapshot
                .try_reserve_exact(listeners.len())
                .map_err(|_| ExecutionError::AllocationFailed)?;
            snapshot.extend_from_slice(listeners);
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
            });
            Ok(Some(Value::Object(array_id)))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(in crate::execution) fn record_ids_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    records: Option<&SessionRecords>,
) -> gc::AllocationNeed {
    let count = match frame.locals.first().copied().flatten() {
        Some(Value::Object(id)) => match heap_object(objects, id).map(|object| &object.body) {
            Some(ObjectBody::RecordStore { name, opens, .. }) if *opens != 0 => {
                records.and_then(|records| records.record_count(name).ok())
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

pub(in crate::execution) fn store_listeners_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let count = match frame.locals.first().copied().flatten() {
        Some(Value::Object(id)) => match heap_object(objects, id).map(|object| &object.body) {
            Some(ObjectBody::RecordStore { listeners, .. }) if !listeners.is_empty() => {
                Some(listeners.len())
            }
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

pub(in crate::execution) fn record_read_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    records: Option<&SessionRecords>,
) -> Option<gc::AllocationNeed> {
    let data = match frame.stack.as_slice() {
        [.., Value::Object(receiver), Value::Int(id)] if *id > 0 => {
            match &heap_object(objects, *receiver)?.body {
                ObjectBody::RecordStore { name, opens, .. } if *opens != 0 => {
                    records.and_then(|records| records.get(name, *id as u32))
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

impl SchedulerMachine {
    pub fn has_open_record_stores(&self) -> bool {
        self.engine.objects.iter().any(
            |object| matches!(object.body, ObjectBody::RecordStore { opens, .. } if opens != 0),
        )
    }
}
