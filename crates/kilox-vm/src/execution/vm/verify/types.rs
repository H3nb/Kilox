// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub(in crate::execution) fn merge_successor_state(
    instructions: &[Instruction],
    states: &mut [Option<FrameShape>],
    pending: &mut VecDeque<usize>,
    successor: usize,
    incoming: &FrameShape,
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    let pc = instructions[successor].pc;
    match &mut states[successor] {
        None => {
            states[successor] = Some(incoming.clone());
            pending.push_back(successor);
        }
        Some(existing) => {
            if existing.stack.len() != incoming.stack.len() {
                return Err(error(pc, PrepareErrorKind::InconsistentStackJoin));
            }
            let mut changed = false;
            for (current, incoming) in existing.stack.iter_mut().zip(&incoming.stack) {
                let merged = merge_reference(*current, *incoming, environment)
                    .ok_or_else(|| error(pc, PrepareErrorKind::TypeMismatch))?;
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            for (current, incoming) in existing.locals.iter_mut().zip(&incoming.locals) {
                let merged = match (*current, *incoming) {
                    (Some(left), Some(right)) => merge_reference(left, right, environment),
                    _ => None,
                };
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            // Joining different wide types can erase the heads of both pairs.
            for slot in 1..existing.locals.len() {
                if existing.locals[slot] == Some(VerificationValue::WideTail)
                    && !existing.locals[slot - 1].is_some_and(VerificationValue::is_wide)
                {
                    existing.locals[slot] = None;
                    changed = true;
                }
            }
            let super_initialized =
                existing.constructor_super_initialized && incoming.constructor_super_initialized;
            if existing.constructor_super_initialized != super_initialized {
                existing.constructor_super_initialized = super_initialized;
                changed = true;
            }
            if changed {
                pending.push_back(successor);
            }
        }
    }
    Ok(())
}

pub(in crate::execution::vm) fn pop_type(
    stack: &mut Vec<VerificationValue>,
    pc: usize,
) -> Result<VerificationValue, PrepareError> {
    stack
        .pop()
        .ok_or_else(|| error(pc, PrepareErrorKind::StackUnderflow))
}

pub(in crate::execution::vm) fn invalidate_verifier_local_word(
    locals: &mut [Option<VerificationValue>],
    index: usize,
) {
    if index > 0 && locals[index - 1].is_some_and(VerificationValue::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(VerificationValue::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

pub(in crate::execution::vm) fn store_verifier_local(
    locals: &mut [Option<VerificationValue>],
    index: usize,
    value: VerificationValue,
    width: usize,
) {
    invalidate_verifier_local_word(locals, index);
    if width == 2 {
        invalidate_verifier_local_word(locals, index + 1);
        locals[index] = Some(value);
        locals[index + 1] = Some(VerificationValue::WideTail);
    } else {
        locals[index] = Some(value);
    }
}

pub(in crate::execution::vm) fn is_reference_value(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_)
            | VerificationValue::Null
            | VerificationValue::Uninitialized { .. }
            | VerificationValue::UninitializedThis(_)
    )
}

pub(in crate::execution::vm) fn is_initialized_reference(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_) | VerificationValue::Null
    )
}

pub(in crate::execution::vm) fn is_uninitialized(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)
    )
}

pub(in crate::execution::vm) fn assignable_to(
    value: VerificationValue,
    target: ValueType,
    environment: &ClassEnvironment,
) -> bool {
    match (value, target) {
        (VerificationValue::Int, ValueType::Int) => true,
        (VerificationValue::Long, ValueType::Long) => true,
        (VerificationValue::Float, ValueType::Float) => true,
        (VerificationValue::Double, ValueType::Double) => true,
        (VerificationValue::Null, ValueType::Reference(_)) => true,
        (VerificationValue::Reference(source), ValueType::Reference(target)) => {
            environment.is_assignable(source, target)
                || environment
                    .class(target)
                    .is_some_and(|class| class.is_interface)
        }
        _ => false,
    }
}

pub(in crate::execution::vm) fn verification_value_type(
    value_type: ValueType,
) -> VerificationValue {
    match value_type {
        ValueType::Int => VerificationValue::Int,
        ValueType::Long => VerificationValue::Long,
        ValueType::Float => VerificationValue::Float,
        ValueType::Double => VerificationValue::Double,
        ValueType::Reference(class) => VerificationValue::Reference(class),
    }
}

pub(in crate::execution::vm) fn merge_reference(
    left: VerificationValue,
    right: VerificationValue,
    environment: &ClassEnvironment,
) -> Option<VerificationValue> {
    if left == right {
        return Some(left);
    }
    match (left, right) {
        (VerificationValue::Null, VerificationValue::Reference(class))
        | (VerificationValue::Reference(class), VerificationValue::Null) => {
            Some(VerificationValue::Reference(class))
        }
        (VerificationValue::Reference(left), VerificationValue::Reference(right)) => Some(
            VerificationValue::Reference(environment.common_superclass(left, right)),
        ),
        _ => None,
    }
}

