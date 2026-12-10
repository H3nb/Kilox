// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room native hooks for sandboxed JSR-75 `FileConnection` (`VirtualFileSystem`).

mod ops;

use crate::execution::vm::MidpClass;
use kilox_host::vfs::MAX_VFS_URL_BYTES;
use kilox_host::{VfsAccess, VfsError, VfsPath, VirtualFileSystem};

use super::NativeId;
use crate::execution::cldc::strings::StringFault;
use crate::execution::midp_net_rms::http_connection;
use crate::execution::vm::NativeFault;
use crate::execution::vm::{
    enqueue_bundle_method, error, gc::AllocationNeed, ArrayKind, BundleMethodQueue, ClassId,
    ExecutionError, IntFrame, IntMachine, MachineOutcome, Op, PrepareError, PrepareErrorKind,
    ProfileCall, SessionServiceHandler, Step, Value, MAX_FRAMES,
};

use self::ops::{
    create_file, delete_entry, directory_size, list_dir, list_roots, mkdir, open_check, path_part,
    read_at, rename_entry, set_attr, set_file_connection, stat_long, sync_file, truncate_file,
    validate_stream, write_at,
};

pub(in crate::execution) const KILOX_CONNECTOR_NAME: &[u8] =
    b"javax/microedition/io/KiloxConnector";
const FILE_CONN_CLASS: &[u8] = b"javax/microedition/io/file/KiloxFileConnection";
const FILE_REGISTRY_CLASS: &[u8] = b"javax/microedition/io/file/FileSystemRegistry";

const MODE_READ: i32 = 1;
const MODE_WRITE: i32 = 2;
const MODE_READ_WRITE: i32 = 3;

const STAT_EXISTS: i32 = 0;
const STAT_IS_DIR: i32 = 1;
const STAT_CAN_READ: i32 = 2;
const STAT_CAN_WRITE: i32 = 3;
const STAT_IS_HIDDEN: i32 = 4;
const STAT_SIZE: i32 = 5;
const STAT_LAST_MODIFIED: i32 = 6;
const STAT_TOTAL_SIZE: i32 = 7;
const STAT_AVAIL_SIZE: i32 = 8;
const STAT_USED_SIZE: i32 = 9;

const PART_NAME: i32 = 0;
const PART_PATH: i32 = 1;
const PART_URL: i32 = 2;

const ATTR_READABLE: i32 = 0;
const ATTR_WRITABLE: i32 = 1;
const ATTR_HIDDEN: i32 = 2;

const MAX_DIR_WALK_NODES: usize = 4_096;

/// Prepares `KiloxConnector` methods on-demand when the MIDP classlib bundle is
/// loaded while keeping `Op::ProfileCall(ProfileCall::HttpCall(call))` as the zero-overhead fast path for HTTP.
pub(in crate::execution) fn lower_connector_call(
    queue: &mut BundleMethodQueue<'_, '_>,
    target_owner: &[u8],
    name: &[u8],
    descriptor: &[u8],
    call: http_connection::Call,
    allow_session_services: bool,
    pc: usize,
) -> Result<Op, PrepareError> {
    if !allow_session_services {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("HTTP connections require a package session"),
        ));
    }
    if target_owner == b"javax/microedition/io/Connector" {
        if let Some(router) = queue.environment.id_for_name(KILOX_CONNECTOR_NAME) {
            if let Some(member) = queue.environment.class(router).and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|m| m.name == name && m.descriptor == descriptor)
            }) {
                let _ = enqueue_bundle_method(router, member, queue, pc)?;
            }
        }
    }
    Ok(Op::ProfileCall(ProfileCall::HttpCall(call)))
}

