// SPDX-License-Identifier: GPL-3.0-only
//! Runtime-needed program inspection and callback/value validation helpers.
//!
//! Always compiled regardless of the `legacy-checkpoint` feature.

use super::super::*;

pub(in crate::execution) const CHECKPOINT_REFERENCE_PREPARATION_MODE: u8 = 1;
pub(in crate::execution) const CHECKPOINT_SCHEDULER_PREPARATION_MODE: u8 = 2;
pub(in crate::execution) const CHECKPOINT_MIDLET_PREPARATION_MODE: u8 = 3;

pub(in crate::execution) fn uses_midlet_notifications(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletNotify(..)))
}

pub(in crate::execution) fn uses_midlet_app_property(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletAppProperty(..)))
}

pub(in crate::execution) fn uses_midlet_platform_request(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletPlatformRequest(..)))
}

pub(in crate::execution) fn program_references_class(
    program: &IntProgram,
    matches: fn(ClassId) -> bool,
) -> bool {
    let matches_type = |value_type| match value_type {
        ValueType::Reference(class) => matches(class),
        _ => false,
    };
    program
        .fields
        .iter()
        .any(|field| matches_type(field.value_type))
        || program.methods.iter().any(|method| {
            let matches_return = match method.return_type {
                ReturnType::Reference(class) => matches(class),
                _ => false,
            };
            matches(method.owner)
                || method.parameters.iter().copied().any(matches_type)
                || matches_return
                || method
                    .exception_handlers
                    .iter()
                    .any(|handler| handler.catch_class.is_some_and(matches))
                || method
                    .instructions
                    .iter()
                    .any(|instruction| match instruction.op {
                        Op::AllocateObject(class)
                        | Op::NewTypedArray(class)
                        | Op::CheckCast(class)
                        | Op::InstanceOf(class) => matches(class),
                        Op::NewMultiArray {
                            mut class,
                            dimensions,
                        } => {
                            for _ in 0..dimensions {
                                if matches(class) {
                                    return true;
                                }
                                class = match program.class_environment.reference_component(class) {
                                    Some(component) => component,
                                    None => return false,
                                };
                            }
                            false
                        }
                        Op::Media(call) => {
                            call.operands().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::ClassCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || matches_type(call.result())
                        }
                        Op::RmsCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::RmsEnumeration(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call.result().is_some_and(matches_type)
                                || matches_type(call.receiver())
                        }
                        _ => false,
                    })
        })
}

pub(in crate::execution) fn uses_strings(program: &IntProgram) -> bool {
    http_connection::uses(program)
        || list::uses(program)
        || media::uses_listeners(&program.class_environment)
        || string_buffer::uses(program)
        || form::uses_text(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, |class| class == ClassId::String)
        || program
            .methods
            .iter()
            .flat_map(|m| &m.instructions)
            .any(|i| {
                matches!(
                    i.op,
                    Op::StringLiteral(_)
                        | Op::MidletAppProperty(..)
                        | Op::MidletPlatformRequest(..)
                        | Op::StringCall(_)
                        | Op::DoubleText(_)
                        | Op::FloatText(_)
                        | Op::SystemCall(SystemCall::GetProperty)
                        | Op::StringInit(_)
                ) || matches!(i.op, Op::BoxedIntegral(call) if call.result() == ValueType::Reference(ClassId::String))
            })
}

pub(in crate::execution) fn validate_typed_value(
    value: Value,
    expected: ValueType,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), ValueType::Int) => true,
        (Value::Long(_), ValueType::Long) => true,
        (Value::Float(_), ValueType::Float) => true,
        (Value::Double(_), ValueType::Double) => true,
        (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidObjectGraph)
    }
}

pub(in crate::execution) fn validate_heap_reference(
    value: Value,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    match value {
        Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => Ok(()),
        Value::Object(id) => match heap_object(objects, id) {
            Some(object) if object.construction_complete => Ok(()),
            _ => Err(CheckpointError::InvalidObjectGraph),
        },
        Value::UninitializedObject(_) => Err(CheckpointError::UnsupportedState),
    }
}

pub(in crate::execution) fn is_prepared_callback(method: &MethodProgram) -> bool {
    (matches!(method.owner, ClassId::User(_))
        || method.owner == ClassId::Canvas
            && ui::is_canvas_callback((method.name.as_slice(), method.descriptor.as_slice()))
        || game_canvas_binding::is_default_paint(method))
        && !method.is_static
        && is_host_callback_access(method.access_flags)
        && !method.constructor
        && method.native_hook.is_none()
        && (is_callback_descriptor(&method.descriptor)
            || ui::is_listener_callback(method)
            || media::is_listener_callback(method))
}

pub(in crate::execution) fn prepared_callback(
    program: &IntProgram,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<usize> {
    let environment = &program.class_environment;
    let (declaring, index) =
        select_class_implementation(environment, receiver_class, name, descriptor)?;
    let method = environment.class(declaring)?.methods[index].program_method?;
    is_prepared_callback(program.methods.get(method)?).then_some(method)
}

pub(in crate::execution) const MAX_CHECKPOINT_CLASS_BYTES: usize = 512 * 1024;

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
