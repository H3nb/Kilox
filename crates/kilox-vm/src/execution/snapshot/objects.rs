// SPDX-License-Identifier: GPL-3.0-only
//! Binary serialization and validation for VM `ClassId`, `Value`, `ObjectHeap`,
//! `ObjectBody` (all 18 variants), `UiState`, and `IntProgram::layout_digest`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use kilox_graphics::graphics::{GraphicsState, StrokeStyle};
use kilox_host::audio::MAX_DECODED_AUDIO_BYTES;

use super::media_ui::{read_player, write_player};
use crate::archive::MAX_ENTRY_BYTES;
use crate::class_library::string::JavaString;
use crate::execution::cldc::{package_input, strings};
use crate::execution::midp_ui::{font, form, form_items};
use crate::execution::vm::{
    heap, ArrayKind, ClassEnvironment, ClassId, ExecutionError, GraphicsTarget, IntProgram,
    MidletHeapLimits, ObjectBody, ObjectId, ObjectRecord, ThrowableTraceFrame, Value, MAX_FRAMES,
};
use crate::graphics::image::RasterImage;
use crate::snapshot::{Decoder, Encoder, Sha256Hasher, SnapshotError};

const MAX_STORE_NAME_BYTES: usize = 256;
const MAX_RESOURCE_PATH_BYTES: usize = 4_096;
const MAX_THROWABLE_TRACE_FRAMES: usize = MAX_FRAMES + 16;
pub(super) const MAX_UI_COLLECTION: usize = 4_096;

impl IntProgram {
    /// Deterministic structural SHA-256 fingerprint of this prepared program's
    /// class table, field layouts, method signatures/instruction counts,
    /// static fields, string literal table, and launch entries.
    pub fn layout_digest(&self) -> [u8; 32] {
        let mut h = Sha256Hasher::new();
        h.update(b"kilox-program-v1");
        h.update_u64(self.entries.len() as u64);
        for &entry in &self.entries {
            h.update_u64(entry as u64);
        }
        h.update_u64(self.methods.len() as u64);
        for method in &self.methods {
            let (kind, idx) = class_id_wire(method.owner);
            h.update(&[kind]);
            h.update_u16(idx);
            h.update_len_bytes(&method.name);
            h.update_len_bytes(&method.descriptor);
            h.update_u16(method.access_flags);
            h.update_u64(method.max_stack as u64);
            h.update_u64(method.max_locals as u64);
            h.update_u64(method.code_len as u64);
            h.update_u64(method.instructions.len() as u64);
            h.update_u64(method.exception_handlers.len() as u64);
            h.update(&[u8::from(method.is_static), u8::from(method.constructor)]);
        }
        h.update_u64(self.fields.len() as u64);
        for field in &self.fields {
            let (kind, idx) = class_id_wire(field.owner);
            h.update(&[kind]);
            h.update_u16(idx);
            h.update_len_bytes(&field.name);
            h.update_len_bytes(&field.descriptor);
            h.update(&[u8::from(field.is_static)]);
            h.update_u64(field.slot as u64);
        }
        let env = &self.class_environment;
        h.update_u64(env.bootstrap.len() as u64);
        for info in &env.bootstrap {
            let (kind, idx) = class_id_wire(info.id);
            h.update(&[kind]);
            h.update_u16(idx);
            h.update_u64(info.instance_layout.len() as u64);
        }
        h.update_u64(env.users.len() as u64);
        h.update_u64(env.guest_class_count as u64);
        for info in &env.users {
            let (kind, idx) = class_id_wire(info.id);
            h.update(&[kind]);
            h.update_u16(idx);
            h.update_len_bytes(&info.name);
            h.update_u64(info.instance_layout.len() as u64);
        }
        h.update_u64(env.typed_arrays.len() as u64);
        for (info, component) in &env.typed_arrays {
            let (k1, i1) = class_id_wire(info.id);
            let (k2, i2) = class_id_wire(*component);
            h.update(&[k1, k2]);
            h.update_u16(i1);
            h.update_u16(i2);
        }
        h.update_u64(env.initializers.len() as u64);
        for (&class, &method_id) in &env.initializers {
            let (kind, idx) = class_id_wire(class);
            h.update(&[kind]);
            h.update_u16(idx);
            h.update_u64(method_id as u64);
        }
        h.update_u64(self.string_literals.len() as u64);
        h.finalize()
    }
}