/// Dispatches `file:` URLs from `Connector.open*` into `KiloxConnector` without
/// adding any extra frames or steps to HTTP calls.
pub(in crate::execution) fn try_dispatch_file_connector(
    machine: &mut IntMachine,
    call: http_connection::Call,
    current: usize,
    start: usize,
    pc: usize,
    url: &str,
) -> Option<Step> {
    if !url
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
    {
        return None;
    }
    let (name, descriptor): (&[u8], &[u8]) = match call {
        http_connection::Call::OpenDefault => (
            b"open",
            b"(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        ),
        http_connection::Call::OpenMode => (
            b"open",
            b"(Ljava/lang/String;I)Ljavax/microedition/io/Connection;",
        ),
        http_connection::Call::OpenModeTimeout => (
            b"open",
            b"(Ljava/lang/String;IZ)Ljavax/microedition/io/Connection;",
        ),
        http_connection::Call::ConnectorOpenInputStream => (
            b"openInputStream",
            b"(Ljava/lang/String;)Ljava/io/InputStream;",
        ),
        http_connection::Call::ConnectorOpenDataInputStream => (
            b"openDataInputStream",
            b"(Ljava/lang/String;)Ljava/io/DataInputStream;",
        ),
        http_connection::Call::ConnectorOpenOutputStream => (
            b"openOutputStream",
            b"(Ljava/lang/String;)Ljava/io/OutputStream;",
        ),
        http_connection::Call::ConnectorOpenDataOutputStream => (
            b"openDataOutputStream",
            b"(Ljava/lang/String;)Ljava/io/DataOutputStream;",
        ),
        _ => return None,
    };
    let router = machine
        .program
        .class_environment
        .id_for_name(KILOX_CONNECTOR_NAME)?;
    let target = machine
        .program
        .class_environment
        .class(router)?
        .methods
        .iter()
        .find(|m| m.name == name && m.descriptor == descriptor)?
        .program_method?;
    if machine.frames.len() >= MAX_FRAMES {
        machine.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
        return Some(Step::Failed(ExecutionError::CallDepthExceeded));
    }
    let scratch = machine.frame_scratch.pop();
    let callee_frame = IntFrame::new_with_scratch(
        target,
        &machine.program.methods[target],
        None,
        &machine.frames[current].stack[start..],
        Some(pc),
        scratch,
    );
    machine.frames[current].position += 1;
    machine.frames[current].stack.truncate(start);
    machine.frames.push(callee_frame);
    Some(Step::Advanced {
        next_pc: machine.pc(),
    })
}

pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    match (owner, name, descriptor) {
        (FILE_REGISTRY_CLASS, b"nativeIsSupported", b"()Z") => Some(NativeId::VfsIsSupported),
        (FILE_REGISTRY_CLASS, b"nativeListRoots", b"()[Ljava/lang/String;") => {
            Some(NativeId::VfsListRoots)
        }
        (FILE_CONN_CLASS, b"nativeOpenCheck", b"(Ljava/lang/String;I)Ljava/lang/String;") => {
            Some(NativeId::VfsOpenCheck)
        }
        (FILE_CONN_CLASS, b"nativeValidateStream", b"(Ljava/lang/String;Z)J") => {
            Some(NativeId::VfsValidateStream)
        }
        (FILE_CONN_CLASS, b"nativeStatLong", b"(Ljava/lang/String;I)J") => {
            Some(NativeId::VfsStatLong)
        }
        (FILE_CONN_CLASS, b"nativeDirectorySize", b"(Ljava/lang/String;Z)J") => {
            Some(NativeId::VfsDirectorySize)
        }
        (
            FILE_CONN_CLASS,
            b"nativeList",
            b"(Ljava/lang/String;Ljava/lang/String;Z)[Ljava/lang/String;",
        ) => Some(NativeId::VfsList),
        (FILE_CONN_CLASS, b"nativeCreateFile", b"(Ljava/lang/String;)V") => {
            Some(NativeId::VfsCreateFile)
        }
        (FILE_CONN_CLASS, b"nativeMkdir", b"(Ljava/lang/String;)V") => Some(NativeId::VfsMkdir),
        (FILE_CONN_CLASS, b"nativeDelete", b"(Ljava/lang/String;)V") => Some(NativeId::VfsDelete),
        (
            FILE_CONN_CLASS,
            b"nativeRename",
            b"(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        ) => Some(NativeId::VfsRename),
        (FILE_CONN_CLASS, b"nativeTruncate", b"(Ljava/lang/String;J)V") => {
            Some(NativeId::VfsTruncate)
        }
        (FILE_CONN_CLASS, b"nativeSetAttr", b"(Ljava/lang/String;IZ)V") => {
            Some(NativeId::VfsSetAttr)
        }
        (
            FILE_CONN_CLASS,
            b"nativeSetFileConnection",
            b"(Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;",
        ) => Some(NativeId::VfsSetFileConnection),
        (FILE_CONN_CLASS, b"nativePathPart", b"(Ljava/lang/String;I)Ljava/lang/String;") => {
            Some(NativeId::VfsPathPart)
        }
        (FILE_CONN_CLASS, b"nativeReadAt", b"(Ljava/lang/String;J[BII)I") => {
            Some(NativeId::VfsReadAt)
        }
        (FILE_CONN_CLASS, b"nativeWriteAt", b"(Ljava/lang/String;J[BII)I") => {
            Some(NativeId::VfsWriteAt)
        }
        (FILE_CONN_CLASS, b"nativeSync", b"(Ljava/lang/String;)V") => Some(NativeId::VfsSync),
        _ => None,
    }
}

pub(super) fn list_allocation_need(
    id: NativeId,
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> AllocationNeed {
    let Some(vfs) = services.and_then(SessionServiceHandler::vfs) else {
        return AllocationNeed::ArrayBatch {
            objects: 2,
            bytes: ArrayKind::Reference.element_bytes(),
        };
    };
    let count = match id {
        NativeId::VfsListRoots => vfs.roots().len(),
        NativeId::VfsList => local_string_read(machine, frame, 0)
            .and_then(|url| VfsPath::parse_file_url(&url).ok())
            .and_then(|path| vfs.list(&path).ok())
            .map_or(0, |entries| entries.len()),
        _ => 0,
    };
    let clamped = count.min(kilox_host::vfs::DEFAULT_MAX_DIR_ENTRIES);
    AllocationNeed::ArrayStringBatch {
        objects: clamped.saturating_add(2),
        array_bytes: ArrayKind::Reference.element_bytes().saturating_mul(clamped),
        string_bytes: clamped.saturating_mul(kilox_host::vfs::MAX_VFS_SEGMENT_BYTES * 2),
    }
}

pub(super) fn string_allocation_need() -> AllocationNeed {
    AllocationNeed::String(MAX_VFS_URL_BYTES * 2)
}

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    match id {
        NativeId::VfsIsSupported => {
            let supported = services
                .as_deref()
                .and_then(SessionServiceHandler::vfs)
                .is_some();
            Ok(Some(Value::Int(i32::from(supported))))
        }
        NativeId::VfsListRoots => list_roots(machine, services.as_deref()),
        NativeId::VfsOpenCheck => open_check(machine, frame_index, services.as_deref()),
        NativeId::VfsValidateStream => validate_stream(machine, frame_index, services.as_deref()),
        NativeId::VfsStatLong => stat_long(machine, frame_index, services.as_deref()),
        NativeId::VfsDirectorySize => directory_size(machine, frame_index, services.as_deref()),
        NativeId::VfsList => list_dir(machine, frame_index, services.as_deref()),
        NativeId::VfsCreateFile => create_file(machine, frame_index, services),
        NativeId::VfsMkdir => mkdir(machine, frame_index, services),
        NativeId::VfsDelete => delete_entry(machine, frame_index, services),
        NativeId::VfsRename => rename_entry(machine, frame_index, services),
        NativeId::VfsTruncate => truncate_file(machine, frame_index, services),
        NativeId::VfsSetAttr => set_attr(machine, frame_index, services),
        NativeId::VfsSetFileConnection => {
            set_file_connection(machine, frame_index, services.as_deref())
        }
        NativeId::VfsPathPart => path_part(machine, frame_index, services.as_deref()),
        NativeId::VfsReadAt => read_at(machine, frame_index, services.as_deref()),
        NativeId::VfsWriteAt => write_at(machine, frame_index, services),
        NativeId::VfsSync => sync_file(machine, frame_index, services),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn require_vfs<'a>(
    machine: &IntMachine,
    services: Option<&'a dyn SessionServiceHandler>,
) -> Result<&'a dyn VirtualFileSystem, NativeFault> {
    services
        .and_then(SessionServiceHandler::vfs)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))
}

