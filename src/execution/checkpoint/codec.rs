// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::execution::*;

pub(in crate::execution) struct CheckpointWriter {
    pub(in crate::execution) bytes: Vec<u8>,
    pub(in crate::execution) limit: usize,
    pub(in crate::execution) explicit_ids: bool,
}

impl CheckpointWriter {
    pub(in crate::execution) fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            explicit_ids: false,
        }
    }

    pub(in crate::execution) fn push(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let new_len = self
            .bytes
            .len()
            .checked_add(bytes.len())
            .ok_or(CheckpointError::InputTooLarge)?;
        if new_len > self.limit {
            return Err(CheckpointError::InputTooLarge);
        }
        self.bytes
            .try_reserve(bytes.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    pub(in crate::execution) fn u8(&mut self, value: u8) -> Result<(), CheckpointError> {
        self.push(&[value])
    }

    pub(in crate::execution) fn object_id(&mut self, id: ObjectId) -> Result<(), CheckpointError> {
        if self.explicit_ids {
            self.u64(id.0)
        } else {
            let encoded = u16::try_from(id.0).map_err(|_| CheckpointError::UnsupportedState)?;
            self.u16(usize::from(encoded))
        }
    }

    pub(in crate::execution) fn u16(&mut self, value: usize) -> Result<(), CheckpointError> {
        let value = u16::try_from(value).map_err(|_| CheckpointError::InputTooLarge)?;
        self.push(&value.to_be_bytes())
    }

    pub(in crate::execution) fn u32(&mut self, value: usize) -> Result<(), CheckpointError> {
        let value = u32::try_from(value).map_err(|_| CheckpointError::InputTooLarge)?;
        self.push(&value.to_be_bytes())
    }

    pub(in crate::execution) fn u64(&mut self, value: u64) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }

    pub(in crate::execution) fn i32(&mut self, value: i32) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }

    pub(in crate::execution) fn i64(&mut self, value: i64) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }
}

pub(in crate::execution) fn checkpoint_identity_within_limits(identity: &ProgramIdentity) -> bool {
    let limits = BundleLimits::for_midlet(identity.is_midlet());
    identity.launch_entries.len() <= MAX_THREADS
        && !identity.launch_entries.is_empty()
        && !identity.class_files.is_empty()
        && identity.class_files.len() <= limits.classes
        && identity
            .class_files
            .iter()
            .try_fold(0usize, |total, bytes| total.checked_add(bytes.len()))
            .is_some_and(|total| total <= limits.class_bytes)
        && identity
            .launch_entries
            .iter()
            .all(|(class, name, descriptor)| {
                class.len() <= usize::from(u16::MAX)
                    && name.len() <= usize::from(u16::MAX)
                    && descriptor.len() <= usize::from(u16::MAX)
            })
}

pub(in crate::execution) fn encode_program_identity(
    writer: &mut CheckpointWriter,
    identity: &ProgramIdentity,
) -> Result<(), CheckpointError> {
    if !checkpoint_identity_within_limits(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    writer.u8(identity.preparation_mode)?;
    encode_method_entries(writer, &identity.launch_entries)?;
    writer.u16(identity.class_files.len())?;
    for class_file in &identity.class_files {
        writer.u32(class_file.len())?;
        writer.push(class_file)?;
    }
    Ok(())
}

pub(in crate::execution) fn verify_program_identity(
    reader: &mut CheckpointReader<'_>,
    identity: &ProgramIdentity,
) -> Result<(), CheckpointError> {
    if reader.u8()? != identity.preparation_mode {
        return Err(CheckpointError::ProgramMismatch);
    }
    verify_method_entries(reader, &identity.launch_entries, MAX_THREADS)?;
    let limits = BundleLimits::for_midlet(identity.is_midlet());
    let class_count = bounded_count(reader.u16()?, limits.classes)?;
    if class_count != identity.class_files.len() {
        return Err(CheckpointError::ProgramMismatch);
    }
    for class_file in &identity.class_files {
        let class_len = reader.u32()?;
        if class_len > limits.class_bytes {
            return Err(CheckpointError::InputTooLarge);
        }
        if reader.take(class_len)? != class_file {
            return Err(CheckpointError::ProgramMismatch);
        }
    }
    Ok(())
}

pub(in crate::execution) fn encode_method_entries(
    writer: &mut CheckpointWriter,
    entries: &[QualifiedMethod],
) -> Result<(), CheckpointError> {
    writer.u16(entries.len())?;
    for (class, name, descriptor) in entries {
        for part in [class, name, descriptor] {
            writer.u16(part.len())?;
            writer.push(part)?;
        }
    }
    Ok(())
}

pub(in crate::execution) fn verify_method_entries(
    reader: &mut CheckpointReader<'_>,
    entries: &[QualifiedMethod],
    max_entries: usize,
) -> Result<(), CheckpointError> {
    if bounded_count(reader.u16()?, max_entries)? != entries.len() {
        return Err(CheckpointError::ProgramMismatch);
    }
    for (class, name, descriptor) in entries {
        for part in [class, name, descriptor] {
            let len = reader.u16()?;
            if reader.take(len)? != part {
                return Err(CheckpointError::ProgramMismatch);
            }
        }
    }
    Ok(())
}

pub(in crate::execution) fn encode_checkpoint(
    machine: &IntMachine,
    identity: &ProgramIdentity,
) -> Result<Vec<u8>, CheckpointError> {
    if identity.preparation_mode != CHECKPOINT_REFERENCE_PREPARATION_MODE
        || !checkpoint_identity_within_limits(identity)
        || identity.launch_entries.len() != 1
    {
        return Err(CheckpointError::UnsupportedState);
    }
    class_init::validate(
        &machine.program,
        &machine.class_initialization,
        [(0, machine.frames.as_slice(), None)],
    )?;
    let features = HeapFeatures::of(&machine.program);
    let limit = features.limit(identity);
    validate_heap_counter(&machine.objects, machine.next_object_id)?;
    let explicit_ids = machine.needs_explicit_heap_ids();
    let format_version = if explicit_ids {
        EXPLICIT_HEAP_FORMAT_VERSION
    } else {
        features.format()
    };
    let mut payload = CheckpointWriter::new(limit - CHECKPOINT_HEADER_LEN);
    payload.explicit_ids = explicit_ids;
    encode_program_identity(&mut payload, identity)?;
    let pending = match machine.outcome {
        MachineOutcome::Running if machine.pending_host_call.is_none() => None,
        MachineOutcome::AwaitingHost => machine.pending_host_call,
        _ => return Err(CheckpointError::UnsupportedState),
    };
    payload.u8(u8::from(pending.is_some()))?; // 0 Running; 1 AwaitingHost.
    payload.u64(machine.next_request_sequence)?;
    if let Some(pending) = pending {
        if pending.operation != HostOperation::Echo {
            return Err(CheckpointError::UnsupportedWhileActive);
        }
        payload.u8(1)?; // hostEcho(I)I
        payload.u64(pending.sequence)?;
        payload.i32(pending.argument)?;
        payload.u16(pending.call_site_pc)?;
    }
    payload.u16(machine.static_fields.len())?;
    for value in &machine.static_fields {
        encode_value(&mut payload, Some(*value))?;
    }
    class_init::encode(&mut payload, &machine.class_initialization)?;
    payload.u16(machine.objects.len())?;
    if explicit_ids {
        payload.u64(machine.next_object_id)?;
    }
    for (index, object) in machine.objects.iter().enumerate() {
        encode_object_record(&mut payload, index + 1, object, features)?;
    }
    payload.u16(machine.frames.len())?;
    for frame in &machine.frames {
        payload.u16(frame.method)?;
        let method = &machine.program.methods[frame.method];
        let pc = method
            .instructions
            .get(frame.position)
            .ok_or(CheckpointError::InvalidFrame)?
            .pc;
        payload.u16(pc)?;
        match frame.call_site_pc {
            None => payload.u8(0)?,
            Some(pc) => {
                payload.u8(1)?;
                payload.u16(pc)?;
            }
        }
        match frame.invocation_receiver {
            None => payload.u8(0)?,
            Some(id) => {
                payload.u8(1)?;
                payload.object_id(id)?;
            }
        }
        payload.u16(frame.locals.len())?;
        for value in &frame.locals {
            encode_value(&mut payload, *value)?;
        }
        payload.u16(frame.stack.len())?;
        for value in &frame.stack {
            encode_value(&mut payload, Some(*value))?;
        }
    }

    let mut image = CheckpointWriter::new(limit);
    image.push(CHECKPOINT_MAGIC)?;
    image.push(&format_version.to_be_bytes())?;
    image.push(
        &(if explicit_ids {
            features.runtime().max(EXPLICIT_HEAP_RUNTIME_VERSION)
        } else {
            features.runtime()
        })
        .to_be_bytes(),
    )?;
    image.u32(payload.bytes.len())?;
    image.push(&[0, 0, 0, 0])?;
    image.push(&payload.bytes)?;
    let checksum = crc32_parts(&image.bytes[..16], &image.bytes[CHECKPOINT_HEADER_LEN..]);
    image.bytes[16..20].copy_from_slice(&checksum.to_be_bytes());
    Ok(image.bytes)
}

pub(in crate::execution) fn encode_value(
    writer: &mut CheckpointWriter,
    value: Option<Value>,
) -> Result<(), CheckpointError> {
    match value {
        None => writer.u8(0),
        Some(Value::Int(value)) => {
            writer.u8(1)?;
            writer.i32(value)
        }
        Some(Value::Long(value)) => {
            writer.u8(4)?;
            writer.i64(value)
        }
        Some(Value::Float(bits)) => {
            writer.u8(5)?;
            writer.i32(bits as i32)
        }
        Some(Value::Double(bits)) => {
            writer.u8(6)?;
            writer.u64(bits)
        }
        Some(Value::Null) => writer.u8(2),
        Some(Value::Object(id)) => {
            writer.u8(3)?;
            writer.object_id(id)
        }
        Some(Value::UninitializedObject(_)) => Err(CheckpointError::UnsupportedState),
    }
}

pub(in crate::execution) struct CheckpointReader<'a> {
    pub(in crate::execution) bytes: &'a [u8],
    pub(in crate::execution) offset: usize,
    pub(in crate::execution) explicit_ids: bool,
    pub(in crate::execution) floats: bool,
    pub(in crate::execution) doubles: bool,
}