fn class_id_wire(class: ClassId) -> (u8, u16) {
    match class {
        ClassId::BoxedByte => (1, 0),
        ClassId::BoxedLong => (2, 0),
        ClassId::Object => (3, 0),
        ClassId::Runnable => (4, 0),
        ClassId::Class => (5, 0),
        ClassId::ClassNotFoundException => (6, 0),
        ClassId::Math => (7, 0),
        ClassId::InstantiationException => (8, 0),
        ClassId::IllegalAccessException => (9, 0),
        ClassId::MediaManager => (10, 0),
        ClassId::Player => (11, 0),
        ClassId::PcmPlayer => (12, 0),
        ClassId::PlayerListener => (13, 0),
        ClassId::MediaException => (14, 0),
        ClassId::Controllable => (15, 0),
        ClassId::MediaControl => (16, 0),
        ClassId::VolumeControl => (17, 0),
        ClassId::Thread => (18, 0),
        ClassId::String => (19, 0),
        ClassId::Throwable => (20, 0),
        ClassId::Exception => (21, 0),
        ClassId::RuntimeException => (22, 0),
        ClassId::Error => (23, 0),
        ClassId::NoClassDefFoundError => (24, 0),
        ClassId::NullPointerException => (25, 0),
        ClassId::IllegalMonitorStateException => (26, 0),
        ClassId::IllegalThreadStateException => (27, 0),
        ClassId::InterruptedException => (28, 0),
        ClassId::Midlet => (29, 0),
        ClassId::MidletStateChangeException => (30, 0),
        ClassId::IntArray => (31, 0),
        ClassId::ByteArray => (32, 0),
        ClassId::BooleanArray => (33, 0),
        ClassId::CharArray => (34, 0),
        ClassId::ShortArray => (35, 0),
        ClassId::LongArray => (36, 0),
        ClassId::FloatArray => (37, 0),
        ClassId::DoubleArray => (38, 0),
        ClassId::ObjectArray => (39, 0),
        ClassId::IndexOutOfBoundsException => (40, 0),
        ClassId::ArrayIndexOutOfBoundsException => (41, 0),
        ClassId::StringIndexOutOfBoundsException => (42, 0),
        ClassId::NegativeArraySizeException => (43, 0),
        ClassId::ArrayStoreException => (44, 0),
        ClassId::Image => (45, 0),
        ClassId::Graphics => (46, 0),
        ClassId::Font => (47, 0),
        ClassId::IllegalArgumentException => (48, 0),
        ClassId::IllegalStateException => (49, 0),
        ClassId::ArithmeticException => (50, 0),
        ClassId::ClassCastException => (51, 0),
        ClassId::NumberFormatException => (52, 0),
        ClassId::IoException => (53, 0),
        ClassId::EofException => (54, 0),
        ClassId::UtfDataFormatException => (55, 0),
        ClassId::Display => (56, 0),
        ClassId::Displayable => (57, 0),
        ClassId::Canvas => (58, 0),
        ClassId::GameCanvas => (59, 0),
        ClassId::Screen => (60, 0),
        ClassId::Form => (61, 0),
        ClassId::Item => (62, 0),
        ClassId::ItemStateListener => (63, 0),
        ClassId::Command => (64, 0),
        ClassId::CommandListener => (65, 0),
        ClassId::OutputStream => (66, 0),
        ClassId::StandardOutputSink => (67, 0),
        ClassId::InputStream => (68, 0),
        ClassId::PackageInputStream => (69, 0),
        ClassId::Reader => (70, 0),
        ClassId::Writer => (71, 0),
        ClassId::RecordStore => (72, 0),
        ClassId::RecordStoreException => (73, 0),
        ClassId::RecordStoreNotFoundException => (74, 0),
        ClassId::RecordStoreNotOpenException => (75, 0),
        ClassId::RecordStoreFullException => (76, 0),
        ClassId::InvalidRecordIdException => (77, 0),
        ClassId::BoxedInteger => (78, 0),
        ClassId::System => (79, 0),
        ClassId::Enumeration => (80, 0),
        ClassId::NoSuchElementException => (81, 0),
        ClassId::Reference => (82, 0),
        ClassId::WeakReference => (83, 0),
        ClassId::Connection => (84, 0),
        ClassId::InputConnection => (85, 0),
        ClassId::OutputConnection => (86, 0),
        ClassId::StreamConnection => (87, 0),
        ClassId::ContentConnection => (88, 0),
        ClassId::HttpConnection => (89, 0),
        ClassId::HttpConnectionImpl => (90, 0),
        ClassId::Connector => (91, 0),
        ClassId::HttpInputStream => (92, 0),
        ClassId::SecurityException => (93, 0),
        ClassId::ConnectionNotFoundException => (94, 0),
        ClassId::User(idx) => (254, idx),
        ClassId::TypedArray(idx) => (255, idx),
    }
}