pub(in crate::execution::vm) fn superclass(class: ClassId) -> Option<ClassId> {
    match class {
        ClassId::Object | ClassId::Runnable | ClassId::Enumeration => None,
        ClassId::Throwable
        | ClassId::IntArray
        | ClassId::ByteArray
        | ClassId::BooleanArray
        | ClassId::CharArray
        | ClassId::ShortArray
        | ClassId::LongArray
        | ClassId::FloatArray
        | ClassId::DoubleArray
        | ClassId::ObjectArray
        | ClassId::TypedArray(_)
        | ClassId::String
        | ClassId::BoxedByte
        | ClassId::BoxedLong
        | ClassId::BoxedInteger
        | ClassId::Class
        | ClassId::Math
        | ClassId::System
        | ClassId::Thread => Some(ClassId::Object),
        ClassId::OutputStream => Some(ClassId::Object),
        ClassId::StandardOutputSink => Some(ClassId::OutputStream),
        ClassId::InputStream | ClassId::Reader | ClassId::Writer => Some(ClassId::Object),
        ClassId::Reference => Some(ClassId::Object),
        ClassId::WeakReference => Some(ClassId::Reference),
        ClassId::PackageInputStream => Some(ClassId::InputStream),
        ClassId::ArrayIndexOutOfBoundsException | ClassId::StringIndexOutOfBoundsException => {
            Some(ClassId::IndexOutOfBoundsException)
        }
        ClassId::NumberFormatException => Some(ClassId::IllegalArgumentException),
        ClassId::IllegalThreadStateException => Some(ClassId::IllegalArgumentException),
        ClassId::Exception => Some(ClassId::Throwable),
        ClassId::Error => Some(ClassId::Throwable),
        ClassId::NoClassDefFoundError => Some(ClassId::Error),
        ClassId::EofException | ClassId::UtfDataFormatException => Some(ClassId::IoException),
        ClassId::InterruptedException
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException => Some(ClassId::Exception),
        ClassId::IoException => Some(ClassId::Exception),
        ClassId::RuntimeException => Some(ClassId::Exception),
        ClassId::SecurityException => Some(ClassId::RuntimeException),
        ClassId::NullPointerException
        | ClassId::IllegalMonitorStateException
        | ClassId::IndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::IllegalArgumentException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::NoSuchElementException
        | ClassId::ClassCastException => Some(ClassId::RuntimeException),
        ClassId::User(_) => Some(ClassId::Object),
    }
}

pub(in crate::execution::vm) fn is_assignable(actual: ClassId, expected: ClassId) -> bool {
    let mut current = Some(actual);
    while let Some(class) = current {
        if class == expected {
            return true;
        }
        current = superclass(class);
    }
    false
}

pub(in crate::execution::vm) fn is_throwable_class(class: ClassId) -> bool {
    is_assignable(class, ClassId::Throwable)
}

pub(in crate::execution) fn class_id_for_name(name: &[u8], guest_name: &[u8]) -> Option<ClassId> {
    match name {
        b"java/lang/Object" => Some(ClassId::Object),
        math::CLASS_NAME => Some(ClassId::Math),
        b"java/lang/Runnable" => Some(ClassId::Runnable),
        b"java/lang/String" => Some(ClassId::String),
        b"java/io/Writer" => Some(ClassId::Writer),
        b"java/lang/SecurityException" => Some(ClassId::SecurityException),
        b"java/lang/Throwable" => Some(ClassId::Throwable),
        b"java/lang/Exception" => Some(ClassId::Exception),
        b"java/lang/RuntimeException" => Some(ClassId::RuntimeException),
        b"java/lang/Error" => Some(ClassId::Error),
        b"java/lang/NoClassDefFoundError" => Some(ClassId::NoClassDefFoundError),
        b"java/lang/NullPointerException" => Some(ClassId::NullPointerException),
        b"java/lang/IllegalMonitorStateException" => Some(ClassId::IllegalMonitorStateException),
        b"java/lang/IllegalThreadStateException" => Some(ClassId::IllegalThreadStateException),
        b"java/lang/InterruptedException" => Some(ClassId::InterruptedException),
        b"java/lang/Thread" => Some(ClassId::Thread),
        b"[I" => Some(ClassId::IntArray),
        b"[B" => Some(ClassId::ByteArray),
        b"[Z" => Some(ClassId::BooleanArray),
        b"[C" => Some(ClassId::CharArray),
        b"[S" => Some(ClassId::ShortArray),
        b"[J" => Some(ClassId::LongArray),
        b"[F" => Some(ClassId::FloatArray),
        b"[D" => Some(ClassId::DoubleArray),
        b"[Ljava/lang/Object;" => Some(ClassId::ObjectArray),
        b"java/lang/IndexOutOfBoundsException" => Some(ClassId::IndexOutOfBoundsException),
        b"java/lang/ArrayIndexOutOfBoundsException" => {
            Some(ClassId::ArrayIndexOutOfBoundsException)
        }
        b"java/lang/NegativeArraySizeException" => Some(ClassId::NegativeArraySizeException),
        b"java/lang/ArrayStoreException" => Some(ClassId::ArrayStoreException),
        b"java/lang/StringIndexOutOfBoundsException" => {
            Some(ClassId::StringIndexOutOfBoundsException)
        }
        b"java/lang/IllegalArgumentException" => Some(ClassId::IllegalArgumentException),
        b"java/lang/IllegalStateException" => Some(ClassId::IllegalStateException),
        b"java/lang/ArithmeticException" => Some(ClassId::ArithmeticException),
        b"java/lang/ClassCastException" => Some(ClassId::ClassCastException),
        b"java/lang/NumberFormatException" => Some(ClassId::NumberFormatException),
        name if name == guest_name => Some(ClassId::User(0)),
        _ => None,
    }
}

