// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub(in crate::execution::vm) fn exception_constructor_id(
    class: ClassId,
    root_count: usize,
) -> Option<usize> {
    match class {
        ClassId::Object => Some(1),
        ClassId::Throwable => Some(2),
        ClassId::Exception => root_count.checked_add(2),
        ClassId::RuntimeException => root_count.checked_add(3),
        ClassId::NullPointerException => root_count.checked_add(4),
        ClassId::IllegalMonitorStateException => root_count.checked_add(5),
        ClassId::Midlet
        | ClassId::Runnable
        | ClassId::Enumeration
        | ClassId::Reference
        | ClassId::WeakReference
        | ClassId::MidletStateChangeException
        | ClassId::IllegalThreadStateException
        | ClassId::InterruptedException
        | ClassId::Thread
        | ClassId::User(_)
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
        | ClassId::IndexOutOfBoundsException
        | ClassId::ArrayIndexOutOfBoundsException
        | ClassId::StringIndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::Image
        | ClassId::Graphics
        | ClassId::Font
        | ClassId::IllegalArgumentException
        | ClassId::NumberFormatException
        | ClassId::NoSuchElementException
        | ClassId::IoException
        | ClassId::EofException
        | ClassId::UtfDataFormatException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::ClassCastException
        | ClassId::Error
        | ClassId::NoClassDefFoundError
        | ClassId::Display
        | ClassId::Displayable
        | ClassId::Canvas
        | ClassId::GameCanvas
        | ClassId::Screen
        | ClassId::Form
        | ClassId::Item
        | ClassId::ItemStateListener
        | ClassId::Command
        | ClassId::CommandListener
        | ClassId::OutputStream
        | ClassId::StandardOutputSink
        | ClassId::InputStream
        | ClassId::PackageInputStream
        | ClassId::Reader
        | ClassId::Writer
        | ClassId::System
        | ClassId::Class
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException
        | ClassId::Math
        | ClassId::MediaManager
        | ClassId::Player
        | ClassId::PcmPlayer
        | ClassId::PlayerListener
        | ClassId::MediaException
        | ClassId::Controllable
        | ClassId::MediaControl
        | ClassId::VolumeControl
        | ClassId::RecordStore
        | ClassId::RecordStoreException
        | ClassId::RecordStoreNotFoundException
        | ClassId::RecordStoreNotOpenException
        | ClassId::RecordStoreFullException
        | ClassId::InvalidRecordIdException => None,
        ClassId::HttpConnectionImpl
        | ClassId::Connector
        | ClassId::HttpInputStream
        | ClassId::SecurityException
        | ClassId::ConnectionNotFoundException
        | ClassId::Connection
        | ClassId::InputConnection
        | ClassId::OutputConnection
        | ClassId::StreamConnection
        | ClassId::ContentConnection
        | ClassId::HttpConnection => None,
    }
}

pub(in crate::execution::vm) fn register_bootstrap_constructors(
    environment: &mut ClassEnvironment,
    root_count: usize,
) {
    for class in [
        ClassId::Object,
        ClassId::Throwable,
        ClassId::Exception,
        ClassId::RuntimeException,
        ClassId::NullPointerException,
        ClassId::IllegalMonitorStateException,
    ] {
        let Some(program_method) = exception_constructor_id(class, root_count) else {
            continue;
        };
        environment
            .class_mut(class)
            .expect("bootstrap class exists")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(program_method),
            });
    }
}

pub(in crate::execution) fn bootstrap_super_constructor(
    owner: ClassId,
    super_constructor: usize,
) -> MethodProgram {
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(super_constructor),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner,
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(in crate::execution) fn ensure_runtime_exception_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    owner: ClassId,
    pc: usize,
) -> Result<usize, PrepareError> {
    if superclass(owner) != Some(ClassId::RuntimeException) {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    }
    let existing = queue.environment.class(owner).and_then(|class| {
        class
            .methods
            .iter()
            .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
    });
    if let Some(id) = existing.and_then(|index| {
        queue
            .environment
            .class(owner)
            .and_then(|class| class.methods[index].program_method)
    }) {
        return Ok(id);
    }
    let parent = queue
        .environment
        .declared_method(ClassId::RuntimeException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    if existing.is_none() {
        queue
            .environment
            .class_mut(owner)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    }
    let id = queue.methods.len();
    queue
        .methods
        .push(Some(bootstrap_super_constructor(owner, parent)));
    let class = queue
        .environment
        .class_mut(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    if let Some(index) = existing {
        class.methods[index].program_method = Some(id);
    } else {
        class.methods.push(MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            access_flags: 0x0001,
            program_method: Some(id),
        });
    }
    Ok(id)
}

pub(in crate::execution::vm) fn number_format_exception_constructor_target(
    environment: &mut ClassEnvironment,
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    const NAME: &[u8] = b"<init>";
    const DESCRIPTOR: &[u8] = b"()V";

    if let Some(target) = environment
        .declared_method(ClassId::NumberFormatException, NAME, DESCRIPTOR)
        .and_then(|method| method.program_method)
    {
        return Ok(target);
    }

    let runtime_constructor = methods
        .iter()
        .position(|method| {
            method.as_ref().is_some_and(|method| {
                method.owner == ClassId::RuntimeException
                    && method.constructor
                    && method.name == NAME
                    && method.descriptor == DESCRIPTOR
            })
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    environment
        .class_mut(ClassId::NumberFormatException)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    methods
        .try_reserve(2)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;

    let illegal_argument_constructor = methods.len();
    let number_format_constructor = illegal_argument_constructor + 1;
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalArgumentException,
        runtime_constructor,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NumberFormatException,
        illegal_argument_constructor,
    )));
    environment
        .class_mut(ClassId::NumberFormatException)
        .expect("NumberFormatException was checked above")
        .methods
        .push(MethodDeclaration {
            name: NAME.to_vec(),
            descriptor: DESCRIPTOR.to_vec(),
            access_flags: 0x0001,
            program_method: Some(number_format_constructor),
        });
    Ok(number_format_constructor)
}