pub(super) fn write_class_id(enc: &mut Encoder<'_>, class: ClassId) -> Result<(), SnapshotError> {
    let (kind, idx) = class_id_wire(class);
    enc.write_u8(kind)?;
    if kind >= 254 {
        enc.write_u16(idx)?;
    }
    Ok(())
}

pub(super) fn read_class_id(
    dec: &mut Decoder<'_>,
    env: &ClassEnvironment,
) -> Result<ClassId, SnapshotError> {
    let kind = dec.read_u8()?;
    let class = match kind {
        1 => ClassId::BoxedByte,
        2 => ClassId::BoxedLong,
        3 => ClassId::Object,
        4 => ClassId::Runnable,
        5 => ClassId::Class,
        6 => ClassId::ClassNotFoundException,
        7 => ClassId::Math,
        8 => ClassId::InstantiationException,
        9 => ClassId::IllegalAccessException,
        10 => ClassId::MediaManager,
        11 => ClassId::Player,
        12 => ClassId::PcmPlayer,
        13 => ClassId::PlayerListener,
        14 => ClassId::MediaException,
        15 => ClassId::Controllable,
        16 => ClassId::MediaControl,
        17 => ClassId::VolumeControl,
        18 => ClassId::Thread,
        19 => ClassId::String,
        20 => ClassId::Throwable,
        21 => ClassId::Exception,
        22 => ClassId::RuntimeException,
        23 => ClassId::Error,
        24 => ClassId::NoClassDefFoundError,
        25 => ClassId::NullPointerException,
        26 => ClassId::IllegalMonitorStateException,
        27 => ClassId::IllegalThreadStateException,
        28 => ClassId::InterruptedException,
        29 => ClassId::Midlet,
        30 => ClassId::MidletStateChangeException,
        31 => ClassId::IntArray,
        32 => ClassId::ByteArray,
        33 => ClassId::BooleanArray,
        34 => ClassId::CharArray,
        35 => ClassId::ShortArray,
        36 => ClassId::LongArray,
        37 => ClassId::FloatArray,
        38 => ClassId::DoubleArray,
        39 => ClassId::ObjectArray,
        40 => ClassId::IndexOutOfBoundsException,
        41 => ClassId::ArrayIndexOutOfBoundsException,
        42 => ClassId::StringIndexOutOfBoundsException,
        43 => ClassId::NegativeArraySizeException,
        44 => ClassId::ArrayStoreException,
        45 => ClassId::Image,
        46 => ClassId::Graphics,
        47 => ClassId::Font,
        48 => ClassId::IllegalArgumentException,
        49 => ClassId::IllegalStateException,
        50 => ClassId::ArithmeticException,
        51 => ClassId::ClassCastException,
        52 => ClassId::NumberFormatException,
        53 => ClassId::IoException,
        54 => ClassId::EofException,
        55 => ClassId::UtfDataFormatException,
        56 => ClassId::Display,
        57 => ClassId::Displayable,
        58 => ClassId::Canvas,
        59 => ClassId::GameCanvas,
        60 => ClassId::Screen,
        61 => ClassId::Form,
        62 => ClassId::Item,
        63 => ClassId::ItemStateListener,
        64 => ClassId::Command,
        65 => ClassId::CommandListener,
        66 => ClassId::OutputStream,
        67 => ClassId::StandardOutputSink,
        68 => ClassId::InputStream,
        69 => ClassId::PackageInputStream,
        70 => ClassId::Reader,
        71 => ClassId::Writer,
        72 => ClassId::RecordStore,
        73 => ClassId::RecordStoreException,
        74 => ClassId::RecordStoreNotFoundException,
        75 => ClassId::RecordStoreNotOpenException,
        76 => ClassId::RecordStoreFullException,
        77 => ClassId::InvalidRecordIdException,
        78 => ClassId::BoxedInteger,
        79 => ClassId::System,
        80 => ClassId::Enumeration,
        81 => ClassId::NoSuchElementException,
        82 => ClassId::Reference,
        83 => ClassId::WeakReference,
        84 => ClassId::Connection,
        85 => ClassId::InputConnection,
        86 => ClassId::OutputConnection,
        87 => ClassId::StreamConnection,
        88 => ClassId::ContentConnection,
        89 => ClassId::HttpConnection,
        90 => ClassId::HttpConnectionImpl,
        91 => ClassId::Connector,
        92 => ClassId::HttpInputStream,
        93 => ClassId::SecurityException,
        94 => ClassId::ConnectionNotFoundException,
        254 => ClassId::User(dec.read_u16()?),
        255 => ClassId::TypedArray(dec.read_u16()?),
        _ => return Err(SnapshotError::CorruptData),
    };
    if env.class(class).is_none() {
        return Err(SnapshotError::InvalidState);
    }
    Ok(class)
}