impl<'a> CheckpointReader<'a> {
    pub(in crate::execution) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            offset: 0,
            explicit_ids: false,
            floats: false,
            doubles: false,
        }
    }

    pub(in crate::execution) fn object_id(&mut self) -> Result<ObjectId, CheckpointError> {
        if self.explicit_ids {
            self.u64().map(ObjectId)
        } else {
            self.u16().map(|value| ObjectId(value as u64))
        }
    }

    pub(in crate::execution) fn take(&mut self, count: usize) -> Result<&'a [u8], CheckpointError> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or(CheckpointError::InvalidLength)?;
        let result = self
            .bytes
            .get(self.offset..end)
            .ok_or(CheckpointError::InvalidLength)?;
        self.offset = end;
        Ok(result)
    }

    pub(in crate::execution) fn u8(&mut self) -> Result<u8, CheckpointError> {
        Ok(self.take(1)?[0])
    }

    pub(in crate::execution) fn u16(&mut self) -> Result<usize, CheckpointError> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().expect("two bytes")) as usize)
    }

    pub(in crate::execution) fn u32(&mut self) -> Result<usize, CheckpointError> {
        usize::try_from(u32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
        .map_err(|_| CheckpointError::InvalidLength)
    }

    pub(in crate::execution) fn u64(&mut self) -> Result<u64, CheckpointError> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    pub(in crate::execution) fn i32(&mut self) -> Result<i32, CheckpointError> {
        Ok(i32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    pub(in crate::execution) fn i64(&mut self) -> Result<i64, CheckpointError> {
        Ok(i64::from_be_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    pub(in crate::execution) fn finish(self) -> Result<(), CheckpointError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(CheckpointError::InvalidLength)
        }
    }
}

pub(in crate::execution) struct CheckpointCandidate {
    pub(in crate::execution) class_initialization: class_init::States,
    pub(in crate::execution) static_fields: Vec<Value>,
    pub(in crate::execution) objects: Vec<ObjectRecord>,
    pub(in crate::execution) next_object_id: u64,
    pub(in crate::execution) frames: Vec<IntFrame>,
    pub(in crate::execution) outcome: MachineOutcome,
    pub(in crate::execution) pending_host_call: Option<PendingHostCall>,
    pub(in crate::execution) next_request_sequence: u64,
}

pub(in crate::execution) struct SchedulerCheckpointCandidate {
    pub(in crate::execution) class_initialization: class_init::States,
    pub(in crate::execution) ui: Option<ui::UiState>,
    pub(in crate::execution) static_fields: Vec<Value>,
    pub(in crate::execution) objects: Vec<ObjectRecord>,
    pub(in crate::execution) next_object_id: u64,
    pub(in crate::execution) monitors: Vec<Option<MonitorRecord>>,
    pub(in crate::execution) contexts: Vec<SchedulerContext>,
    pub(in crate::execution) ready: VecDeque<u64>,
    pub(in crate::execution) selected: Option<u64>,
    pub(in crate::execution) remaining_quantum: u8,
    pub(in crate::execution) next_thread_id: u64,
    pub(in crate::execution) next_timer_sequence: u64,
    pub(in crate::execution) next_request_sequence: u64,
}

pub(in crate::execution) struct CheckpointState<'a> {
    pub(in crate::execution) static_fields: &'a [Value],
    pub(in crate::execution) objects: &'a [ObjectRecord],
    pub(in crate::execution) frames: &'a [IntFrame],
    pub(in crate::execution) outcome: MachineOutcome,
    pub(in crate::execution) pending_host_call: Option<PendingHostCall>,
    pub(in crate::execution) next_request_sequence: u64,
}

pub(in crate::execution) struct SchedulerCheckpointState<'a> {
    pub(in crate::execution) ui: Option<&'a ui::UiState>,
    pub(in crate::execution) static_fields: &'a [Value],
    pub(in crate::execution) objects: &'a [ObjectRecord],
    pub(in crate::execution) monitors: &'a [Option<MonitorRecord>],
    pub(in crate::execution) contexts: &'a [SchedulerContext],
    pub(in crate::execution) ready: &'a VecDeque<u64>,
    pub(in crate::execution) selected: Option<u64>,
    pub(in crate::execution) remaining_quantum: u8,
    pub(in crate::execution) next_thread_id: u64,
    pub(in crate::execution) next_timer_sequence: u64,
    pub(in crate::execution) next_request_sequence: u64,
}

