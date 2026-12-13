// SPDX-License-Identifier: GPL-3.0-only
use super::super::rms_binding::{RmsCall, EVENTS_CLASS_NAME};
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    heap_object, heap_object_mut, ClassId, ExecutionError, IntFrame, IntMachine, MachineOutcome,
    ObjectBody, ObjectId, ObjectRecord, RecordStoreProfile, SchedulerInstructionContext,
    SessionServiceHandler, Step, TraceCategory, Value, MAX_FRAMES, TAG_RECORD_STORE,
};
use crate::records::RecordError;
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

use super::{
    mutate_records, open_handle, records, valid_name, RmsFault, RmsMutation, RmsServiceError,
    MAX_NAME_CHARS,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(crate) trait RecordStoreDispatchExt {
    fn step_rms(
        &mut self,
        current: usize,
        call: RmsCall,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
        scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step;
    fn call_rms(
        &mut self,
        call: RmsCall,
        args: &[Value],
        services: &mut dyn SessionServiceHandler,
    ) -> Result<Option<Value>, RmsFault>;
    fn rms_name(&self, argument: Value) -> Result<String, RmsFault>;
    fn open_rms(
        &mut self,
        name: String,
        create: bool,
        services: &mut dyn SessionServiceHandler,
    ) -> Result<ObjectId, RmsFault>;
    fn rms_event_dispatch_method(&self) -> Option<usize>;
    fn push_rms_event_dispatch(
        &mut self,
        store: ObjectId,
        record_id: i32,
        event: i32,
        pc: usize,
        reserved_frames: usize,
    ) -> Step;
}

impl RecordStoreDispatchExt for IntMachine {
    fn step_rms(
        &mut self,
        current: usize,
        call: RmsCall,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        let count = call.parameters().len() + usize::from(!call.is_static());
        let start = self.frames[current].stack.len() - count;
        let mut args = [Value::Null; 5];
        args[..count].copy_from_slice(&self.frames[current].stack[start..]);
        let result = scheduler
            .as_mut()
            .and_then(|context| context.session_services.take())
            .ok_or(RmsFault::Host(ExecutionError::SessionServiceUnavailable))
            .and_then(|services| self.call_rms(call, &args[..count], services));
        if self.trace_enabled(TraceCategory::Rms)
            && matches!(
                call,
                RmsCall::OpenRecordStore
                    | RmsCall::OpenRecordStoreAuth
                    | RmsCall::OpenRecordStoreShared
                    | RmsCall::DeleteRecordStore
            )
        {
            let name = self
                .trace_value_string_preview(args[0])
                .unwrap_or_else(|| "null".to_owned());
            let action = match call {
                RmsCall::OpenRecordStore | RmsCall::OpenRecordStoreAuth => {
                    let create = matches!(args[1], Value::Int(v) if v != 0);
                    format!("RecordStore.openRecordStore(\"{name}\", create={create})")
                }
                RmsCall::OpenRecordStoreShared => {
                    format!("RecordStore.openRecordStore(\"{name}\", shared)")
                }
                RmsCall::DeleteRecordStore => {
                    format!("RecordStore.deleteRecordStore(\"{name}\")")
                }
                _ => String::new(),
            };
            let outcome = match &result {
                Ok(_) => "ok".to_owned(),
                Err(RmsFault::Profile(class)) => self.trace_class_name(self.midp_id(*class)),
                Err(RmsFault::Guest(class)) => self.trace_class_name(*class),
                Err(RmsFault::Host(err)) => format!("host error: {err:?}"),
            };
            self.record_trace_at_frame(
                TraceCategory::Rms,
                current,
                Some(pc),
                format!("{action} -> {outcome}"),
            );
        }
        match result {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.extend(value);
                frame.position += 1;
                let changed = match call {
                    RmsCall::AddRecord => match (args[0], value) {
                        (Value::Object(store), Some(Value::Int(record_id))) => {
                            Some((store, record_id, 0))
                        }
                        _ => None,
                    },
                    RmsCall::SetRecord => match (args[0], args[1]) {
                        (Value::Object(store), Value::Int(record_id)) => {
                            Some((store, record_id, 1))
                        }
                        _ => None,
                    },
                    RmsCall::DeleteRecord => match (args[0], args[1]) {
                        (Value::Object(store), Value::Int(record_id)) => {
                            Some((store, record_id, 2))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((store, record_id, event)) = changed {
                    let has_listeners = self
                        .profile_record_store(store)
                        .is_some_and(|store| !store.listeners.is_empty());
                    if has_listeners {
                        return self.push_rms_event_dispatch(
                            store,
                            record_id,
                            event,
                            pc,
                            reserved_frames,
                        );
                    }
                }
                Step::Advanced { next_pc: self.pc() }
            }
            Err(RmsFault::Profile(class)) => {
                self.throw_implicit_exception(self.midp_id(class), pc, owns_monitor)
            }
            Err(RmsFault::Guest(class)) => self.throw_implicit_exception(class, pc, owns_monitor),
            Err(RmsFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
    fn call_rms(
        &mut self,
        call: RmsCall,
        args: &[Value],
        services: &mut dyn SessionServiceHandler,
    ) -> Result<Option<Value>, RmsFault> {
        match call {
            RmsCall::OpenRecordStore => {
                let name = self.rms_name(args[0])?;
                return self
                    .open_rms(name, int(args[1])? != 0, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::OpenRecordStoreAuth => {
                let name = self.rms_name(args[0])?;
                let authmode = int(args[2])?;
                if authmode != 0 && authmode != 1 {
                    return Err(RmsFault::Guest(ClassId::IllegalArgumentException));
                }
                return self
                    .open_rms(name, int(args[1])? != 0, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::OpenRecordStoreShared => {
                let name = self.rms_name(args[0])?;
                if args[1] == Value::Null || args[2] == Value::Null {
                    return Err(RmsFault::Guest(ClassId::IllegalArgumentException));
                }
                // Only the active suite is mounted. An unknown owner must never
                // fall through to a same-named local store or change its opens.
                let matches_property = |key: &[u16], argument: Value| -> Result<bool, RmsFault> {
                    let requested = self
                        .string_value(argument)
                        .map_err(|_| ExecutionError::InvalidHeapState)?;
                    Ok(services.app_property(key).is_some_and(|value| {
                        !value.is_empty()
                            && value
                                .encode_utf16()
                                .eq(requested.as_units().iter().copied())
                    }))
                };
                if !matches_property(&b"MIDlet-Vendor".map(u16::from), args[1])?
                    || !matches_property(&b"MIDlet-Name".map(u16::from), args[2])?
                {
                    return Err(RmsFault::Profile(MidpClass::RecordStoreNotFoundException));
                }
                return self
                    .open_rms(name, false, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::DeleteRecordStore => {
                let name = self.rms_name(args[0])?;
                if open_handle(&self.objects, self.profile.arena(), &name).is_some() {
                    return Err(RmsFault::Profile(MidpClass::RecordStoreException));
                }
                if !records(services)?.store_names().any(|store| store == name) {
                    return Err(RmsFault::Profile(MidpClass::RecordStoreNotFoundException));
                }
                mutate_records(services, RmsMutation::DeleteStore(&name))?;
                return Ok(None);
            }
            RmsCall::ListRecordStores => {
                let names: Vec<String> = records(services)?
                    .store_names()
                    .map(str::to_owned)
                    .collect();
                if names.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let array_class = self
                    .program
                    .class_environment
                    .id_for_name(b"[Ljava/lang/String;")
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let mut elements = Vec::new();
                elements
                    .try_reserve_exact(names.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                for store_name in names {
                    let units: Vec<u16> = store_name.encode_utf16().collect();
                    let java_str = JavaString::from_owned_units(units)
                        .map_err(|_| ExecutionError::AllocationFailed)?;
                    let id = self
                        .allocate_string(java_str, false)
                        .map_err(|err| match err {
                            StringFault::Guest(class) => RmsFault::Guest(class),
                            StringFault::Host(reason) => RmsFault::Host(reason),
                        })?;
                    elements.push(id);
                }
                if self.objects.len() >= self.heap_limits.object_records {
                    return Err(ExecutionError::ObjectLimitExceeded.into());
                }
                self.objects
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let array_id = self.available_object_id()?;
                self.push_non_user_object(ObjectRecord {
                    id: array_id,
                    class: array_class,
                    construction_complete: true,
                    throwable_trace: None,
                    body: ObjectBody::ReferenceArray(elements.into_boxed_slice()),
                })?;
                return Ok(Some(Value::Object(array_id)));
            }
            _ => {}
        }

        let receiver = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(RmsFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        if matches!(
            call,
            RmsCall::AddRecordListener | RmsCall::RemoveRecordListener
        ) {
            let listener = match args[1] {
                Value::Null => return Ok(None),
                Value::Object(id) => id,
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let Some(store) = self.profile_record_store_mut(receiver) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            match call {
                RmsCall::AddRecordListener => {
                    if store.opens != 0 && !store.listeners.contains(&listener) {
                        store
                            .listeners
                            .try_reserve(1)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        store.listeners.push(listener);
                    }
                }
                RmsCall::RemoveRecordListener => {
                    store.listeners.retain(|&registered| registered != listener);
                }
                _ => {}
            }
            return Ok(None);
        }
        let Some(store) = self.profile_record_store(receiver) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if store.opens == 0 {
            return Err(RmsFault::Profile(MidpClass::RecordStoreNotOpenException));
        }
        if !records(services)?
            .store_names()
            .any(|existing| existing == store.name)
        {
            return Err(RmsFault::Profile(MidpClass::RecordStoreNotOpenException));
        }
        if call == RmsCall::CloseRecordStore {
            let Some(store) = self.profile_record_store_mut(receiver) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            store.opens -= 1;
            if store.opens == 0 {
                store.listeners.clear();
            }
            return Ok(None);
        }
        let name = &store.name;
        match call {
            RmsCall::AddRecord => {
                let payload = payload(&self.objects, args[1], int(args[2])?, int(args[3])?)?;
                let id = mutate_records(services, RmsMutation::Add(name, &payload))?
                    .ok_or(ExecutionError::InvalidHeapState)?;
                Ok(Some(Value::Int(id as i32)))
            }
            RmsCall::GetRecord => {
                let data = read_record(services, name, args[1])?;
                if data.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let mut copy = Vec::new();
                copy.try_reserve_exact(data.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                copy.extend(data.iter().map(|byte| *byte as i8));
                self.install_byte_array(copy)
                    .map(Value::Object)
                    .map(Some)
                    .map_err(Into::into)
            }
            RmsCall::ReadRecordInto => {
                let data = read_record(services, name, args[1])?;
                let destination = match args[2] {
                    Value::Object(id) => id,
                    Value::Null => return Err(RmsFault::Guest(ClassId::NullPointerException)),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                let Some(ObjectRecord {
                    body: ObjectBody::ByteArray(buffer),
                    ..
                }) = heap_object_mut(&mut self.objects, destination)
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let bounds = || RmsFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
                let start = usize::try_from(int(args[3])?).map_err(|_| bounds())?;
                let end = start.checked_add(data.len()).ok_or_else(bounds)?;
                let target = buffer.get_mut(start..end).ok_or_else(bounds)?;
                for (destination, source) in target.iter_mut().zip(data) {
                    *destination = *source as i8;
                }
                Ok(Some(Value::Int(data.len() as i32)))
            }
            RmsCall::GetRecordSize => {
                let data = read_record(services, name, args[1])?;
                let size =
                    i32::try_from(data.len()).map_err(|_| ExecutionError::InvalidHeapState)?;
                Ok(Some(Value::Int(size)))
            }
            RmsCall::SetRecord => {
                read_record(services, name, args[1])?;
                let payload = payload(&self.objects, args[2], int(args[3])?, int(args[4])?)?;
                mutate_records(
                    services,
                    RmsMutation::Set(name, int(args[1])? as u32, &payload),
                )?;
                Ok(None)
            }
            RmsCall::DeleteRecord => {
                read_record(services, name, args[1])?;
                mutate_records(
                    services,
                    RmsMutation::DeleteRecord(name, int(args[1])? as u32),
                )
                .map_err(|error| match error {
                    RmsServiceError::Record(RecordError::LimitExceeded) => {
                        RmsFault::Profile(MidpClass::RecordStoreException)
                    }
                    error => error.into(),
                })?;
                Ok(None)
            }
            RmsCall::GetNumRecords => {
                let count = records(services)?
                    .record_count(name)
                    .map_err(RmsServiceError::Record)?;
                Ok(Some(Value::Int(count as i32)))
            }
            RmsCall::GetSizeAvailable => {
                let available = records(services)?.size_available();
                Ok(Some(Value::Int(
                    i32::try_from(available).unwrap_or(i32::MAX),
                )))
            }
            RmsCall::GetNextRecordId => {
                let next = records(services)?
                    .next_record_id(name)
                    .map_err(RmsServiceError::Record)?;
                Ok(Some(Value::Int(next as i32)))
            }
            RmsCall::GetSize => {
                let size = records(services)?
                    .store_size(name)
                    .map_err(RmsServiceError::Record)?;
                Ok(Some(Value::Int(i32::try_from(size).unwrap_or(i32::MAX))))
            }
            RmsCall::GetVersion => {
                let version = records(services)?
                    .store_version(name)
                    .map_err(RmsServiceError::Record)?;
                Ok(Some(Value::Int(version as i32)))
            }
            RmsCall::GetLastModified => Ok(Some(Value::Long(0))),
            RmsCall::SetMode => {
                let authmode = int(args[1])?;
                if authmode != 0 && authmode != 1 {
                    return Err(RmsFault::Guest(ClassId::IllegalArgumentException));
                }
                Ok(None)
            }
            RmsCall::GetName => {
                let units: Vec<u16> = name.encode_utf16().collect();
                let java_str = JavaString::from_owned_units(units)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let id = self
                    .allocate_string(java_str, false)
                    .map_err(|err| match err {
                        StringFault::Guest(class) => RmsFault::Guest(class),
                        StringFault::Host(reason) => RmsFault::Host(reason),
                    })?;
                Ok(Some(Value::Object(id)))
            }
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }
    fn rms_name(&self, argument: Value) -> Result<String, RmsFault> {
        let invalid = RmsFault::Guest(ClassId::IllegalArgumentException);
        let Value::Object(id) = argument else {
            return Err(invalid);
        };
        let Some(ObjectRecord {
            body: ObjectBody::String { value, .. },
            ..
        }) = heap_object(&self.objects, id)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if value.as_units().len() > 2 * MAX_NAME_CHARS {
            return Err(invalid);
        }
        let name = String::from_utf16(value.as_units())
            .map_err(|_| RmsFault::Guest(ClassId::IllegalArgumentException))?;
        if !valid_name(&name) {
            return Err(invalid);
        }
        Ok(name)
    }
    fn open_rms(
        &mut self,
        name: String,
        create: bool,
        services: &mut dyn SessionServiceHandler,
    ) -> Result<ObjectId, RmsFault> {
        let exists = records(services)?.store_names().any(|store| store == name);
        if !exists && !create {
            return Err(RmsFault::Profile(MidpClass::RecordStoreNotFoundException));
        }
        if let Some(id) = open_handle(&self.objects, self.profile.arena(), &name) {
            if !exists {
                return Err(RmsFault::Profile(MidpClass::RecordStoreException));
            }
            let Some(store) = self.profile_record_store_mut(id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            store.opens = store
                .opens
                .checked_add(1)
                .ok_or(RmsFault::Profile(MidpClass::RecordStoreException))?;
            return Ok(id);
        }
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.available_object_id()?;
        if !exists {
            mutate_records(services, RmsMutation::Create(&name))?;
        }
        let slot = self
            .profile
            .arena_mut()?
            .insert_record_store(RecordStoreProfile {
                name,
                opens: 1,
                listeners: Vec::new(),
            });
        self.push_non_user_object(ObjectRecord {
            id,
            class: self.midp_id(MidpClass::RecordStore),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: TAG_RECORD_STORE,
                slot,
            },
        })?;
        Ok(id)
    }
    fn rms_event_dispatch_method(&self) -> Option<usize> {
        let owner = self
            .program
            .class_environment
            .id_for_name(EVENTS_CLASS_NAME)?;
        self.program
            .methods
            .iter()
            .position(|method| method.owner == owner && method.name == b"dispatch")
    }
    fn push_rms_event_dispatch(
        &mut self,
        store: ObjectId,
        record_id: i32,
        event: i32,
        pc: usize,
        reserved_frames: usize,
    ) -> Step {
        let Some(dispatch_method) = self.rms_event_dispatch_method() else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
            self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
            return Step::Failed(ExecutionError::CallDepthExceeded);
        }
        let frame = IntFrame::new(
            dispatch_method,
            &self.program.methods[dispatch_method],
            None,
            &[
                Value::Object(store),
                Value::Int(record_id),
                Value::Int(event),
            ],
            Some(pc),
        );
        self.frames.push(frame);
        Step::Advanced { next_pc: self.pc() }
    }
}

pub(super) fn int(value: Value) -> Result<i32, ExecutionError> {
    match value {
        Value::Int(integer) => Ok(integer),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub(super) fn payload(
    objects: &[ObjectRecord],
    value: Value,
    offset: i32,
    len: i32,
) -> Result<Vec<u8>, RmsFault> {
    let bounds = || RmsFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
    let start = usize::try_from(offset).map_err(|_| bounds())?;
    let size = usize::try_from(len).map_err(|_| bounds())?;
    let bytes = match value {
        Value::Null if size == 0 => &[][..],
        Value::Null => return Err(RmsFault::Guest(ClassId::NullPointerException)),
        Value::Object(id) => match &heap_object(objects, id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .body
        {
            ObjectBody::ByteArray(bytes) => bytes.as_ref(),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        },
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    let end = start.checked_add(size).ok_or_else(bounds)?;
    let slice = bytes.get(start..end).ok_or_else(bounds)?;
    let mut result = Vec::new();
    result
        .try_reserve_exact(size)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    result.extend(slice.iter().map(|byte| *byte as u8));
    Ok(result)
}

pub(super) fn read_record<'a>(
    services: &'a dyn SessionServiceHandler,
    name: &str,
    id: Value,
) -> Result<&'a [u8], RmsFault> {
    let id = u32::try_from(int(id)?)
        .ok()
        .filter(|id| *id != 0)
        .ok_or(RmsFault::Profile(MidpClass::InvalidRecordIdException))?;
    records(services)?
        .get(name, id)
        .ok_or(RmsFault::Profile(MidpClass::InvalidRecordIdException))
}