pub(super) fn write_opt_object_id(
    enc: &mut Encoder<'_>,
    id: Option<ObjectId>,
) -> Result<(), SnapshotError> {
    enc.write_var_u64(id.map_or(0, |id| id.0))
}

pub(super) fn read_opt_object_id(dec: &mut Decoder<'_>) -> Result<Option<ObjectId>, SnapshotError> {
    let raw = dec.read_var_u64()?;
    Ok((raw != 0).then_some(ObjectId(raw)))
}

pub(super) fn write_object_id_vec(
    enc: &mut Encoder<'_>,
    ids: &[ObjectId],
) -> Result<(), SnapshotError> {
    enc.write_usize(ids.len())?;
    for &id in ids {
        enc.write_var_u64(id.0)?;
    }
    Ok(())
}

pub(super) fn read_object_id_vec(
    dec: &mut Decoder<'_>,
    max: usize,
) -> Result<Vec<ObjectId>, SnapshotError> {
    let len = dec.read_usize(max)?;
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..len {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        out.push(ObjectId(id));
    }
    Ok(out)
}

pub(super) fn write_value(enc: &mut Encoder<'_>, value: Value) -> Result<(), SnapshotError> {
    match value {
        Value::Null => enc.write_u8(0),
        Value::Int(v) => {
            enc.write_u8(1)?;
            enc.write_i32(v)
        }
        Value::Long(v) => {
            enc.write_u8(2)?;
            enc.write_i64(v)
        }
        Value::Float(v) => {
            enc.write_u8(3)?;
            enc.write_u32(v)
        }
        Value::Double(v) => {
            enc.write_u8(4)?;
            enc.write_u64(v)
        }
        Value::Object(id) => {
            enc.write_u8(5)?;
            enc.write_var_u64(id.0)
        }
        Value::UninitializedObject(id) => {
            enc.write_u8(6)?;
            enc.write_var_u64(id.0)
        }
    }
}

pub(super) fn read_value(dec: &mut Decoder<'_>) -> Result<Value, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(Value::Null),
        1 => Ok(Value::Int(dec.read_i32()?)),
        2 => Ok(Value::Long(dec.read_i64()?)),
        3 => Ok(Value::Float(dec.read_u32()?)),
        4 => Ok(Value::Double(dec.read_u64()?)),
        5 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(Value::Object(ObjectId(id)))
        }
        6 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(Value::UninitializedObject(ObjectId(id)))
        }
        _ => Err(SnapshotError::CorruptData),
    }
}

pub(super) fn write_heap(
    enc: &mut Encoder<'_>,
    objects: &heap::ObjectHeap,
) -> Result<(), SnapshotError> {
    enc.write_usize(objects.len())?;
    for record in objects.iter() {
        enc.write_var_u64(record.id.0)?;
        write_class_id(enc, record.class)?;
        enc.write_bool(record.construction_complete)?;
        match &record.throwable_trace {
            None => enc.write_usize(0)?,
            Some(trace) => {
                enc.write_usize(trace.len() + 1)?;
                for frame in trace.iter() {
                    enc.write_usize(frame.method_id)?;
                    enc.write_usize(frame.pc)?;
                }
            }
        }
        write_object_body(enc, &record.body)?;
    }
    Ok(())
}

pub(super) struct RestoredHeap {
    pub(super) heap: heap::ObjectHeap,
    pub(super) string_bytes: usize,
    pub(super) image_bytes: usize,
    pub(super) fixed_array_bytes: usize,
    pub(super) player_objects: Vec<ObjectId>,
    pub(super) user_instance_field_slots: usize,
}

