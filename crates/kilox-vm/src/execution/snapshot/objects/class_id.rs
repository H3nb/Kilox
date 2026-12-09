// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::vm::{ClassEnvironment, ClassId, IntProgram, ObjectId, Value};
use crate::snapshot::{Decoder, Encoder, Sha256Hasher, SnapshotError};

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

pub(in crate::execution::snapshot) fn write_class_id(
    enc: &mut Encoder<'_>,
    class: ClassId,
) -> Result<(), SnapshotError> {
    let (kind, idx) = class_id_wire(class);
    enc.write_u8(kind)?;
    if kind >= 254 {
        enc.write_u16(idx)?;
    }
    Ok(())
}

pub(in crate::execution::snapshot) fn read_class_id(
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

pub(in crate::execution::snapshot) fn write_opt_object_id(
    enc: &mut Encoder<'_>,
    id: Option<ObjectId>,
) -> Result<(), SnapshotError> {
    enc.write_var_u64(id.map_or(0, |id| id.0))
}

pub(in crate::execution::snapshot) fn read_opt_object_id(
    dec: &mut Decoder<'_>,
) -> Result<Option<ObjectId>, SnapshotError> {
    let raw = dec.read_var_u64()?;
    Ok((raw != 0).then_some(ObjectId(raw)))
}

pub(in crate::execution::snapshot) fn write_object_id_vec(
    enc: &mut Encoder<'_>,
    ids: &[ObjectId],
) -> Result<(), SnapshotError> {
    enc.write_usize(ids.len())?;
    for &id in ids {
        enc.write_var_u64(id.0)?;
    }
    Ok(())
}

pub(in crate::execution::snapshot) fn read_object_id_vec(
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

pub(in crate::execution::snapshot) fn write_value(
    enc: &mut Encoder<'_>,
    value: Value,
) -> Result<(), SnapshotError> {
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

pub(in crate::execution::snapshot) fn read_value(
    dec: &mut Decoder<'_>,
) -> Result<Value, SnapshotError> {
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