fn now_millis(services: Option<&dyn SessionServiceHandler>) -> i64 {
    services
        .and_then(SessionServiceHandler::current_time_millis)
        .unwrap_or(0)
}

fn local_string(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<String, NativeFault> {
    let val = machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    if val == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let text = machine.string_value(val).map_err(map_string_fault)?;
    Ok(String::from_utf16_lossy(text.as_units()))
}

fn local_string_read(machine: &IntMachine, frame: &IntFrame, slot: usize) -> Option<String> {
    let val = frame.locals.get(slot).copied().flatten()?;
    let text = machine.string_value(val).ok()?;
    Some(String::from_utf16_lossy(text.as_units()))
}

fn local_int(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i32, NativeFault> {
    match machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
    {
        Some(Value::Int(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn local_long(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i64, NativeFault> {
    match machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
    {
        Some(Value::Long(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn parse_url_arg(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<VfsPath, NativeFault> {
    let raw = local_string(machine, frame_index, slot)?;
    VfsPath::parse_file_url(&raw).map_err(map_vfs_error)
}

fn map_string_fault(fault: StringFault) -> NativeFault {
    match fault {
        StringFault::Guest(class) => NativeFault::Guest(class),
        StringFault::Host(err) => NativeFault::Host(err),
    }
}

fn map_vfs_error(err: VfsError) -> NativeFault {
    match err {
        VfsError::InvalidUrl | VfsError::InvalidName => {
            NativeFault::Guest(ClassId::IllegalArgumentException)
        }
        VfsError::PermissionDenied => NativeFault::Guest(ClassId::SecurityException),
        VfsError::AllocationFailed => NativeFault::Host(ExecutionError::AllocationFailed),
        _ => NativeFault::Guest(ClassId::IoException),
    }
}

fn check_mode_permission(access: VfsAccess, mode: i32) -> Result<(), NativeFault> {
    let needs_read = matches!(mode, MODE_READ | MODE_READ_WRITE);
    let needs_write = matches!(mode, MODE_WRITE | MODE_READ_WRITE);
    if (needs_read && !access.can_read()) || (needs_write && !access.can_write()) {
        return Err(NativeFault::Guest(ClassId::SecurityException));
    }
    Ok(())
}
