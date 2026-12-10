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
        ClassId::User(11)
        | ClassId::User(13)
        | ClassId::User(15)
        | ClassId::User(16)
        | ClassId::User(17)
        | ClassId::User(84)
        | ClassId::User(85)
        | ClassId::User(86)
        | ClassId::User(87)
        | ClassId::User(88)
        | ClassId::User(89)
        | ClassId::Object
        | ClassId::Runnable
        | ClassId::Enumeration => None,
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
        ClassId::User(10) => Some(ClassId::Object),
        ClassId::User(12) => Some(ClassId::Object),
        ClassId::User(14) => Some(ClassId::Exception),
        ClassId::User(29) => Some(ClassId::Object),
        ClassId::User(30) => Some(ClassId::Exception),
        ClassId::User(45) => Some(ClassId::Object),
        ClassId::User(46) => Some(ClassId::Object),
        ClassId::User(47) => Some(ClassId::Object),
        ClassId::User(56) => Some(ClassId::Object),
        ClassId::User(57) => Some(ClassId::Object),
        ClassId::User(58) => Some(midp_class(57)), // Canvas -> Displayable
        ClassId::User(59) => Some(midp_class(58)), // GameCanvas -> Canvas
        ClassId::User(60) => Some(midp_class(57)), // Screen -> Displayable
        ClassId::User(61) => Some(midp_class(60)), // Form -> Screen
        ClassId::User(62) => Some(ClassId::Object),
        ClassId::User(63) => Some(ClassId::Object),
        ClassId::User(64) => Some(ClassId::Object),
        ClassId::User(65) => Some(ClassId::Object),
        ClassId::User(72) => Some(ClassId::Object),
        ClassId::User(73) => Some(ClassId::Exception),
        ClassId::User(74) => Some(midp_class(73)),
        ClassId::User(75) => Some(midp_class(73)),
        ClassId::User(76) => Some(midp_class(73)),
        ClassId::User(77) => Some(midp_class(73)),
        ClassId::User(90) => Some(ClassId::Object),
        ClassId::User(91) => Some(ClassId::Object),
        ClassId::User(92) => Some(ClassId::InputStream),
        ClassId::User(94) => Some(ClassId::IoException),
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
        b"javax/microedition/io/Connection" => Some(ClassId::User(84)),
        b"javax/microedition/io/InputConnection" => Some(ClassId::User(85)),
        b"javax/microedition/io/OutputConnection" => Some(ClassId::User(86)),
        b"javax/microedition/io/StreamConnection" => Some(ClassId::User(87)),
        b"javax/microedition/io/ContentConnection" => Some(ClassId::User(88)),
        b"javax/microedition/io/HttpConnection" => Some(ClassId::User(89)),
        b"javax/microedition/io/Connector" => Some(ClassId::User(91)),
        b"javax/microedition/io/ConnectionNotFoundException" => Some(ClassId::User(94)),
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
        b"javax/microedition/lcdui/Image" => Some(ClassId::User(45)),
        b"javax/microedition/lcdui/Graphics" => Some(ClassId::User(46)),
        b"javax/microedition/lcdui/Font" => Some(ClassId::User(47)),
        b"java/lang/StringIndexOutOfBoundsException" => {
            Some(ClassId::StringIndexOutOfBoundsException)
        }
        b"javax/microedition/lcdui/game/GameCanvas" => Some(ClassId::User(59)),
        b"javax/microedition/lcdui/Command" => Some(ClassId::User(64)),
        b"javax/microedition/lcdui/CommandListener" => Some(ClassId::User(65)),
        b"javax/microedition/rms/RecordStore" => Some(ClassId::User(72)),
        b"javax/microedition/rms/RecordStoreException" => Some(ClassId::User(73)),
        b"javax/microedition/rms/RecordStoreNotFoundException" => Some(ClassId::User(74)),
        b"javax/microedition/rms/RecordStoreNotOpenException" => Some(ClassId::User(75)),
        b"javax/microedition/rms/RecordStoreFullException" => Some(ClassId::User(76)),
        b"javax/microedition/rms/InvalidRecordIDException" => Some(ClassId::User(77)),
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
        ClassId::User(84) => Some("javax.microedition.io.Connection"),
        ClassId::User(85) => Some("javax.microedition.io.InputConnection"),
        ClassId::User(86) => Some("javax.microedition.io.OutputConnection"),
        ClassId::User(87) => Some("javax.microedition.io.StreamConnection"),
        ClassId::User(88) => Some("javax.microedition.io.ContentConnection"),
        ClassId::User(89) => Some("javax.microedition.io.HttpConnection"),
        ClassId::User(90) => Some("kilox.internal.HttpConnectionImpl"),
        ClassId::User(91) => Some("javax.microedition.io.Connector"),
        ClassId::User(92) => Some("kilox.internal.HttpInputStream"),
        ClassId::SecurityException => Some("java.lang.SecurityException"),
        ClassId::User(94) => Some("javax.microedition.io.ConnectionNotFoundException"),
        ClassId::Class => Some("java.lang.Class"),
        ClassId::ClassNotFoundException => Some("java.lang.ClassNotFoundException"),
        ClassId::Math => Some("java.lang.Math"),
        ClassId::InstantiationException => Some("java.lang.InstantiationException"),
        ClassId::IllegalAccessException => Some("java.lang.IllegalAccessException"),
        ClassId::User(10) => Some("javax.microedition.media.Manager"),
        ClassId::User(11) => Some("javax.microedition.media.Player"),
        ClassId::User(12) => Some("kilox.internal.PcmPlayer"),
        ClassId::User(13) => Some("javax.microedition.media.PlayerListener"),
        ClassId::User(14) => Some("javax.microedition.media.MediaException"),
        ClassId::User(15) => Some("javax.microedition.media.Controllable"),
        ClassId::User(16) => Some("javax.microedition.media.Control"),
        ClassId::User(17) => Some("javax.microedition.media.control.VolumeControl"),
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
        ClassId::User(29) => Some("javax.microedition.midlet.MIDlet"),
        ClassId::User(30) => Some("javax.microedition.midlet.MIDletStateChangeException"),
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
        ClassId::User(45) => Some("javax.microedition.lcdui.Image"),
        ClassId::User(46) => Some("javax.microedition.lcdui.Graphics"),
        ClassId::User(47) => Some("javax.microedition.lcdui.Font"),
        ClassId::IllegalArgumentException => Some("java.lang.IllegalArgumentException"),
        ClassId::IllegalStateException => Some("java.lang.IllegalStateException"),
        ClassId::ArithmeticException => Some("java.lang.ArithmeticException"),
        ClassId::ClassCastException => Some("java.lang.ClassCastException"),
        ClassId::NumberFormatException => Some("java.lang.NumberFormatException"),
        ClassId::IoException => Some("java.io.IOException"),
        ClassId::EofException => Some("java.io.EOFException"),
        ClassId::UtfDataFormatException => Some("java.io.UTFDataFormatException"),
        ClassId::User(56) => Some("javax.microedition.lcdui.Display"),
        ClassId::User(57) => Some("javax.microedition.lcdui.Displayable"),
        ClassId::User(58) => Some("javax.microedition.lcdui.Canvas"),
        ClassId::User(59) => Some("javax.microedition.lcdui.game.GameCanvas"),
        ClassId::User(60) => Some("javax.microedition.lcdui.Screen"),
        ClassId::User(61) => Some("javax.microedition.lcdui.Form"),
        ClassId::User(62) => Some("javax.microedition.lcdui.Item"),
        ClassId::User(63) => Some("javax.microedition.lcdui.ItemStateListener"),
        ClassId::User(64) => Some("javax.microedition.lcdui.Command"),
        ClassId::User(65) => Some("javax.microedition.lcdui.CommandListener"),
        ClassId::OutputStream => Some("java.io.OutputStream"),
        ClassId::StandardOutputSink => Some("org.kilox.internal.StandardOutputSink"),
        ClassId::InputStream => Some("java.io.InputStream"),
        ClassId::Reader => Some("java.io.Reader"),
        ClassId::Writer => Some("java.io.Writer"),
        ClassId::PackageInputStream => Some("org.kilox.internal.PackageInputStream"),
        ClassId::System => Some("java.lang.System"),
        ClassId::User(72) => Some("javax.microedition.rms.RecordStore"),
        ClassId::User(73) => Some("javax.microedition.rms.RecordStoreException"),
        ClassId::User(74) => Some("javax.microedition.rms.RecordStoreNotFoundException"),
        ClassId::User(75) => Some("javax.microedition.rms.RecordStoreNotOpenException"),
        ClassId::User(76) => Some("javax.microedition.rms.RecordStoreFullException"),
        ClassId::User(77) => Some("javax.microedition.rms.InvalidRecordIDException"),
        ClassId::User(_) | ClassId::TypedArray(_) => None,
    }
}