pub(super) fn read_heap<'a, F>(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
    limits: MidletHeapLimits,
    next_object_id: u64,
    mut read_resource: F,
) -> Result<RestoredHeap, SnapshotError>
where
    F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
{
    let count = dec.read_usize(limits.object_records)?;
    let mut records = Vec::new();
    records
        .try_reserve_exact(count)
        .map_err(|_| SnapshotError::AllocationFailed)?;

    let mut prev_id = 0u64;
    let mut string_bytes = 0usize;
    let mut image_bytes = 0usize;
    let mut fixed_array_bytes = 0usize;
    let mut audio_bytes = 0usize;
    let mut user_instance_field_slots = 0usize;
    let mut player_objects = Vec::new();
    let mut resource_cache: BTreeMap<String, Arc<Vec<u8>>> = BTreeMap::new();

    for _ in 0..count {
        let raw_id = dec.read_var_u64()?;
        if raw_id == 0 || raw_id <= prev_id || raw_id >= next_object_id {
            return Err(SnapshotError::InvalidState);
        }
        prev_id = raw_id;
        let id = ObjectId(raw_id);
        let class = read_class_id(dec, &program.class_environment)?;
        let info = program
            .class_environment
            .class(class)
            .ok_or(SnapshotError::InvalidState)?;
        let construction_complete = dec.read_bool()?;

        let trace_tag = dec.read_usize(MAX_THROWABLE_TRACE_FRAMES + 1)?;
        let throwable_trace = if trace_tag == 0 {
            None
        } else {
            let len = trace_tag - 1;
            let mut frames = Vec::new();
            frames
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                let method_id = dec.read_usize(program.methods.len())?;
                if method_id >= program.methods.len() {
                    return Err(SnapshotError::InvalidState);
                }
                let pc = dec.read_usize(program.methods[method_id].code_len)?;
                frames.push(ThrowableTraceFrame { method_id, pc });
            }
            Some(frames.into_boxed_slice())
        };

        let body = read_object_body(
            dec,
            class,
            info.instance_layout.len(),
            limits,
            &mut resource_cache,
            &mut read_resource,
        )?;

        if matches!(class, ClassId::User(_)) {
            let slots = match &body {
                ObjectBody::Instance(fields) => fields.len(),
                ObjectBody::Form(form) => form.fields.len(),
                _ => return Err(SnapshotError::InvalidState),
            };
            user_instance_field_slots = user_instance_field_slots
                .checked_add(slots)
                .ok_or(SnapshotError::LimitExceeded)?;
            if let Some(limit) = limits.instance_field_slots {
                if user_instance_field_slots > limit {
                    return Err(SnapshotError::LimitExceeded);
                }
            }
        }
        if let ObjectBody::Player(player) = &body {
            if let Some(clip) = &player.clip {
                audio_bytes = audio_bytes
                    .checked_add(clip.audio_bytes())
                    .ok_or(SnapshotError::LimitExceeded)?;
                if audio_bytes > MAX_DECODED_AUDIO_BYTES {
                    return Err(SnapshotError::LimitExceeded);
                }
            }
            player_objects
                .try_reserve(1)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            player_objects.push(id);
        }

        let record = ObjectRecord {
            id,
            class,
            construction_complete,
            throwable_trace,
            body,
        };
        string_bytes = string_bytes
            .checked_add(record.string_bytes())
            .ok_or(SnapshotError::LimitExceeded)?;
        if string_bytes > strings::MAX_STRING_BYTES {
            return Err(SnapshotError::LimitExceeded);
        }
        image_bytes = image_bytes
            .checked_add(record.image_bytes())
            .ok_or(SnapshotError::LimitExceeded)?;
        if image_bytes > limits.image_bytes {
            return Err(SnapshotError::LimitExceeded);
        }
        fixed_array_bytes = fixed_array_bytes
            .checked_add(record.fixed_array_bytes())
            .ok_or(SnapshotError::LimitExceeded)?;
        if fixed_array_bytes > limits.array_bytes {
            return Err(SnapshotError::LimitExceeded);
        }
        records.push(record);
    }

    Ok(RestoredHeap {
        heap: heap::ObjectHeap::from_vec(records),
        string_bytes,
        image_bytes,
        fixed_array_bytes,
        player_objects,
        user_instance_field_slots,
    })
}

