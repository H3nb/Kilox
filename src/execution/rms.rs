// SPDX-License-Identifier: GPL-3.0-only

use super::rms_binding::RmsCall;
use super::*;
use crate::class_library::string::JavaString;
use crate::session::{RecordError, SessionRecords};

pub(crate) enum RmsMutation<'a> {
    Create(&'a str),
    DeleteStore(&'a str),
    Add(&'a str, &'a [u8]),
    Set(&'a str, u32, &'a [u8]),
    DeleteRecord(&'a str, u32),
}

pub(crate) enum RmsServiceError {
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
const MAX_NAME_BYTES: usize = 4 * MAX_NAME_CHARS;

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
        ObjectBody::RecordStore { name, opens } if *opens != 0 && name == target => Some(object.id),
        _ => None,
    })
}

impl IntMachine {
    pub(super) fn step_rms(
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
        match result {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.extend(value);
                frame.position += 1;
                let changed_store = if matches!(
                    call,
                    RmsCall::AddRecord | RmsCall::SetRecord | RmsCall::DeleteRecord
                ) {
                    match args[0] {
                        Value::Object(store) => Some(store),
                        _ => unreachable!("validated RMS receiver"),
                    }
                } else {
                    None
                };
                if let Some(store) = changed_store {
                    rms_enumeration::record_store_changed(self, store);
                    if !rms_enumeration::has_active_builder_ancestor_for_store(self, current, store)
                    {
                        let scheduler_contexts = scheduler.as_ref().map(|context| context.contexts);
                        return self.step_rms_refresh(
                            current,
                            store,
                            pc,
                            reserved_frames,
                            scheduler_contexts,
                        );
                    }
                }
                Step::Advanced { next_pc: self.pc() }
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
                    .open_rms(name, int(args[1]) != 0, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::OpenRecordStoreAuth => {
                let name = self.rms_name(args[0])?;
                let authmode = int(args[2]);
                if authmode != 0 && authmode != 1 {
                    return Err(RmsFault::Guest(ClassId::IllegalArgumentException));
                }
                return self
                    .open_rms(name, int(args[1]) != 0, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::OpenRecordStoreShared => {
                let name = self.rms_name(args[0])?;
                if args[1] == Value::Null || args[2] == Value::Null {
                    return Err(RmsFault::Guest(ClassId::IllegalArgumentException));
                }
                return self
                    .open_rms(name, false, services)
                    .map(|id| Some(Value::Object(id)));
            }
            RmsCall::DeleteRecordStore => {
                let name = self.rms_name(args[0])?;
                if open_handle(&self.objects, &name).is_some() {
                    return Err(RmsFault::Guest(ClassId::RecordStoreException));
                }
                if !records(services)?.store_names().any(|store| store == name) {
                    return Err(RmsFault::Guest(ClassId::RecordStoreNotFoundException));
                }
                services.rms_mutate(RmsMutation::DeleteStore(&name))?;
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
                let mut elements = Vec::with_capacity(names.len());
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
                });
                return Ok(Some(Value::Object(array_id)));
            }
            _ => {}
        }

        let receiver = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(RmsFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        let Some(ObjectRecord {
            body: ObjectBody::RecordStore { name, opens },
            ..
        }) = heap_object(&self.objects, receiver)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if matches!(
            call,
            RmsCall::AddRecordListener | RmsCall::RemoveRecordListener
        ) {
            return Ok(None);
        }
        if *opens == 0 {
            return Err(RmsFault::Guest(ClassId::RecordStoreNotOpenException));
        }
        if !records(services)?.store_names().any(|store| store == name) {
            return Err(RmsFault::Guest(ClassId::RecordStoreNotOpenException));
        }
        if call == RmsCall::CloseRecordStore {
            let object = heap_object_mut(&mut self.objects, receiver).expect("open store");
            let ObjectBody::RecordStore { opens, .. } = &mut object.body else {
                unreachable!("open store body");
            };
            *opens -= 1;
            let closed = *opens == 0;
            if closed {
                rms_enumeration::close_store(self, receiver);
            }
            return Ok(None);
        }
        let name = name.as_str();
        match call {
            RmsCall::AddRecord => {
                let payload = payload(&self.objects, args[1], int(args[2]), int(args[3]))?;
                rms_enumeration::preflight_record_mutation(self, receiver)
                    .map_err(RmsFault::Guest)?;
                let id = services
                    .rms_mutate(RmsMutation::Add(name, &payload))?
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
                let start = usize::try_from(int(args[3])).map_err(|_| bounds())?;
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
                let payload = payload(&self.objects, args[2], int(args[3]), int(args[4]))?;
                rms_enumeration::preflight_record_mutation(self, receiver)
                    .map_err(RmsFault::Guest)?;
                services.rms_mutate(RmsMutation::Set(name, int(args[1]) as u32, &payload))?;
                Ok(None)
            }
            RmsCall::DeleteRecord => {
                read_record(services, name, args[1])?;
                rms_enumeration::preflight_record_mutation(self, receiver)
                    .map_err(RmsFault::Guest)?;
                services
                    .rms_mutate(RmsMutation::DeleteRecord(name, int(args[1]) as u32))
                    .map_err(|error| match error {
                        RmsServiceError::Record(RecordError::LimitExceeded) => {
                            RmsFault::Guest(ClassId::RecordStoreException)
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
                let authmode = int(args[1]);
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
            _ => unreachable!("static and close operations handled above"),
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
            return Err(RmsFault::Guest(ClassId::RecordStoreNotFoundException));
        }
        if let Some(id) = open_handle(&self.objects, &name) {
            if !exists {
                return Err(RmsFault::Guest(ClassId::RecordStoreException));
            }
            let object = heap_object_mut(&mut self.objects, id).expect("open store");
            let ObjectBody::RecordStore { opens, .. } = &mut object.body else {
                unreachable!("open store body");
            };
            *opens = opens
                .checked_add(1)
                .ok_or(RmsFault::Guest(ClassId::RecordStoreException))?;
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
            services.rms_mutate(RmsMutation::Create(&name))?;
        }
        self.push_non_user_object(ObjectRecord {
            id,
            class: ClassId::RecordStore,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::RecordStore { name, opens: 1 },
        });
        Ok(id)
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(integer) = value else {
        unreachable!("verified RMS integer");
    };
    integer
}

fn payload(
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

fn read_record<'a>(
    services: &'a dyn SessionServiceHandler,
    name: &str,
    id: Value,
) -> Result<&'a [u8], RmsFault> {
    let id = u32::try_from(int(id))
        .ok()
        .filter(|id| *id != 0)
        .ok_or(RmsFault::Guest(ClassId::InvalidRecordIdException))?;
    records(services)?
        .get(name, id)
        .ok_or(RmsFault::Guest(ClassId::InvalidRecordIdException))
}

pub(super) fn record_read_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    records: Option<&SessionRecords>,
) -> Option<gc::AllocationNeed> {
    let data = match frame.stack.as_slice() {
        [.., Value::Object(receiver), Value::Int(id)] if *id > 0 => {
            match &heap_object(objects, *receiver)?.body {
                ObjectBody::RecordStore { name, opens } if *opens != 0 => {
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

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode_body(
    writer: &mut CheckpointWriter,
    name: &str,
    opens: u32,
) -> Result<(), CheckpointError> {
    writer.u16(name.len())?;
    writer.push(name.as_bytes())?;
    writer.u32(opens as usize)
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode_body(
    reader: &mut CheckpointReader<'_>,
) -> Result<ObjectBody, CheckpointError> {
    let length = bounded_count(reader.u16()?, MAX_NAME_BYTES)?;
    let name = std::str::from_utf8(reader.take(length)?)
        .map_err(|_| CheckpointError::InvalidObjectGraph)?;
    if !valid_name(name) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(ObjectBody::RecordStore {
        name: name.to_owned(),
        opens: reader.u32()? as u32,
    })
}

pub(super) fn valid_body(object: &ObjectRecord, objects: &[ObjectRecord]) -> bool {
    let ObjectBody::RecordStore { name, opens } = &object.body else {
        return false;
    };
    valid_name(name)
        && object.throwable_trace.is_none()
        && (*opens == 0 || open_handle(objects, name) == Some(object.id))
}

pub(super) fn validate_records(
    objects: &[ObjectRecord],
    records: Option<&SessionRecords>,
) -> Result<(), CheckpointError> {
    for object in objects {
        if let ObjectBody::RecordStore { name, opens } = &object.body {
            if *opens != 0
                && !records.is_some_and(|records| records.store_names().any(|store| store == name))
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
    }
    Ok(())
}

impl SchedulerMachine {
    pub(crate) fn has_open_record_stores(&self) -> bool {
        self.engine.objects.iter().any(
            |object| matches!(object.body, ObjectBody::RecordStore { opens, .. } if opens != 0),
        )
    }

    pub(crate) fn validate_record_stores(
        &self,
        records: &SessionRecords,
    ) -> Result<(), CheckpointError> {
        validate_records(&self.engine.objects, Some(records))
    }
}