pub(in crate::execution) fn decode_checkpoint(
    program: &IntProgram,
    identity: &ProgramIdentity,
    image: &[u8],
) -> Result<CheckpointCandidate, CheckpointError> {
    let features = HeapFeatures::of(program);
    if image.len() > features.limit(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    if image.len() < CHECKPOINT_HEADER_LEN || &image[..8] != CHECKPOINT_MAGIC {
        return Err(CheckpointError::InvalidHeader);
    }
    let format_version = u16::from_be_bytes(image[8..10].try_into().expect("header slice"));
    let explicit_ids = format_version == EXPLICIT_HEAP_FORMAT_VERSION;
    if !explicit_ids && format_version != features.format() {
        return Err(CheckpointError::UnsupportedFormatVersion);
    }
    let runtime_version = u16::from_be_bytes(image[10..12].try_into().expect("header slice"));
    if runtime_version
        != if explicit_ids {
            features.runtime().max(EXPLICIT_HEAP_RUNTIME_VERSION)
        } else {
            features.runtime()
        }
    {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    let payload_len = u32::from_be_bytes(image[12..16].try_into().expect("header slice")) as usize;
    if payload_len != image.len() - CHECKPOINT_HEADER_LEN {
        return Err(CheckpointError::InvalidLength);
    }
    let expected_checksum = u32::from_be_bytes(image[16..20].try_into().expect("header slice"));
    if crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]) != expected_checksum {
        return Err(CheckpointError::ChecksumMismatch);
    }

    let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
    reader.explicit_ids = explicit_ids;
    reader.floats = features.floats;
    reader.doubles = features.doubles;
    verify_program_identity(&mut reader, identity)?;
    let outcome_tag = reader.u8()?;
    let next_request_sequence = reader.u64()?;
    if next_request_sequence == 0 {
        return Err(CheckpointError::InvalidEncoding);
    }
    let pending_record = match outcome_tag {
        0 => None,
        1 => {
            let operation = match reader.u8()? {
                1 => HostOperation::Echo,
                _ => return Err(CheckpointError::UnsupportedState),
            };
            let sequence = reader.u64()?;
            let argument = reader.i32()?;
            let call_site_pc = reader.u16()?;
            if sequence == 0
                || sequence == u64::MAX
                || sequence.checked_add(1) != Some(next_request_sequence)
            {
                return Err(CheckpointError::InvalidEncoding);
            }
            Some((operation, argument, sequence, call_site_pc))
        }
        _ => return Err(CheckpointError::InvalidEncoding),
    };

    let static_fields = decode_field_values(&mut reader, program.fields.len())?;

    let class_initialization = class_init::decode(&mut reader, program)?;
    let object_count = bounded_count(reader.u16()?, DEFAULT_HEAP_OBJECT_RECORDS)?;
    let next_object_id = if explicit_ids {
        reader.u64()?
    } else {
        object_count as u64 + 1
    };
    let mut objects = Vec::new();
    objects
        .try_reserve_exact(object_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut budget = HeapDecodeBudget::default();
    for index in 0..object_count {
        objects.push(decode_object_record(
            &mut reader,
            index + 1,
            &program.class_environment,
            features,
            &mut budget,
        )?);
    }
    validate_heap_counter(&objects, next_object_id)?;
    let frame_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
    if frame_count == 0 {
        return Err(CheckpointError::InvalidFrame);
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(frame_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..frame_count {
        let method_id = reader.u16()?;
        let method = program
            .methods
            .get(method_id)
            .ok_or(CheckpointError::InvalidFrame)?;
        let next_pc = reader.u16()?;
        let position = method
            .instructions
            .binary_search_by_key(&next_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        let call_site_pc = match reader.u8()? {
            0 => None,
            1 => Some(reader.u16()?),
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let invocation_receiver = match reader.u8()? {
            0 => None,
            1 => Some(reader.object_id()?),
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let local_count = bounded_count(reader.u16()?, MAX_TYPED_LOCALS)?;
        if local_count != method.max_locals {
            return Err(CheckpointError::InvalidFrame);
        }
        let mut locals = Vec::new();
        locals
            .try_reserve_exact(local_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..local_count {
            locals.push(decode_value(&mut reader, true)?);
        }
        let stack_count = bounded_count(reader.u16()?, MAX_STACK)?;
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(stack_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..stack_count {
            stack.push(decode_value(&mut reader, false)?.expect("nonempty stack value"));
        }
        if runtime_stack_words(&stack) > method.max_stack {
            return Err(CheckpointError::InvalidFrame);
        }
        frames.push(IntFrame {
            method: method_id,
            position,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized: false,
            stack,
            locals,
        });
    }
    reader.finish()?;
    let (outcome, pending_host_call) = match pending_record {
        None => (MachineOutcome::Running, None),
        Some((operation, argument, sequence, call_site_pc)) => {
            let frame = frames.last().ok_or(CheckpointError::InvalidFrame)?;
            let method = program
                .methods
                .get(frame.method)
                .ok_or(CheckpointError::InvalidFrame)?;
            let continuation_pc = method
                .instructions
                .get(frame.position)
                .ok_or(CheckpointError::InvalidFrame)?
                .pc;
            (
                MachineOutcome::AwaitingHost,
                Some(PendingHostCall {
                    operation,
                    argument,
                    sequence,
                    caller_method: frame.method,
                    call_site_pc,
                    continuation_pc,
                }),
            )
        }
    };
    Ok(CheckpointCandidate {
        class_initialization,
        static_fields,
        objects,
        next_object_id,
        frames,
        outcome,
        pending_host_call,
        next_request_sequence,
    })
}

pub(in crate::execution) fn bounded_count(
    count: usize,
    maximum: usize,
) -> Result<usize, CheckpointError> {
    if count > maximum {
        Err(CheckpointError::InputTooLarge)
    } else {
        Ok(count)
    }
}

pub(in crate::execution) fn decode_value(
    reader: &mut CheckpointReader<'_>,
    allow_empty: bool,
) -> Result<Option<Value>, CheckpointError> {
    match reader.u8()? {
        0 if allow_empty => Ok(None),
        0 => Err(CheckpointError::InvalidEncoding),
        1 => Ok(Some(Value::Int(reader.i32()?))),
        2 => Ok(Some(Value::Null)),
        3 => Ok(Some(Value::Object(reader.object_id()?))),
        4 => Ok(Some(Value::Long(reader.i64()?))),
        5 if reader.floats => Ok(Some(Value::Float(reader.i32()? as u32))),
        6 if reader.doubles => Ok(Some(Value::Double(reader.u64()?))),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}

pub(in crate::execution) fn class_tag(class: ClassId) -> u16 {
    match class {
        ClassId::User(index @ 0..=63) => 0x0100 + index,
        ClassId::TypedArray(index @ 0..=255) => 0x0200 + index,
        ClassId::User(index) => 0x1000 + index,
        ClassId::TypedArray(index) => 0x2000 + index,
        ClassId::Object => 1,
        ClassId::Runnable => 61,
        ClassId::Throwable => 2,
        ClassId::Exception => 3,
        ClassId::RuntimeException => 4,
        ClassId::NullPointerException => 5,
        ClassId::IllegalMonitorStateException => 6,
        ClassId::Thread => 31,
        ClassId::IllegalThreadStateException => 32,
        ClassId::InterruptedException => 33,
        ClassId::RecordStore => 34,
        ClassId::RecordStoreException => 35,
        ClassId::RecordStoreNotFoundException => 36,
        ClassId::RecordStoreNotOpenException => 37,
        ClassId::RecordStoreFullException => 38,
        ClassId::InvalidRecordIdException => 39,
        ClassId::Midlet => 7,
        ClassId::MidletStateChangeException => 8,
        ClassId::IntArray => 9,
        ClassId::ByteArray => 10,
        ClassId::BooleanArray => 44,
        ClassId::CharArray => 24,
        ClassId::ShortArray => 77,
        ClassId::LongArray => 78,
        ClassId::FloatArray => 79,
        ClassId::DoubleArray => 80,
        ClassId::ObjectArray => 28,
        ClassId::String => 25,
        ClassId::OutputStream => 26,
        ClassId::ByteArrayOutputStream => 27,
        ClassId::IndexOutOfBoundsException => 11,
        ClassId::ArrayIndexOutOfBoundsException => 12,
        ClassId::NegativeArraySizeException => 13,
        ClassId::ArrayStoreException => 14,
        ClassId::Image => 15,
        ClassId::Graphics => 16,
        ClassId::Font => 81,
        ClassId::StringIndexOutOfBoundsException => 82,
        ClassId::Error => 83,
        ClassId::NoClassDefFoundError => 84,
        ClassId::IllegalArgumentException => 17,
        ClassId::IllegalStateException => 18,
        ClassId::ArithmeticException => 19,
        ClassId::ClassCastException => 23,
        ClassId::NumberFormatException => 48,
        ClassId::Display => 20,
        ClassId::Displayable => 21,
        ClassId::Canvas => 22,
        ClassId::GameCanvas => 40,
        ClassId::Layer => 113,
        ClassId::Sprite => 114,
        ClassId::Form => 41,
        ClassId::StringItem => 42,
        ClassId::TextField => 43,
        ClassId::ChoiceGroup => 45,
        ClassId::Alert => 46,
        ClassId::AlertType => 47,
        ClassId::StringBuffer => 49,
        ClassId::IoException => 50,
        ClassId::EofException => 51,
        ClassId::InputStream => 52,
        ClassId::ByteArrayInputStream => 53,
        ClassId::PackageInputStream => 96,
        ClassId::DataInputStream => 54,
        ClassId::DataInput => 55,
        ClassId::UtfDataFormatException => 56,
        ClassId::DataOutputStream => 57,
        ClassId::DataOutput => 58,
        ClassId::Class => 59,
        ClassId::ClassNotFoundException => 60,
        ClassId::Screen => 62,
        ClassId::Item => 63,
        ClassId::ItemStateListener => 64,
        ClassId::Choice => 65,
        ClassId::Timer => 66,
        ClassId::TimerTask => 67,
        ClassId::List => 68,
        ClassId::MediaManager => 69,
        ClassId::Player => 70,
        ClassId::PcmPlayer => 71,
        ClassId::PlayerListener => 72,
        ClassId::MediaException => 73,
        ClassId::Controllable => 74,
        ClassId::MediaControl => 75,
        ClassId::VolumeControl => 76,
        ClassId::InstantiationException => 85,
        ClassId::IllegalAccessException => 86,
        ClassId::Math => 87,
        ClassId::BoxedLong => 88,
        ClassId::BoxedInteger => 89,
        ClassId::BoxedByte => 119,
        ClassId::PrintStream => 90,
        ClassId::System => 91,
        ClassId::Random => 92,
        ClassId::Enumeration => 93,
        ClassId::NoSuchElementException => 94,
        ClassId::Reader => 95,
        ClassId::InputStreamReader => 97,
        ClassId::Reference => 99,
        ClassId::WeakReference => 100,
        ClassId::Vector => 109,
        ClassId::Stack => 115,
        ClassId::EmptyStackException => 116,
        ClassId::VectorEnumeration => 117,
        ClassId::Hashtable => 118,
        ClassId::RecordEnumeration => 120,
        ClassId::RecordEnumerationImpl => 121,
        ClassId::RecordFilter => 122,
        ClassId::RecordComparator => 123,
        ClassId::Writer => 98,
        ClassId::Connection => 101,
        ClassId::InputConnection => 102,
        ClassId::OutputConnection => 103,
        ClassId::StreamConnection => 104,
        ClassId::ContentConnection => 105,
        ClassId::HttpConnection => 106,
        ClassId::HttpConnectionImpl => 107,
        ClassId::Connector => 108,
        ClassId::HttpInputStream => 110,
        ClassId::SecurityException => 111,
        ClassId::ConnectionNotFoundException => 112,
        ClassId::Command => 29,
        ClassId::CommandListener => 30,
    }
}

pub(in crate::execution) fn class_from_tag(
    tag: usize,
    environment: &ClassEnvironment,
) -> Result<ClassId, CheckpointError> {
    match tag {
        1 => Ok(ClassId::Object),
        2 => Ok(ClassId::Throwable),
        3 => Ok(ClassId::Exception),
        4 => Ok(ClassId::RuntimeException),
        5 => Ok(ClassId::NullPointerException),
        6 => Ok(ClassId::IllegalMonitorStateException),
        31 => Ok(ClassId::Thread),
        32 => Ok(ClassId::IllegalThreadStateException),
        33 => Ok(ClassId::InterruptedException),
        34..=39 => {
            let id = match tag {
                34 => ClassId::RecordStore,
                35 => ClassId::RecordStoreException,
                36 => ClassId::RecordStoreNotFoundException,
                37 => ClassId::RecordStoreNotOpenException,
                38 => ClassId::RecordStoreFullException,
                39 => ClassId::InvalidRecordIdException,
                _ => unreachable!(),
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        7 => environment
            .class(ClassId::Midlet)
            .map(|_| ClassId::Midlet)
            .ok_or(CheckpointError::InvalidObjectGraph),
        8 => environment
            .class(ClassId::MidletStateChangeException)
            .map(|_| ClassId::MidletStateChangeException)
            .ok_or(CheckpointError::InvalidObjectGraph),
        9 => Ok(ClassId::IntArray),
        10 => Ok(ClassId::ByteArray),
        44 => Ok(ClassId::BooleanArray),
        24 => Ok(ClassId::CharArray),
        77 => Ok(ClassId::ShortArray),
        78 => Ok(ClassId::LongArray),
        79 => Ok(ClassId::FloatArray),
        80 => Ok(ClassId::DoubleArray),
        28 => Ok(ClassId::ObjectArray),
        25 => Ok(ClassId::String),
        26 | 27 => {
            let id = if tag == 26 {
                ClassId::OutputStream
            } else {
                ClassId::ByteArrayOutputStream
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        11 => Ok(ClassId::IndexOutOfBoundsException),
        12 => Ok(ClassId::ArrayIndexOutOfBoundsException),
        13 => Ok(ClassId::NegativeArraySizeException),
        14 => Ok(ClassId::ArrayStoreException),
        15 => Ok(ClassId::Image),
        16 => Ok(ClassId::Graphics),
        81 => Ok(ClassId::Font),
        82 => Ok(ClassId::StringIndexOutOfBoundsException),
        83 => Ok(ClassId::Error),
        84 => Ok(ClassId::NoClassDefFoundError),
        17 => Ok(ClassId::IllegalArgumentException),
        18 => Ok(ClassId::IllegalStateException),
        19 => Ok(ClassId::ArithmeticException),
        48 => environment
            .class(ClassId::NumberFormatException)
            .map(|_| ClassId::NumberFormatException)
            .ok_or(CheckpointError::InvalidObjectGraph),
        49 => environment
            .class(ClassId::StringBuffer)
            .map(|_| ClassId::StringBuffer)
            .ok_or(CheckpointError::InvalidObjectGraph),
        88 | 89 => {
            let class = if tag == 88 {
                ClassId::BoxedLong
            } else {
                ClassId::BoxedInteger
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        119 => environment
            .class(ClassId::BoxedByte)
            .map(|_| ClassId::BoxedByte)
            .ok_or(CheckpointError::InvalidObjectGraph),
        90 | 91 => {
            let class = if tag == 90 {
                ClassId::PrintStream
            } else {
                ClassId::System
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        92 => environment
            .class(ClassId::Random)
            .map(|_| ClassId::Random)
            .ok_or(CheckpointError::InvalidObjectGraph),
        95 => environment
            .class(ClassId::Reader)
            .map(|_| ClassId::Reader)
            .ok_or(CheckpointError::InvalidObjectGraph),
        97 => environment
            .class(ClassId::InputStreamReader)
            .map(|_| ClassId::InputStreamReader)
            .ok_or(CheckpointError::InvalidObjectGraph),
        99 => environment
            .class(ClassId::Reference)
            .map(|_| ClassId::Reference)
            .ok_or(CheckpointError::InvalidObjectGraph),
        100 => environment
            .class(ClassId::WeakReference)
            .map(|_| ClassId::WeakReference)
            .ok_or(CheckpointError::InvalidObjectGraph),
        115 => environment
            .class(ClassId::Stack)
            .map(|_| ClassId::Stack)
            .ok_or(CheckpointError::InvalidObjectGraph),
        118 => environment
            .class(ClassId::Hashtable)
            .map(|_| ClassId::Hashtable)
            .ok_or(CheckpointError::InvalidObjectGraph),
        120..=123 => {
            let id = match tag {
                120 => ClassId::RecordEnumeration,
                121 => ClassId::RecordEnumerationImpl,
                122 => ClassId::RecordFilter,
                123 => ClassId::RecordComparator,
                _ => unreachable!(),
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        117 => environment
            .class(ClassId::VectorEnumeration)
            .map(|_| ClassId::VectorEnumeration)
            .ok_or(CheckpointError::InvalidObjectGraph),
        116 => environment
            .class(ClassId::EmptyStackException)
            .map(|_| ClassId::EmptyStackException)
            .ok_or(CheckpointError::InvalidObjectGraph),
        109 => environment
            .class(ClassId::Vector)
            .map(|_| ClassId::Vector)
            .ok_or(CheckpointError::InvalidObjectGraph),
        98 => environment
            .class(ClassId::Writer)
            .map(|_| ClassId::Writer)
            .ok_or(CheckpointError::InvalidObjectGraph),
        101..=108 | 110..=112 => {
            let class = match tag {
                101 => ClassId::Connection,
                102 => ClassId::InputConnection,
                103 => ClassId::OutputConnection,
                104 => ClassId::StreamConnection,
                105 => ClassId::ContentConnection,
                106 => ClassId::HttpConnection,
                107 => ClassId::HttpConnectionImpl,
                108 => ClassId::Connector,
                110 => ClassId::HttpInputStream,
                111 => ClassId::SecurityException,
                112 => ClassId::ConnectionNotFoundException,
                _ => unreachable!(),
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        96 => environment
            .class(ClassId::PackageInputStream)
            .map(|_| ClassId::PackageInputStream)
            .ok_or(CheckpointError::InvalidObjectGraph),
        93 | 94 => {
            let class = if tag == 93 {
                ClassId::Enumeration
            } else {
                ClassId::NoSuchElementException
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        50..=58 => {
            let class = match tag {
                50 => ClassId::IoException,
                51 => ClassId::EofException,
                52 => ClassId::InputStream,
                53 => ClassId::ByteArrayInputStream,
                54 => ClassId::DataInputStream,
                55 => ClassId::DataInput,
                56 => ClassId::UtfDataFormatException,
                57 => ClassId::DataOutputStream,
                _ => ClassId::DataOutput,
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        23 => Ok(ClassId::ClassCastException),
        20 => Ok(ClassId::Display),
        21 => Ok(ClassId::Displayable),
        22 => Ok(ClassId::Canvas),
        40 => environment
            .class(ClassId::GameCanvas)
            .map(|_| ClassId::GameCanvas)
            .ok_or(CheckpointError::InvalidObjectGraph),
        113 | 114 => {
            let class = if tag == 113 {
                ClassId::Layer
            } else {
                ClassId::Sprite
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        41..=43 | 45..=47 => {
            let class = match tag {
                41 => ClassId::Form,
                42 => ClassId::StringItem,
                43 => ClassId::TextField,
                45 => ClassId::ChoiceGroup,
                46 => ClassId::Alert,
                _ => ClassId::AlertType,
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        29 => environment
            .class(ClassId::Command)
            .map(|_| ClassId::Command)
            .ok_or(CheckpointError::InvalidObjectGraph),
        30 | 59..=76 | 85..=87 => {
            let id = match tag {
                30 => ClassId::CommandListener,
                59 => ClassId::Class,
                60 => ClassId::ClassNotFoundException,
                61 => ClassId::Runnable,
                62 => ClassId::Screen,
                63 => ClassId::Item,
                64 => ClassId::ItemStateListener,
                65 => ClassId::Choice,
                66 => ClassId::Timer,
                67 => ClassId::TimerTask,
                68 => ClassId::List,
                69 => ClassId::MediaManager,
                70 => ClassId::Player,
                71 => ClassId::PcmPlayer,
                72 => ClassId::PlayerListener,
                73 => ClassId::MediaException,
                74 => ClassId::Controllable,
                75 => ClassId::MediaControl,
                76 => ClassId::VolumeControl,
                85 => ClassId::InstantiationException,
                86 => ClassId::IllegalAccessException,
                _ => ClassId::Math,
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        0x0100..=0x013f | 0x1040..=0x17ff => {
            let base = if tag < 0x1000 { 0x0100 } else { 0x1000 };
            let id = ClassId::User((tag - base) as u16);
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        0x0200..=0x02ff | 0x2100..=0x2fff => {
            let base = if tag < 0x2000 { 0x0200 } else { 0x2000 };
            let id = ClassId::TypedArray((tag - base) as u16);
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        _ => Err(CheckpointError::InvalidObjectGraph),
    }
}

pub(in crate::execution) fn encode_instance_fields(
    writer: &mut CheckpointWriter,
    fields: &[Value],
) -> Result<(), CheckpointError> {
    writer.u16(fields.len())?;
    for value in fields {
        encode_value(writer, Some(*value))?;
    }
    Ok(())
}

pub(in crate::execution) fn decode_field_values(
    reader: &mut CheckpointReader<'_>,
    limit: usize,
) -> Result<Vec<Value>, CheckpointError> {
    let field_count = bounded_count(reader.u16()?, limit)?;
    let mut fields = Vec::new();
    fields
        .try_reserve_exact(field_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..field_count {
        fields.push(decode_value(reader, false)?.expect("nonempty field value"));
    }
    Ok(fields)
}

pub(in crate::execution) fn encode_object_record(
    writer: &mut CheckpointWriter,
    id: usize,
    object: &ObjectRecord,
    features: HeapFeatures,
) -> Result<(), CheckpointError> {
    if object.class == ClassId::CommandListener {
        return Err(CheckpointError::UnsupportedState);
    }
    if !writer.explicit_ids && object.id.0 != id as u64 {
        return Err(CheckpointError::UnsupportedState);
    }
    writer.object_id(object.id)?;
    writer.u16(usize::from(class_tag(object.class)))?;
    writer.u8(u8::from(object.construction_complete))?;
    if (!features.byte_io
        && (byte_io::is_class(object.class) || byte_input::is_class(object.class)))
        || (!features.commands && object.class == ClassId::Command)
        || (!features.threads
            && matches!(
                object.class,
                ClassId::Thread
                    | ClassId::IllegalThreadStateException
                    | ClassId::InterruptedException
            ))
        || (!features.strings && object.class == ClassId::String)
        || (!features.string_buffers && object.class == ClassId::StringBuffer)
        || (!features.random && object.class == ClassId::Random)
        || (!features.reference_checks && object.class == ClassId::ClassCastException)
        || (!features.arithmetic_faults && object.class == ClassId::ArithmeticException)
        || (!features.allows_number_format_exception_objects()
            && object.class == ClassId::NumberFormatException)
        || (!features.arrays
            && (is_array_class(object.class)
                || (is_array_exception(object.class)
                    && !((features.strings || features.forms)
                        && object.class == ClassId::IndexOutOfBoundsException))))
        || (!features.char_arrays && object.class == ClassId::CharArray)
        || (!features.short_arrays && object.class == ClassId::ShortArray)
        || (!features.wide_arrays && is_wide_array(object.class))
        || (!features.fonts && font::is_class(object.class))
        || (!features.boolean_arrays && object.class == ClassId::BooleanArray)
        || (!features.object_arrays && object.class == ClassId::ObjectArray)
        || (!features.typed_arrays && matches!(object.class, ClassId::TypedArray(_)))
        || (!features.arraycopy
            && !features.typed_arrays
            && object.class == ClassId::ArrayStoreException)
        || (!features.lcdui
            && is_lcdui_class(object.class)
            && !((features.byte_io
                || features.rms
                || features.text_fields
                || features.timers
                || features.device_lights
                || features.media)
                && object.class == ClassId::IllegalArgumentException)
            && !((features.forms || features.timers || features.media)
                && object.class == ClassId::IllegalStateException))
        || (!features.ui && ui::is_ui_class(object.class))
        || (!features.rms_enumerations && object.class == ClassId::RecordEnumerationImpl)
    {
        return Err(CheckpointError::UnsupportedState);
    }
    match &object.body {
        ObjectBody::PackageInput(state) if object.class == ClassId::PackageInputStream => {
            state.encode(writer)?;
        }
        ObjectBody::String { value, interned }
            if features.strings && object.class == ClassId::String =>
        {
            writer.u8(u8::from(*interned))?;
            writer.u32(value.as_units().len())?;
            for unit in value.as_units() {
                writer.u16(usize::from(*unit))?;
            }
        }
        ObjectBody::StringBuffer(state)
            if features.string_buffers && object.class == ClassId::StringBuffer =>
        {
            if state.capacity < state.units.len()
                || state.capacity > string_buffer::MAX_BUFFER_BYTES / 2
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            writer.u32(state.capacity)?;
            writer.u32(state.units.len())?;
            for unit in &state.units {
                writer.u16(usize::from(*unit))?;
            }
        }
        ObjectBody::Display { midlet } if features.ui && object.class == ClassId::Display => {
            writer.object_id(*midlet)?;
        }
        ObjectBody::Form(_)
        | ObjectBody::List(_)
        | ObjectBody::StringItem(_)
        | ObjectBody::TextField(_)
        | ObjectBody::ChoiceGroup(_)
        | ObjectBody::Alert(_)
            if features.forms =>
        {
            form::encode(writer, &object.body, features)?;
        }
        ObjectBody::Player(player) if features.media && object.class == ClassId::PcmPlayer => {
            media::encode(writer, player)?;
        }
        ObjectBody::RecordStore { name, opens }
            if features.rms && object.class == ClassId::RecordStore =>
        {
            rms::encode_body(writer, name, *opens)?;
        }
        ObjectBody::RecordEnumeration(state)
            if features.rms_enumerations && object.class == ClassId::RecordEnumerationImpl =>
        {
            rms_enumeration::encode(writer, state)?;
        }
        ObjectBody::Image(_) if features.lcdui && object.class == ClassId::Image => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Graphics { .. } if features.lcdui && object.class == ClassId::Graphics => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Font(_) if features.fonts && object.class == ClassId::Font => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Instance(fields)
            if !is_array_class(object.class) && !is_lcdui_object_class(object.class) =>
        {
            encode_instance_fields(writer, fields)?;
        }
        ObjectBody::IntArray(values) if features.arrays && object.class == ClassId::IntArray => {
            writer.u32(values.len())?;
            for value in values {
                writer.i32(*value)?;
            }
        }
        ObjectBody::ByteArray(values) if features.arrays && object.class == ClassId::ByteArray => {
            writer.u32(values.len())?;
            for value in values {
                writer.u8(*value as u8)?;
            }
        }
        ObjectBody::BooleanArray(values)
            if features.boolean_arrays && object.class == ClassId::BooleanArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u8(u8::from(*value))?;
            }
        }
        ObjectBody::CharArray(values)
            if features.char_arrays && object.class == ClassId::CharArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u16(usize::from(*value))?;
            }
        }
        ObjectBody::ShortArray(values)
            if features.short_arrays && object.class == ClassId::ShortArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u16(usize::from(*value as u16))?;
            }
        }
        ObjectBody::LongArray(values)
            if features.wide_arrays && object.class == ClassId::LongArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.i64(*value)?;
            }
        }
        ObjectBody::FloatArray(values)
            if features.wide_arrays && object.class == ClassId::FloatArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.i32(*value as i32)?;
            }
        }
        ObjectBody::DoubleArray(values)
            if features.wide_arrays && object.class == ClassId::DoubleArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u64(*value)?;
            }
        }
        ObjectBody::ReferenceArray(values) if is_reference_array_class(object.class) => {
            writer.u32(values.len())?;
            for value in values {
                writer.object_id(*value)?;
            }
        }
        _ => return Err(CheckpointError::InvalidObjectGraph),
    }
    match &object.throwable_trace {
        None => writer.u8(0),
        Some(trace) => {
            writer.u8(1)?;
            writer.u16(trace.len())?;
            for frame in trace.iter() {
                writer.u16(frame.method_id)?;
                writer.u16(frame.pc)?;
            }
            Ok(())
        }
    }
}

pub(in crate::execution) fn decode_primitive_array<const BYTES: usize, T>(
    raw: &[u8],
    decode: impl Fn([u8; BYTES]) -> T,
) -> Result<Box<[T]>, CheckpointError> {
    let (elements, remaining) = raw.as_chunks::<BYTES>();
    debug_assert!(remaining.is_empty());
    let mut values = Vec::new();
    values
        .try_reserve_exact(elements.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    values.extend(elements.iter().copied().map(decode));
    Ok(values.into_boxed_slice())
}

pub(in crate::execution) fn decode_object_record(
    reader: &mut CheckpointReader<'_>,
    expected_id: usize,
    environment: &ClassEnvironment,
    features: HeapFeatures,
    budget: &mut HeapDecodeBudget,
) -> Result<ObjectRecord, CheckpointError> {
    let id = reader.object_id()?;
    if id.0 == 0 || (!reader.explicit_ids && id.0 != expected_id as u64) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let class = class_from_tag(reader.u16()?, environment)?;
    let construction_complete = match reader.u8()? {
        0 => false,
        1 => true,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    if (!features.byte_io && (byte_io::is_class(class) || byte_input::is_class(class)))
        || (!features.commands && class == ClassId::Command)
        || (!features.threads
            && matches!(
                class,
                ClassId::Thread
                    | ClassId::IllegalThreadStateException
                    | ClassId::InterruptedException
            ))
        || (!features.strings && class == ClassId::String)
        || (!features.string_buffers && class == ClassId::StringBuffer)
        || (!features.random && class == ClassId::Random)
        || (!features.reference_checks && class == ClassId::ClassCastException)
        || (!features.arithmetic_faults && class == ClassId::ArithmeticException)
        || (!features.allows_number_format_exception_objects()
            && class == ClassId::NumberFormatException)
        || (!features.arrays
            && (is_array_class(class)
                || (is_array_exception(class)
                    && !((features.strings || features.forms)
                        && class == ClassId::IndexOutOfBoundsException))))
        || (!features.char_arrays && class == ClassId::CharArray)
        || (!features.short_arrays && class == ClassId::ShortArray)
        || (!features.wide_arrays && is_wide_array(class))
        || (!features.fonts && font::is_class(class))
        || (!features.boolean_arrays && class == ClassId::BooleanArray)
        || (!features.object_arrays && class == ClassId::ObjectArray)
        || (!features.typed_arrays && matches!(class, ClassId::TypedArray(_)))
        || (!features.arraycopy && !features.typed_arrays && class == ClassId::ArrayStoreException)
        || (!features.lcdui
            && is_lcdui_class(class)
            && !((features.byte_io
                || features.rms
                || features.text_fields
                || features.timers
                || features.device_lights
                || features.media)
                && class == ClassId::IllegalArgumentException)
            && !((features.forms || features.timers || features.media)
                && class == ClassId::IllegalStateException))
        || (!features.ui && ui::is_ui_class(class))
        || (!features.rms_enumerations && class == ClassId::RecordEnumerationImpl)
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if matches!(class, ClassId::User(_)) {
        if let Some(limit) = user_instance_field_slot_limit(budget.object_record_limit) {
            let field_slots = environment
                .class(class)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .instance_layout
                .len();
            budget.user_instance_field_slots = budget
                .user_instance_field_slots
                .checked_add(field_slots)
                .filter(|total| *total <= limit)
                .ok_or(CheckpointError::InputTooLarge)?;
        }
    }
    let body = if class == ClassId::PackageInputStream {
        ObjectBody::PackageInput(package_input::State::decode(reader)?)
    } else if class == ClassId::String {
        if !features.strings || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let interned = match reader.u8()? {
            0 => false,
            1 => true,
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let length = bounded_count(reader.u32()?, strings::MAX_STRING_BYTES / 2)?;
        let bytes = length
            .checked_mul(2)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.string_bytes = budget
            .string_bytes
            .checked_add(bytes)
            .filter(|n| *n <= strings::MAX_STRING_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = reader.take(bytes)?;
        let mut units = Vec::new();
        units
            .try_reserve_exact(length)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for pair in raw.as_chunks::<2>().0 {
            units.push(u16::from_be_bytes(*pair));
        }
        let value =
            JavaString::from_owned_units(units).map_err(|_| CheckpointError::InvalidObjectGraph)?;
        ObjectBody::String { value, interned }
    } else if class == ClassId::StringBuffer {
        if !features.string_buffers || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let capacity = bounded_count(reader.u32()?, string_buffer::MAX_BUFFER_BYTES / 2)?;
        let length = bounded_count(reader.u32()?, capacity)?;
        let bytes = length
            .checked_mul(2)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.string_buffer_bytes = budget
            .string_buffer_bytes
            .checked_add(
                capacity
                    .checked_mul(2)
                    .ok_or(CheckpointError::InputTooLarge)?,
            )
            .filter(|total| *total <= string_buffer::MAX_BUFFER_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = reader.take(bytes)?;
        let mut units = Vec::new();
        units
            .try_reserve_exact(length)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for pair in raw.as_chunks::<2>().0 {
            units.push(u16::from_be_bytes(*pair));
        }
        ObjectBody::StringBuffer(string_buffer::State::from_checkpoint(units, capacity)?)
    } else if class == ClassId::Display {
        if !features.ui || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        ObjectBody::Display {
            midlet: reader.object_id()?,
        }
    } else if let Some(base) = form::storage_class(environment, class) {
        if !features.forms || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let field_limit = environment
            .class(class)
            .expect("decoded class")
            .instance_layout
            .len();
        form::decode(
            reader,
            base,
            features,
            field_limit,
            budget.object_record_limit,
        )?
    } else if class == ClassId::PcmPlayer {
        if !features.media || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        ObjectBody::Player(media::decode(
            reader,
            &mut budget.audio_bytes,
            media::uses_listeners(environment),
        )?)
    } else if class == ClassId::RecordStore {
        if !features.rms || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        rms::decode_body(reader)?
    } else if class == ClassId::RecordEnumerationImpl {
        if !features.rms_enumerations || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        ObjectBody::RecordEnumeration(rms_enumeration::decode(reader, budget)?)
    } else if is_lcdui_object_class(class) {
        if !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        lcdui::decode_body(reader, class, budget, features.ui, features.fonts)?
    } else if is_array_class(class) {
        if !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let kind = ArrayKind::of_class(class).expect("decoded array class");
        let length = bounded_count(
            reader.u32()?,
            kind.element_limit(budget.object_record_limit),
        )?;
        let element_bytes = kind.element_bytes();
        let bytes = length
            .checked_mul(element_bytes)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.array_bytes = budget
            .array_bytes
            .checked_add(bytes)
            .filter(|total| *total <= MAX_ARRAY_PAYLOAD_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = if is_reference_array_class(class) {
            &[][..]
        } else {
            reader.take(bytes)?
        };
        if class == ClassId::IntArray {
            ObjectBody::IntArray(decode_primitive_array(raw, i32::from_be_bytes)?)
        } else if class == ClassId::BooleanArray {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for byte in raw {
                match byte {
                    0 => values.push(false),
                    1 => values.push(true),
                    _ => return Err(CheckpointError::InvalidObjectGraph),
                }
            }
            ObjectBody::BooleanArray(values.into_boxed_slice())
        } else if class == ClassId::CharArray {
            ObjectBody::CharArray(decode_primitive_array(raw, u16::from_be_bytes)?)
        } else if class == ClassId::ShortArray {
            ObjectBody::ShortArray(decode_primitive_array(raw, i16::from_be_bytes)?)
        } else if class == ClassId::LongArray {
            ObjectBody::LongArray(decode_primitive_array(raw, i64::from_be_bytes)?)
        } else if class == ClassId::FloatArray {
            ObjectBody::FloatArray(decode_primitive_array(raw, u32::from_be_bytes)?)
        } else if class == ClassId::DoubleArray {
            ObjectBody::DoubleArray(decode_primitive_array(raw, u64::from_be_bytes)?)
        } else if is_reference_array_class(class) {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..length {
                values.push(reader.object_id()?);
            }
            ObjectBody::ReferenceArray(values.into_boxed_slice())
        } else {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            values.extend(raw.iter().map(|byte| *byte as i8));
            ObjectBody::ByteArray(values.into_boxed_slice())
        }
    } else {
        let field_limit = environment
            .class(class)
            .ok_or(CheckpointError::InvalidObjectGraph)?
            .instance_layout
            .len();
        ObjectBody::Instance(decode_field_values(reader, field_limit)?)
    };
    let throwable_trace = match reader.u8()? {
        0 => None,
        1 if !is_array_class(class) && !is_lcdui_object_class(class) => {
            let trace_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
            let mut trace = Vec::new();
            trace
                .try_reserve_exact(trace_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..trace_count {
                trace.push(ThrowableTraceFrame {
                    method_id: reader.u16()?,
                    pc: reader.u16()?,
                });
            }
            Some(trace.into_boxed_slice())
        }
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    Ok(ObjectRecord {
        id,
        class,
        construction_complete,
        throwable_trace,
        body,
    })
}

pub(in crate::execution) fn encode_scheduler_checkpoint(
    machine: &SchedulerMachine,
    identity: &ProgramIdentity,
) -> Result<Vec<u8>, CheckpointError> {
    if identity.preparation_mode != scheduler_preparation_mode(&machine.engine.program)
        || !checkpoint_identity_within_limits(identity)
    {
        return Err(CheckpointError::UnsupportedState);
    }
    class_init::validate(
        &machine.engine.program,
        &machine.engine.class_initialization,
        machine
            .contexts
            .iter()
            .map(|c| (c.id, c.frames.as_slice(), c.blocked)),
    )?;
    let features = HeapFeatures::of(&machine.engine.program);
    let limit = features.limit(identity);
    validate_heap_counter(&machine.engine.objects, machine.engine.next_object_id)?;
    let explicit_ids = machine.engine.needs_explicit_heap_ids();
    let format_version = if explicit_ids {
        EXPLICIT_HEAP_FORMAT_VERSION
    } else {
        features.format()
    };
    let mut payload = CheckpointWriter::new(limit - CHECKPOINT_HEADER_LEN);
    payload.explicit_ids = explicit_ids;
    encode_program_identity(&mut payload, identity)?;
    let expected_runtime = scheduler_runtime_version_with_heap_limit(
        &machine.engine.program,
        identity,
        machine.engine.object_record_limit,
    );
    let runtime_version = if explicit_ids {
        expected_runtime.max(SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION)
    } else if expected_runtime == SCHEDULER_THREAD_RUNTIME_VERSION
        || features.random
        || features.string_buffers
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.rms
        || features.sprite_collisions
        || features.fonts
        || features.class_initializers
        || is_midlet_runtime_version(&machine.engine.program, expected_runtime)
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.reference_checks
        || features.arithmetic_faults
    {
        expected_runtime
    } else if machine.contexts.len() > machine.engine.program.entries.len() {
        SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION
    } else {
        scheduler_runtime_version(&machine.engine.program, identity)
    };
    if runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION {
        encode_method_entries(&mut payload, &identity.callback_entries)?;
    }
    payload.u64(machine.selected.unwrap_or(0))?;
    payload.u8(machine.remaining_quantum)?;
    payload.u64(machine.next_thread_id)?;
    if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION {
        payload.u64(machine.next_timer_sequence)?;
    }
    if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION {
        payload.u64(machine.engine.next_request_sequence)?;
    }

    payload.u16(machine.ready.len())?;
    for thread_id in &machine.ready {
        payload.u64(*thread_id)?;
    }

    payload.u16(machine.engine.static_fields.len())?;
    for value in &machine.engine.static_fields {
        encode_value(&mut payload, Some(*value))?;
    }
    class_init::encode(&mut payload, &machine.engine.class_initialization)?;
    payload.u16(machine.engine.objects.len())?;
    if explicit_ids {
        payload.u64(machine.engine.next_object_id)?;
    }
    for (index, object) in machine.engine.objects.iter().enumerate() {
        encode_object_record(&mut payload, index + 1, object, features)?;
    }
    if features.ui {
        ui::encode(
            &mut payload,
            machine
                .engine
                .ui
                .as_ref()
                .ok_or(CheckpointError::UnsupportedState)?,
            ui::CheckpointFeatures {
                commands: features.commands,
                game_canvas: game_canvas_binding::uses(&machine.engine.program),
                item_events: features.item_events(),
                alerts: features.alerts,
                canvas_viewport: scheduler_checkpoint_has_canvas_viewport(
                    &machine.engine.program,
                    runtime_version,
                ),
                service_repaints: ui::uses_service_repaints(&machine.engine.program),
            },
        )?;
    }
    let active_monitors = machine
        .monitors
        .iter()
        .filter(|monitor| monitor.is_some())
        .count();
    payload.u16(active_monitors)?;
    for (index, monitor) in machine.monitors.iter().enumerate() {
        let Some(monitor) = monitor else {
            continue;
        };
        let owner = monitor
            .owner_thread
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if monitor.reentry_count == 0 {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        payload.object_id(
            machine
                .engine
                .objects
                .get(index)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .id,
        )?;
        payload.u64(owner)?;
        payload.u32(
            usize::try_from(monitor.reentry_count).map_err(|_| CheckpointError::InvalidEncoding)?,
        )?;
        payload.u16(monitor.entry_queue.len())?;
        for thread_id in &monitor.entry_queue {
            payload.u64(*thread_id)?;
        }
    }
    payload.u16(machine.contexts.len())?;
    let current_thread_enabled = java_thread::uses_current_thread(&machine.engine.program);
    for context in &machine.contexts {
        payload.u64(context.id)?;
        payload.u16(context.root_method)?;
        if features.threads {
            match (context.guest_thread, context.implicit_thread) {
                (Some(id), None) => {
                    payload.u8(1)?;
                    payload.object_id(id)?;
                }
                (None, Some(id)) if current_thread_enabled => {
                    payload.u8(2)?;
                    payload.object_id(id)?;
                }
                (None, None) => payload.u8(0)?,
                _ => return Err(CheckpointError::InvalidObjectGraph),
            }
        }
        match context.terminal {
            None => payload.u8(0)?,
            Some(SchedulerTerminalOutcome::Returned(value)) => {
                payload.u8(1)?;
                payload.i32(value)?;
            }
            Some(SchedulerTerminalOutcome::Uncaught(object)) => {
                payload.u8(2)?;
                payload.object_id(object)?;
            }
            Some(SchedulerTerminalOutcome::ReturnedVoid) => payload.u8(3)?,
            Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Cancelled)) => {
                payload.u8(4)?
            }
            Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Failed(code))) => {
                payload.u8(5)?;
                payload.u16(usize::from(code))?;
            }
        }
        match context.blocked {
            None => payload.u8(0)?,
            Some(SchedulerBlock::Monitor(object)) => {
                payload.u8(1)?;
                payload.object_id(object)?;
            }
            Some(SchedulerBlock::ServiceRepaints(canvas)) => {
                payload.u8(5)?;
                payload.object_id(canvas)?;
            }
            Some(SchedulerBlock::ClassInitialization(index)) => {
                payload.u8(4)?;
                payload.u16(usize::from(index))?;
            }
            Some(SchedulerBlock::Timer { deadline, sequence }) => {
                payload.u8(2)?;
                payload.u64(deadline)?;
                payload.u64(sequence)?;
            }
            Some(SchedulerBlock::Host(pending)) => {
                payload.u8(3)?;
                payload.u64(pending.sequence)?;
                payload.i32(pending.argument)?;
                payload.u16(pending.caller_method)?;
                payload.u16(pending.call_site_pc)?;
                payload.u16(pending.continuation_pc)?;
            }
            Some(
                SchedulerBlock::ObjectWait { .. }
                | SchedulerBlock::ObjectWaitReacquire { .. }
                | SchedulerBlock::ThreadJoin { .. },
            ) => return Err(CheckpointError::UnsupportedState),
        }
        payload.u16(context.frames.len())?;
        for frame in &context.frames {
            payload.u16(frame.method)?;
            let method = &machine.engine.program.methods[frame.method];
            let pc = method
                .instructions
                .get(frame.position)
                .ok_or(CheckpointError::InvalidFrame)?
                .pc;
            payload.u16(pc)?;
            match frame.call_site_pc {
                None => payload.u8(0)?,
                Some(pc) => {
                    payload.u8(1)?;
                    payload.u16(pc)?;
                }
            }
            match frame.invocation_receiver {
                None => payload.u8(0)?,
                Some(id) => {
                    payload.u8(1)?;
                    payload.object_id(id)?;
                }
            }
            payload.u16(frame.locals.len())?;
            for value in &frame.locals {
                encode_value(&mut payload, *value)?;
            }
            payload.u16(frame.stack.len())?;
            for value in &frame.stack {
                encode_value(&mut payload, Some(*value))?;
            }
        }
    }

    let mut image = CheckpointWriter::new(limit);
    image.push(CHECKPOINT_MAGIC)?;
    image.push(&format_version.to_be_bytes())?;
    image.push(&runtime_version.to_be_bytes())?;
    image.u32(payload.bytes.len())?;
    image.push(&[0, 0, 0, 0])?;
    image.push(&payload.bytes)?;
    let checksum = crc32_parts(&image.bytes[..16], &image.bytes[CHECKPOINT_HEADER_LEN..]);
    image.bytes[16..20].copy_from_slice(&checksum.to_be_bytes());
    Ok(image.bytes)
}

pub(in crate::execution) fn decode_scheduler_checkpoint(
    program: &IntProgram,
    identity: &ProgramIdentity,
    image: &[u8],
    object_record_limit: usize,
) -> Result<SchedulerCheckpointCandidate, CheckpointError> {
    let features = HeapFeatures::of(program);
    if image.len() > features.limit(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    if image.len() < CHECKPOINT_HEADER_LEN || &image[..8] != CHECKPOINT_MAGIC {
        return Err(CheckpointError::InvalidHeader);
    }
    let format_version = u16::from_be_bytes(image[8..10].try_into().expect("header slice"));
    let explicit_ids = format_version == EXPLICIT_HEAP_FORMAT_VERSION;
    if !explicit_ids && format_version != features.format() {
        return Err(CheckpointError::UnsupportedFormatVersion);
    }
    let runtime_version = u16::from_be_bytes(image[10..12].try_into().expect("header slice"));
    if !matches!(
        runtime_version,
        SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_REACTIVATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
            | SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
            | SCHEDULER_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
            | SCHEDULER_LCDUI_RUNTIME_VERSION
            | SCHEDULER_ARITHMETIC_RUNTIME_VERSION
            | SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
            | SCHEDULER_UI_RUNTIME_VERSION
            | SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION
            | SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION
            | SCHEDULER_STRING_RUNTIME_VERSION
            | SCHEDULER_BYTE_IO_RUNTIME_VERSION
            | SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_COMMAND_RUNTIME_VERSION
            | SCHEDULER_THREAD_RUNTIME_VERSION
            | SCHEDULER_RMS_RUNTIME_VERSION
            | SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
            | SCHEDULER_FLOAT_RUNTIME_VERSION
            | SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FORM_RUNTIME_VERSION
            | SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
            | SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
            | SCHEDULER_CHOICE_RUNTIME_VERSION
            | SCHEDULER_ALERT_RUNTIME_VERSION
            | SCHEDULER_DOUBLE_RUNTIME_VERSION
            | SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
            | SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
            | SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FONT_RUNTIME_VERSION
            | SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
            | SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_RANDOM_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_HTTP_RUNTIME_VERSION
            | SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
            | SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION
    ) {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    if !explicit_ids && runtime_version == SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    let payload_len = u32::from_be_bytes(image[12..16].try_into().expect("header slice")) as usize;
    if payload_len != image.len() - CHECKPOINT_HEADER_LEN {
        return Err(CheckpointError::InvalidLength);
    }
    let expected_checksum = u32::from_be_bytes(image[16..20].try_into().expect("header slice"));
    if crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]) != expected_checksum {
        return Err(CheckpointError::ChecksumMismatch);
    }

    let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
    reader.explicit_ids = explicit_ids;
    verify_program_identity(&mut reader, identity)?;
    let expected_runtime = if explicit_ids {
        scheduler_runtime_version_with_heap_limit(program, identity, object_record_limit)
            .max(SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION)
    } else {
        scheduler_runtime_version_with_heap_limit(program, identity, object_record_limit)
    };
    let legacy_canvas = match expected_runtime {
        SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION => {
            runtime_version
                == legacy_scheduler_runtime_version(program, identity).max(if explicit_ids {
                    SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION
                } else {
                    0
                })
        }
        SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION => {
            runtime_version == SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
        }
        _ => false,
    };
    let fixed_profile = explicit_ids
        || expected_runtime == SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
        || features.random
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.string_buffers
        || features.rms
        || features.rms_enumerations
        || features.fonts
        || features.class_initializers
        || features.boolean_arrays
        || java_thread::uses(program)
        || features.commands
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.sprite_collisions
        || features.reference_checks
        || features.arithmetic_faults
        || http_connection::uses(program)
        || object_record_limit != DEFAULT_HEAP_OBJECT_RECORDS;
    let extended_runtime = matches!(
        runtime_version,
        SCHEDULER_STRING_RUNTIME_VERSION
            | SCHEDULER_COMMAND_RUNTIME_VERSION
            | SCHEDULER_THREAD_RUNTIME_VERSION
            | SCHEDULER_RMS_RUNTIME_VERSION
            | SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
            | SCHEDULER_FLOAT_RUNTIME_VERSION
            | SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FORM_RUNTIME_VERSION
            | SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
            | SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
            | SCHEDULER_CHOICE_RUNTIME_VERSION
            | SCHEDULER_ALERT_RUNTIME_VERSION
            | SCHEDULER_DOUBLE_RUNTIME_VERSION
            | SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
            | SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
            | SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FONT_RUNTIME_VERSION
            | SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
            | SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_LARGE_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_BYTE_IO_RUNTIME_VERSION
            | SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
            | SCHEDULER_LCDUI_RUNTIME_VERSION
            | SCHEDULER_ARITHMETIC_RUNTIME_VERSION
            | SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
            | SCHEDULER_UI_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
            | SCHEDULER_HTTP_RUNTIME_VERSION
            | SCHEDULER_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
            | SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
            | SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION
    );
    if (fixed_profile && runtime_version != expected_runtime && !legacy_canvas)
        || (!fixed_profile && extended_runtime)
        || is_midlet_runtime_version(program, runtime_version)
            != is_midlet_runtime_version(program, expected_runtime)
    {
        return Err(CheckpointError::ProgramMismatch);
    }
    let dynamic = runtime_version == SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION;
    let flexible_contexts = explicit_ids
        || features.random
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.string_buffers
        || features.rms
        || features.rms_enumerations
        || features.fonts
        || features.class_initializers
        || features.boolean_arrays
        || runtime_version == SCHEDULER_COMMAND_RUNTIME_VERSION
        || runtime_version == SCHEDULER_THREAD_RUNTIME_VERSION
        || is_midlet_runtime_version(program, runtime_version)
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.sprite_collisions
        || features.reference_checks
        || features.arithmetic_faults
        || http_connection::uses(program)
        || object_record_limit != DEFAULT_HEAP_OBJECT_RECORDS;
    let legacy_host = runtime_version == SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION
        && expected_runtime == SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION;
    if runtime_version != expected_runtime
        && !legacy_host
        && !legacy_canvas
        && !dynamic
        && (runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
            || expected_runtime >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION)
    {
        return Err(CheckpointError::ProgramMismatch);
    }
    reader.floats = features.floats;
    reader.doubles = features.doubles;
    if runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION {
        verify_method_entries(
            &mut reader,
            &identity.callback_entries,
            MAX_CALLBACK_ENTRIES,
        )?;
    }

    let selected = match reader.u64()? {
        0 => None,
        thread_id => Some(thread_id),
    };
    let remaining_quantum = reader.u8()?;
    let next_thread_id = reader.u64()?;
    let next_timer_sequence = if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION {
        reader.u64()?
    } else {
        1
    };
    let next_request_sequence = if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION {
        reader.u64()?
    } else {
        1
    };

    let ready_count = bounded_count(reader.u16()?, MAX_THREADS)?;
    if !dynamic && !flexible_contexts && ready_count > program.entries.len() {
        return Err(CheckpointError::InvalidEncoding);
    }
    let mut ready = VecDeque::new();
    ready
        .try_reserve_exact(MAX_THREADS)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..ready_count {
        ready.push_back(reader.u64()?);
    }

    let static_fields = decode_field_values(&mut reader, program.fields.len())?;

    let class_initialization = class_init::decode(&mut reader, program)?;
    let object_count = bounded_count(reader.u16()?, object_record_limit)?;
    let next_object_id = if explicit_ids {
        reader.u64()?
    } else {
        object_count as u64 + 1
    };
    let mut objects = Vec::new();
    objects
        .try_reserve_exact(object_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut budget = HeapDecodeBudget {
        object_record_limit,
        ..Default::default()
    };
    for index in 0..object_count {
        objects.push(decode_object_record(
            &mut reader,
            index + 1,
            &program.class_environment,
            features,
            &mut budget,
        )?);
    }
    validate_heap_counter(&objects, next_object_id)?;
    let ui = if features.ui {
        Some(ui::decode(
            &mut reader,
            ui::CheckpointFeatures {
                commands: features.commands,
                game_canvas: game_canvas_binding::uses(program),
                item_events: features.item_events(),
                alerts: features.alerts,
                canvas_viewport: scheduler_checkpoint_has_canvas_viewport(program, runtime_version),
                service_repaints: ui::uses_service_repaints(program),
            },
            object_record_limit,
        )?)
    } else {
        None
    };
    let monitor_count = bounded_count(reader.u16()?, object_record_limit)?;
    let mut monitors = Vec::new();
    monitors
        .try_reserve_exact(object_record_limit)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    monitors.resize_with(object_record_limit, || None);
    let mut queued_context_count = 0usize;
    for _ in 0..monitor_count {
        let object_id = reader.object_id()?;
        let object_index =
            object_index(&objects, object_id).ok_or(CheckpointError::InvalidObjectGraph)?;
        if monitors[object_index].is_some() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let owner_thread = reader.u64()?;
        let reentry_count =
            u32::try_from(reader.u32()?).map_err(|_| CheckpointError::InvalidEncoding)?;
        if owner_thread == 0 || reentry_count == 0 {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let entry_count = bounded_count(reader.u16()?, MAX_THREADS)?;
        queued_context_count = queued_context_count
            .checked_add(entry_count)
            .filter(|count| *count <= MAX_THREADS)
            .ok_or(CheckpointError::InputTooLarge)?;
        let mut entry_queue = VecDeque::new();
        entry_queue
            .try_reserve(entry_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..entry_count {
            entry_queue.push_back(reader.u64()?);
        }
        monitors[object_index] = Some(MonitorRecord {
            owner_thread: Some(owner_thread),
            reentry_count,
            entry_queue,
        });
    }
    let context_count = bounded_count(reader.u16()?, MAX_THREADS)?;
    let fixed_count = program.entries.len();
    if context_count < fixed_count || !flexible_contexts && (context_count > fixed_count) != dynamic
    {
        return Err(CheckpointError::InvalidEncoding);
    }
    let mut contexts = Vec::new();
    contexts
        .try_reserve_exact(MAX_THREADS)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut aggregate_frames = 0usize;
    for index in 0..context_count {
        let id = reader.u64()?;
        if runtime_version == SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION
            && id != (index + 1) as u64
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        let root_method = reader.u16()?;
        if runtime_version < SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
            && program.entries.get(index) != Some(&root_method)
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        let (guest_thread, implicit_thread) = if features.threads {
            match reader.u8()? {
                0 => (None, None),
                1 => (Some(reader.object_id()?), None),
                2 if java_thread::uses_current_thread(program) => (None, Some(reader.object_id()?)),
                _ => return Err(CheckpointError::InvalidEncoding),
            }
        } else {
            (None, None)
        };
        let terminal = match reader.u8()? {
            0 => None,
            1 => Some(SchedulerTerminalOutcome::Returned(reader.i32()?)),
            2 => Some(SchedulerTerminalOutcome::Uncaught(reader.object_id()?)),
            3 if runtime_version >= SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION => {
                Some(SchedulerTerminalOutcome::ReturnedVoid)
            }
            4 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION => Some(
                SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Cancelled),
            ),
            5 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION => {
                let code = reader.u16()? as u16;
                Some(SchedulerTerminalOutcome::HostTerminated(
                    HostTerminalOutcome::Failed(code),
                ))
            }
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let blocked = match reader.u8()? {
            0 => None,
            1 => Some(SchedulerBlock::Monitor(reader.object_id()?)),
            5 if ui::uses_service_repaints(program) => {
                Some(SchedulerBlock::ServiceRepaints(reader.object_id()?))
            }
            4 if features.class_initializers => {
                Some(SchedulerBlock::ClassInitialization(reader.u16()? as u16))
            }
            2 if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION => {
                Some(SchedulerBlock::Timer {
                    deadline: reader.u64()?,
                    sequence: reader.u64()?,
                })
            }
            3 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION => {
                Some(SchedulerBlock::Host(PendingHostCall {
                    operation: HostOperation::Echo,
                    sequence: reader.u64()?,
                    argument: reader.i32()?,
                    caller_method: reader.u16()?,
                    call_site_pc: reader.u16()?,
                    continuation_pc: reader.u16()?,
                }))
            }
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let frame_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
        aggregate_frames = aggregate_frames
            .checked_add(frame_count)
            .filter(|count| *count <= MAX_FRAMES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(frame_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..frame_count {
            let method_id = reader.u16()?;
            let method = program
                .methods
                .get(method_id)
                .ok_or(CheckpointError::InvalidFrame)?;
            let pc = reader.u16()?;
            let position = method
                .instructions
                .binary_search_by_key(&pc, |instruction| instruction.pc)
                .map_err(|_| CheckpointError::InvalidFrame)?;
            let call_site_pc = match reader.u8()? {
                0 => None,
                1 => Some(reader.u16()?),
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let invocation_receiver = match reader.u8()? {
                0 => None,
                1 => Some(reader.object_id()?),
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let local_count = bounded_count(reader.u16()?, MAX_TYPED_LOCALS)?;
            if local_count != method.max_locals {
                return Err(CheckpointError::InvalidFrame);
            }
            let mut locals = Vec::new();
            locals
                .try_reserve_exact(local_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..local_count {
                locals.push(decode_value(&mut reader, true)?);
            }
            let stack_count = bounded_count(reader.u16()?, MAX_STACK)?;
            let mut stack = Vec::new();
            stack
                .try_reserve_exact(stack_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..stack_count {
                stack.push(decode_value(&mut reader, false)?.expect("nonempty stack value"));
            }
            if runtime_stack_words(&stack) > method.max_stack {
                return Err(CheckpointError::InvalidFrame);
            }
            frames.push(IntFrame {
                method: method_id,
                position,
                call_site_pc,
                invocation_receiver,
                constructor_super_initialized: false,
                stack,
                locals,
            });
        }
        contexts.push(SchedulerContext {
            id,
            root_method,
            guest_thread,
            implicit_thread,
            frames,
            blocked,
            terminal,
            pending_sync_entry: false,
        });
    }
    reader.finish()?;
    Ok(SchedulerCheckpointCandidate {
        class_initialization,
        ui,
        static_fields,
        objects,
        next_object_id,
        monitors,
        contexts,
        ready,
        selected,
        remaining_quantum,
        next_thread_id,
        next_timer_sequence,
        next_request_sequence,
    })
}

pub(in crate::execution) fn crc32_parts(first: &[u8], second: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in first.iter().chain(second) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