fn write_object_body(enc: &mut Encoder<'_>, body: &ObjectBody) -> Result<(), SnapshotError> {
    match body {
        ObjectBody::Instance(fields) => {
            enc.write_u8(0)?;
            enc.write_usize(fields.len())?;
            for &value in fields {
                write_value(enc, value)?;
            }
        }
        ObjectBody::PackageInput(state) => {
            enc.write_u8(1)?;
            let (path, length, position, mark) = state.metadata();
            enc.write_str(path)?;
            enc.write_usize(length)?;
            enc.write_usize(position)?;
            enc.write_usize(mark)?;
        }
        ObjectBody::IntArray(values) => {
            enc.write_u8(2)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(4)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i32(v)?;
            }
        }
        ObjectBody::ByteArray(values) => {
            enc.write_u8(3)?;
            enc.write_usize(values.len())?;
            enc.reserve(values.len())?;
            for &v in values.iter() {
                enc.write_u8(v as u8)?;
            }
        }
        ObjectBody::BooleanArray(values) => {
            enc.write_u8(4)?;
            enc.write_usize(values.len())?;
            enc.reserve(values.len())?;
            for &v in values.iter() {
                enc.write_bool(v)?;
            }
        }
        ObjectBody::CharArray(values) => {
            enc.write_u8(5)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u16(v)?;
            }
        }
        ObjectBody::ShortArray(values) => {
            enc.write_u8(6)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i16(v)?;
            }
        }
        ObjectBody::LongArray(values) => {
            enc.write_u8(7)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(8)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i64(v)?;
            }
        }
        ObjectBody::FloatArray(values) => {
            enc.write_u8(8)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(4)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u32(v)?;
            }
        }
        ObjectBody::DoubleArray(values) => {
            enc.write_u8(9)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(8)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u64(v)?;
            }
        }
        ObjectBody::ReferenceArray(values) => {
            enc.write_u8(10)?;
            enc.write_usize(values.len())?;
            for &v in values.iter() {
                enc.write_var_u64(v.0)?;
            }
        }
        ObjectBody::String { value, interned } => {
            enc.write_u8(11)?;
            enc.write_bool(*interned)?;
            let units = value.as_units();
            enc.write_usize(units.len())?;
            enc.reserve(
                units
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &u in units {
                enc.write_u16(u)?;
            }
        }
        ObjectBody::Image(image) => {
            enc.write_u8(12)?;
            enc.write_bool(image.is_mutable())?;
            enc.write_surface(image.surface())?;
        }
        ObjectBody::Display { midlet } => {
            enc.write_u8(13)?;
            enc.write_var_u64(midlet.0)?;
        }
        ObjectBody::Form(form) => {
            enc.write_u8(14)?;
            enc.write_usize(form.fields.len())?;
            for &value in &form.fields {
                write_value(enc, value)?;
            }
            write_opt_object_id(enc, form.title)?;
            write_object_id_vec(enc, &form.items)?;
            write_opt_object_id(enc, form.listener)?;
            write_object_id_vec(enc, &form.commands)?;
            write_opt_object_id(enc, form.command_listener)?;
            enc.write_u32(form.scroll)?;
            enc.write_bool(form.dirty)?;
            enc.write_usize(form.custom_slots.len())?;
            for slot in &form.custom_slots {
                enc.write_var_u64(slot.id.0)?;
                enc.write_i32(slot.origin_x)?;
                enc.write_i32(slot.origin_y)?;
                enc.write_u32(slot.width)?;
                enc.write_u32(slot.height)?;
            }
            write_object_id_vec(enc, &form.shown_custom_items)?;
            write_object_id_vec(enc, &form.pending_state_items)?;
        }
        ObjectBody::Player(player) => {
            enc.write_u8(15)?;
            write_player(enc, player)?;
        }
        ObjectBody::RecordStore {
            name,
            opens,
            listeners,
        } => {
            enc.write_u8(16)?;
            enc.write_str(name)?;
            enc.write_u32(*opens)?;
            write_object_id_vec(enc, listeners)?;
        }
        ObjectBody::Graphics {
            target,
            state,
            font,
        } => {
            enc.write_u8(17)?;
            match *target {
                GraphicsTarget::Image(id) => {
                    enc.write_u8(0)?;
                    enc.write_var_u64(id.0)?;
                }
                GraphicsTarget::Screen { canvas, lease } => {
                    enc.write_u8(1)?;
                    enc.write_var_u64(canvas.0)?;
                    enc.write_u64(lease)?;
                }
            }
            let (w, h) = state.target_dimensions();
            enc.write_u32(w)?;
            enc.write_u32(h)?;
            enc.write_point(state.translation())?;
            enc.write_rect(state.physical_clip())?;
            let argb = (u32::from(state.alpha()) << 24) | state.color();
            enc.write_u32(argb)?;
            enc.write_u8(match state.stroke_style() {
                StrokeStyle::Solid => 0,
                StrokeStyle::Dotted => 1,
            })?;
            write_opt_object_id(enc, *font)?;
        }
        ObjectBody::Font(spec) => {
            enc.write_u8(18)?;
            let (face, style, size) = spec.parts();
            enc.write_u8(face)?;
            enc.write_u8(style)?;
            enc.write_u8(size)?;
        }
    }
    Ok(())
}