pub(in crate::execution) fn class_name(class: ClassId) -> Option<&'static str> {
    match class {
        ClassId::Object => Some("java.lang.Object"),
        ClassId::Runnable => Some("java.lang.Runnable"),
        ClassId::Enumeration => Some("java.util.Enumeration"),
        ClassId::NoSuchElementException => Some("java.util.NoSuchElementException"),
        ClassId::Reference => Some("java.lang.ref.Reference"),
        ClassId::WeakReference => Some("java.lang.ref.WeakReference"),
        ClassId::SecurityException => Some("java.lang.SecurityException"),
        ClassId::Class => Some("java.lang.Class"),
        ClassId::ClassNotFoundException => Some("java.lang.ClassNotFoundException"),
        ClassId::Math => Some("java.lang.Math"),
        ClassId::InstantiationException => Some("java.lang.InstantiationException"),
        ClassId::IllegalAccessException => Some("java.lang.IllegalAccessException"),
        ClassId::String => Some("java.lang.String"),
        ClassId::BoxedByte => Some("java.lang.Byte"),
        ClassId::BoxedLong => Some("java.lang.Long"),
        ClassId::BoxedInteger => Some("java.lang.Integer"),
        ClassId::Throwable => Some("java.lang.Throwable"),
        ClassId::Exception => Some("java.lang.Exception"),
        ClassId::RuntimeException => Some("java.lang.RuntimeException"),
        ClassId::Error => Some("java.lang.Error"),
        ClassId::NoClassDefFoundError => Some("java.lang.NoClassDefFoundError"),
        ClassId::NullPointerException => Some("java.lang.NullPointerException"),
        ClassId::IllegalMonitorStateException => Some("java.lang.IllegalMonitorStateException"),
        ClassId::IllegalThreadStateException => Some("java.lang.IllegalThreadStateException"),
        ClassId::InterruptedException => Some("java.lang.InterruptedException"),
        ClassId::Thread => Some("java.lang.Thread"),
        ClassId::IntArray => Some("[I"),
        ClassId::ByteArray => Some("[B"),
        ClassId::BooleanArray => Some("[Z"),
        ClassId::CharArray => Some("[C"),
        ClassId::ShortArray => Some("[S"),
        ClassId::LongArray => Some("[J"),
        ClassId::FloatArray => Some("[F"),
        ClassId::DoubleArray => Some("[D"),
        ClassId::ObjectArray => Some("[Ljava/lang/Object;"),
        ClassId::IndexOutOfBoundsException => Some("java.lang.IndexOutOfBoundsException"),
        ClassId::ArrayIndexOutOfBoundsException => Some("java.lang.ArrayIndexOutOfBoundsException"),
        ClassId::StringIndexOutOfBoundsException => {
            Some("java.lang.StringIndexOutOfBoundsException")
        }
        ClassId::NegativeArraySizeException => Some("java.lang.NegativeArraySizeException"),
        ClassId::ArrayStoreException => Some("java.lang.ArrayStoreException"),
        ClassId::IllegalArgumentException => Some("java.lang.IllegalArgumentException"),
        ClassId::IllegalStateException => Some("java.lang.IllegalStateException"),
        ClassId::ArithmeticException => Some("java.lang.ArithmeticException"),
        ClassId::ClassCastException => Some("java.lang.ClassCastException"),
        ClassId::NumberFormatException => Some("java.lang.NumberFormatException"),
        ClassId::IoException => Some("java.io.IOException"),
        ClassId::EofException => Some("java.io.EOFException"),
        ClassId::UtfDataFormatException => Some("java.io.UTFDataFormatException"),
        ClassId::OutputStream => Some("java.io.OutputStream"),
        ClassId::StandardOutputSink => Some("org.kilox.internal.StandardOutputSink"),
        ClassId::InputStream => Some("java.io.InputStream"),
        ClassId::Reader => Some("java.io.Reader"),
        ClassId::Writer => Some("java.io.Writer"),
        ClassId::PackageInputStream => Some("org.kilox.internal.PackageInputStream"),
        ClassId::System => Some("java.lang.System"),
        ClassId::User(_) | ClassId::TypedArray(_) => None,
    }
}
