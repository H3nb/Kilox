// SPDX-License-Identifier: MPL-2.0
//! Runtime native hooks for JSR-75 FileConnection.

pub(crate) mod ops;

use self::ops::{
    create_file, delete_entry, directory_size, list_dir, list_roots, mkdir, open_check, path_part,
    read_at, rename_entry, set_attr, set_file_connection, stat_long, sync_file, truncate_file,
    validate_stream, write_at,
};
use crate::profile::native_api::{self, AllocationNeed, ClassId, NativeFault, NativeId};
use kilox_host::vfs::MAX_VFS_URL_BYTES;
use kilox_host::{VfsAccess, VfsError, VfsPath, VirtualFileSystem};
use kilox_vm::execution::{
    ExecutionError, IntFrame, IntMachine, ObjectId, SessionServiceHandler, Value,
};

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

pub(in crate::profile) fn invoke(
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
        .ok_or(NativeFault::Guest(connection_not_found(machine)))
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
    let val = native_api::local(machine, frame_index, slot).unwrap_or(Value::Null);
    if val == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let units = native_api::string_units(machine, val)?;
    if units.len() > MAX_VFS_URL_BYTES {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    Ok(String::from_utf16_lossy(units))
}

fn local_int(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i32, NativeFault> {
    match native_api::local(machine, frame_index, slot) {
        Some(Value::Int(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn local_long(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i64, NativeFault> {
    match native_api::local(machine, frame_index, slot) {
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

fn connection_not_found(machine: &IntMachine) -> ClassId {
    native_api::named_class(
        machine,
        b"javax/microedition/io/ConnectionNotFoundException",
    )
    .unwrap_or(ClassId::IoException)
}

const FILE_CONN_CLASS: &[u8] = b"javax/microedition/io/file/KiloxFileConnection";
const FILE_REGISTRY_CLASS: &[u8] = b"javax/microedition/io/file/FileSystemRegistry";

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
    stack: &kilox_vm::execution::ThreadStack,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> AllocationNeed {
    let Some(vfs) = services.and_then(SessionServiceHandler::vfs) else {
        return AllocationNeed::ArrayBatch {
            objects: 2,
            bytes: std::mem::size_of::<ObjectId>(),
        };
    };
    let count = match id {
        NativeId::VfsListRoots => vfs.roots().len(),
        NativeId::VfsList => local_string_read(machine, stack, frame, 0)
            .and_then(|url| VfsPath::parse_file_url(&url).ok())
            .and_then(|path| vfs.list(&path).ok())
            .map_or(0, |entries| entries.len()),
        _ => 0,
    };
    let clamped = count.min(kilox_host::vfs::DEFAULT_MAX_DIR_ENTRIES);
    AllocationNeed::ArrayStringBatch {
        objects: clamped.saturating_add(2),
        array_bytes: std::mem::size_of::<ObjectId>().saturating_mul(clamped),
        string_bytes: clamped.saturating_mul(kilox_host::vfs::MAX_VFS_SEGMENT_BYTES * 2),
    }
}

pub(super) fn string_allocation_need() -> AllocationNeed {
    AllocationNeed::String(MAX_VFS_URL_BYTES * 2)
}

fn local_string_read(
    machine: &IntMachine,
    stack: &kilox_vm::execution::ThreadStack,
    frame: &IntFrame,
    slot: usize,
) -> Option<String> {
    let val = native_api::frame_local(stack, frame, slot)?;
    let text = native_api::string_units(machine, val).ok()?;
    Some(String::from_utf16_lossy(text))
}