fn read_object_body<'a, F>(
    dec: &mut Decoder<'_>,
    _class: ClassId,
    expected_fields: usize,
    limits: MidletHeapLimits,
    resource_cache: &mut BTreeMap<String, Arc<Vec<u8>>>,
    read_resource: &mut F,
) -> Result<ObjectBody, SnapshotError>
where
    F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
{
    match dec.read_u8()? {
        0 => {
            let len = dec.read_usize(expected_fields)?;
            if len != expected_fields {
                return Err(SnapshotError::InvalidState);
            }
            let mut fields = Vec::new();
            fields
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                fields.push(read_value(dec)?);
            }
            Ok(ObjectBody::Instance(fields))
        }
        1 => {
            let path = dec.read_string(MAX_RESOURCE_PATH_BYTES)?;
            let length = dec.read_usize(MAX_ENTRY_BYTES)?;
            let position = dec.read_usize(length)?;
            let mark = dec.read_usize(length)?;
            let bytes = if let Some(cached) = resource_cache.get(&path) {
                Arc::clone(cached)
            } else {
                let raw =
                    read_resource(&path, MAX_ENTRY_BYTES)?.ok_or(SnapshotError::MissingResource)?;
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(raw.len())
                    .map_err(|_| SnapshotError::AllocationFailed)?;
                owned.extend_from_slice(&raw);
                let arc = Arc::new(owned);
                resource_cache.insert(path.clone(), Arc::clone(&arc));
                arc
            };
            let state = package_input::State::from_restored(path, length, position, mark, bytes)
                .ok_or(SnapshotError::MissingResource)?;
            Ok(ObjectBody::PackageInput(state))
        }
        2 => {
            let len = dec.read_usize(ArrayKind::Int.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(4).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<4>().0 {
                out.push(i32::from_le_bytes(b));
            }
            Ok(ObjectBody::IntArray(out.into_boxed_slice()))
        }
        3 => {
            let len = dec.read_usize(ArrayKind::Byte.element_limit(limits))?;
            let slice = dec.read_slice(len)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            out.extend(slice.iter().map(|&b| b as i8));
            Ok(ObjectBody::ByteArray(out.into_boxed_slice()))
        }
        4 => {
            let len = dec.read_usize(ArrayKind::Boolean.element_limit(limits))?;
            let slice = dec.read_slice(len)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice {
                match b {
                    0 => out.push(false),
                    1 => out.push(true),
                    _ => return Err(SnapshotError::CorruptData),
                }
            }
            Ok(ObjectBody::BooleanArray(out.into_boxed_slice()))
        }
        5 => {
            let len = dec.read_usize(ArrayKind::Char.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                out.push(u16::from_le_bytes(b));
            }
            Ok(ObjectBody::CharArray(out.into_boxed_slice()))
        }
        6 => {
            let len = dec.read_usize(ArrayKind::Short.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                out.push(i16::from_le_bytes(b));
            }
            Ok(ObjectBody::ShortArray(out.into_boxed_slice()))
        }
        7 => {
            let len = dec.read_usize(ArrayKind::Long.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(8).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<8>().0 {
                out.push(i64::from_le_bytes(b));
            }
            Ok(ObjectBody::LongArray(out.into_boxed_slice()))
        }
        8 => {
            let len = dec.read_usize(ArrayKind::Float.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(4).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<4>().0 {
                out.push(u32::from_le_bytes(b));
            }
            Ok(ObjectBody::FloatArray(out.into_boxed_slice()))
        }
        9 => {
            let len = dec.read_usize(ArrayKind::Double.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(8).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<8>().0 {
                out.push(u64::from_le_bytes(b));
            }
            Ok(ObjectBody::DoubleArray(out.into_boxed_slice()))
        }
        10 => {
            let len = dec.read_usize(ArrayKind::Reference.element_limit(limits))?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                out.push(ObjectId(dec.read_var_u64()?));
            }
            Ok(ObjectBody::ReferenceArray(out.into_boxed_slice()))
        }
        11 => {
            let interned = dec.read_bool()?;
            let max_units = strings::MAX_STRING_BYTES / 2;
            let len = dec.read_usize(max_units)?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut units = Vec::new();
            units
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                units.push(u16::from_le_bytes(b));
            }
            let value =
                JavaString::from_owned_units(units).map_err(|_| SnapshotError::LimitExceeded)?;
            Ok(ObjectBody::String { value, interned })
        }
        12 => {
            let mutable = dec.read_bool()?;
            let surface = dec.read_surface()?;
            Ok(ObjectBody::Image(RasterImage::from_surface(
                surface, mutable,
            )))
        }
        13 => {
            let midlet = dec.read_var_u64()?;
            if midlet == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(ObjectBody::Display {
                midlet: ObjectId(midlet),
            })
        }
        14 => {
            let len = dec.read_usize(expected_fields)?;
            if len != expected_fields {
                return Err(SnapshotError::InvalidState);
            }
            let mut fields = Vec::new();
            fields
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                fields.push(read_value(dec)?);
            }
            let title = read_opt_object_id(dec)?;
            let items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let listener = read_opt_object_id(dec)?;
            let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let command_listener = read_opt_object_id(dec)?;
            let scroll = dec.read_u32()?;
            let dirty = dec.read_bool()?;
            let slot_count = dec.read_usize(MAX_UI_COLLECTION)?;
            let mut custom_slots = Vec::new();
            custom_slots
                .try_reserve_exact(slot_count)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..slot_count {
                custom_slots.push(form_items::CustomItemSlot {
                    id: super::vm::read_object_id(dec)?,
                    origin_x: dec.read_i32()?,
                    origin_y: dec.read_i32()?,
                    width: dec.read_u32()?,
                    height: dec.read_u32()?,
                });
            }
            let shown_custom_items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let pending_state_items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            Ok(ObjectBody::Form(form::FormState {
                fields,
                title,
                items,
                listener,
                commands,
                command_listener,
                scroll,
                dirty,
                custom_slots,
                shown_custom_items,
                pending_state_items,
            }))
        }
        15 => Ok(ObjectBody::Player(read_player(dec)?)),
        16 => {
            let name = dec.read_string(MAX_STORE_NAME_BYTES)?;
            let opens = dec.read_u32()?;
            let listeners = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            Ok(ObjectBody::RecordStore {
                name,
                opens,
                listeners,
            })
        }
        17 => {
            let target = match dec.read_u8()? {
                0 => {
                    let id = dec.read_var_u64()?;
                    if id == 0 {
                        return Err(SnapshotError::InvalidState);
                    }
                    GraphicsTarget::Image(ObjectId(id))
                }
                1 => {
                    let canvas = dec.read_var_u64()?;
                    if canvas == 0 {
                        return Err(SnapshotError::InvalidState);
                    }
                    let lease = dec.read_u64()?;
                    GraphicsTarget::Screen {
                        canvas: ObjectId(canvas),
                        lease,
                    }
                }
                _ => return Err(SnapshotError::CorruptData),
            };
            let w = dec.read_u32()?;
            let h = dec.read_u32()?;
            let translation = dec.read_point()?;
            let clip = dec.read_rect()?;
            let argb = dec.read_u32()?;
            let stroke_style = match dec.read_u8()? {
                0 => StrokeStyle::Solid,
                1 => StrokeStyle::Dotted,
                _ => return Err(SnapshotError::CorruptData),
            };
            let mut state = GraphicsState::from_parts((w, h), translation, clip, argb)
                .map_err(|_| SnapshotError::InvalidState)?;
            state.set_stroke_style(stroke_style);
            let font = read_opt_object_id(dec)?;
            Ok(ObjectBody::Graphics {
                target,
                state,
                font,
            })
        }
        18 => {
            let face = dec.read_u8()?;
            let style = dec.read_u8()?;
            let size = dec.read_u8()?;
            let spec =
                font::FontSpec::from_parts(face, style, size).ok_or(SnapshotError::InvalidState)?;
            Ok(ObjectBody::Font(spec))
        }
        _ => Err(SnapshotError::CorruptData),
    }
}
