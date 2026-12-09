// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room native hooks for sandboxed JSR-75 `FileConnection` (`VirtualFileSystem`).

use kilox_host::{
    vfs::{wildcard_match, MAX_VFS_DEPTH, MAX_VFS_URL_BYTES},
    VfsAccess, VfsAttributePatch, VfsEntryKind, VfsError, VfsPath, VirtualFileSystem,
};

use super::NativeId;
use crate::class_library::string::JavaString;
use crate::execution::cldc::strings::StringFault;
use crate::execution::midp_net_rms::http_connection;
use crate::execution::midp_ui::LcduiFault;
use crate::execution::vm::{
    enqueue_bundle_method, error, gc::AllocationNeed, heap_object_mut, ArrayKind,
    BundleMethodQueue, ClassId, ExecutionError, IntFrame, IntMachine, MachineOutcome, ObjectBody,
    Op, PrepareError, PrepareErrorKind, SessionServiceHandler, Step, Value, MAX_FRAMES,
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
/// loaded while keeping `Op::HttpCall(call)` as the zero-overhead fast path for HTTP.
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
    Ok(Op::HttpCall(call))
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
) -> Result<Option<Value>, LcduiFault> {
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

fn require_vfs(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<&dyn VirtualFileSystem, LcduiFault> {
    services
        .and_then(SessionServiceHandler::vfs)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))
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
) -> Result<String, LcduiFault> {
    let val = machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    if val == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    }
    let text = machine.string_value(val).map_err(map_string_fault)?;
    Ok(String::from_utf16_lossy(text.as_units()))
}

fn local_string_read(machine: &IntMachine, frame: &IntFrame, slot: usize) -> Option<String> {
    let val = frame.locals.get(slot).copied().flatten()?;
    let text = machine.string_value(val).ok()?;
    Some(String::from_utf16_lossy(text.as_units()))
}

fn local_int(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i32, LcduiFault> {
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

fn local_long(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i64, LcduiFault> {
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
) -> Result<VfsPath, LcduiFault> {
    let raw = local_string(machine, frame_index, slot)?;
    VfsPath::parse_file_url(&raw).map_err(map_vfs_error)
}

fn map_string_fault(fault: StringFault) -> LcduiFault {
    match fault {
        StringFault::Guest(class) => LcduiFault::Guest(class),
        StringFault::Host(err) => LcduiFault::Host(err),
    }
}

fn map_vfs_error(err: VfsError) -> LcduiFault {
    match err {
        VfsError::InvalidUrl | VfsError::InvalidName => {
            LcduiFault::Guest(ClassId::IllegalArgumentException)
        }
        VfsError::PermissionDenied => LcduiFault::Guest(ClassId::SecurityException),
        VfsError::AllocationFailed => LcduiFault::Host(ExecutionError::AllocationFailed),
        _ => LcduiFault::Guest(ClassId::IoException),
    }
}

fn check_mode_permission(access: VfsAccess, mode: i32) -> Result<(), LcduiFault> {
    let needs_read = matches!(mode, MODE_READ | MODE_READ_WRITE);
    let needs_write = matches!(mode, MODE_WRITE | MODE_READ_WRITE);
    if (needs_read && !access.can_read()) || (needs_write && !access.can_write()) {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    Ok(())
}

fn alloc_java_string(machine: &mut IntMachine, text: &str) -> Result<Value, LcduiFault> {
    let java = JavaString::from_modified_utf8(text.as_bytes())
        .map_err(|err| map_string_fault(err.into()))?;
    let id = machine
        .allocate_string(java, false)
        .map_err(map_string_fault)?;
    Ok(Value::Object(id))
}

fn alloc_string_array(machine: &mut IntMachine, items: &[String]) -> Result<Value, LcduiFault> {
    let array_class = machine
        .program
        .class_environment
        .reference_array_of(ClassId::String)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let arr_id = machine.allocate_array(array_class, items.len())?;
    for (idx, item) in items.iter().enumerate() {
        let Value::Object(str_id) = alloc_java_string(machine, item)? else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let Some(record) = heap_object_mut(&mut machine.objects, arr_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let ObjectBody::ReferenceArray(slots) = &mut record.body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if let Some(slot) = slots.get_mut(idx) {
            *slot = str_id;
        }
    }
    Ok(Value::Object(arr_id))
}

fn list_roots(
    machine: &mut IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let items: Vec<String> = match services.and_then(SessionServiceHandler::vfs) {
        Some(vfs) => vfs
            .roots()
            .into_iter()
            .map(|r| format!("{}/", r.name))
            .collect(),
        None => Vec::new(),
    };
    Ok(Some(alloc_string_array(machine, &items)?))
}

fn open_check(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let mode = local_int(machine, frame_index, 1)?;
    let access = vfs.permission(path.root());
    check_mode_permission(access, mode)?;
    let is_dir = match vfs.stat(&path) {
        Ok(Some(meta)) => meta.kind == VfsEntryKind::Directory,
        _ => path.is_root() || path.trailing_slash(),
    };
    let canonical = path.escaped_url(is_dir);
    Ok(Some(alloc_java_string(machine, &canonical)?))
}

fn validate_stream(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let write = local_int(machine, frame_index, 1)? != 0;
    let access = vfs.permission(path.root());
    if (write && !access.can_write()) || (!write && !access.can_read()) {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    let meta = vfs
        .stat(&path)
        .map_err(map_vfs_error)?
        .ok_or(LcduiFault::Guest(ClassId::IoException))?;
    if meta.kind != VfsEntryKind::File {
        return Err(LcduiFault::Guest(ClassId::IoException));
    }
    if (write && !meta.writable) || (!write && !meta.readable) {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    Ok(Some(Value::Long(meta.size as i64)))
}

fn stat_long(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let kind = local_int(machine, frame_index, 1)?;
    let access = vfs.permission(path.root());
    if !access.can_read() {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    if matches!(kind, STAT_TOTAL_SIZE | STAT_AVAIL_SIZE | STAT_USED_SIZE) {
        let val = match vfs.volume_stats(path.root()) {
            Ok(stats) => match kind {
                STAT_TOTAL_SIZE => stats.total_bytes as i64,
                STAT_AVAIL_SIZE => stats.available_bytes as i64,
                STAT_USED_SIZE => stats.used_bytes as i64,
                _ => -1,
            },
            Err(VfsError::PermissionDenied) => {
                return Err(LcduiFault::Guest(ClassId::SecurityException))
            }
            Err(_) => -1,
        };
        return Ok(Some(Value::Long(val)));
    }
    let meta = vfs.stat(&path).map_err(map_vfs_error)?;
    let result = match (kind, meta) {
        (STAT_EXISTS, Some(_)) => 1,
        (STAT_EXISTS, None) => 0,
        (STAT_IS_DIR, Some(m)) => i64::from(m.kind == VfsEntryKind::Directory),
        (STAT_CAN_READ, Some(m)) => i64::from(m.readable && access.can_read()),
        (STAT_CAN_WRITE, Some(m)) => i64::from(m.writable && access.can_write()),
        (STAT_IS_HIDDEN, Some(m)) => i64::from(m.hidden),
        (STAT_SIZE, Some(m)) => m.size as i64,
        (STAT_SIZE, None) => -1,
        (STAT_LAST_MODIFIED, Some(m)) => m.last_modified_millis,
        (STAT_LAST_MODIFIED, None) => 0,
        (_, None) => 0,
        _ => -1,
    };
    Ok(Some(Value::Long(result)))
}

fn directory_size(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let include_subdirs = local_int(machine, frame_index, 1)? != 0;
    if !vfs.permission(path.root()).can_read() {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    let Some(meta) = vfs.stat(&path).map_err(map_vfs_error)? else {
        return Ok(Some(Value::Long(-1)));
    };
    if meta.kind != VfsEntryKind::Directory {
        return Err(LcduiFault::Guest(ClassId::IoException));
    }
    let mut stack = vec![(path, 0usize)];
    let mut total: u64 = 0;
    let mut visited: usize = 0;
    while let Some((dir, depth)) = stack.pop() {
        let entries = vfs.list(&dir).map_err(map_vfs_error)?;
        for entry in entries {
            visited += 1;
            if visited > MAX_DIR_WALK_NODES {
                break;
            }
            let child = dir
                .child(&entry.name, entry.is_dir)
                .map_err(map_vfs_error)?;
            if entry.is_dir {
                if include_subdirs && depth < MAX_VFS_DEPTH {
                    stack.push((child, depth + 1));
                }
            } else if let Ok(Some(child_meta)) = vfs.stat(&child) {
                total = total.saturating_add(child_meta.size);
            }
        }
    }
    Ok(Some(Value::Long(total as i64)))
}

fn list_dir(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let filter = local_string(machine, frame_index, 1)?;
    let include_hidden = local_int(machine, frame_index, 2)? != 0;
    if !vfs.permission(path.root()).can_read() {
        return Err(LcduiFault::Guest(ClassId::SecurityException));
    }
    let entries = vfs.list(&path).map_err(map_vfs_error)?;
    let matched: Vec<String> = entries
        .into_iter()
        .filter(|e| include_hidden || !e.hidden)
        .filter(|e| wildcard_match(&filter, &e.name))
        .map(|e| {
            if e.is_dir {
                format!("{}/", e.name)
            } else {
                e.name
            }
        })
        .collect();
    Ok(Some(alloc_string_array(machine, &matched)?))
}

fn create_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.create_file(&path, now).map_err(map_vfs_error)?;
    Ok(None)
}

fn mkdir(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.mkdir(&path, now).map_err(map_vfs_error)?;
    Ok(None)
}

fn delete_entry(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.delete(&path).map_err(map_vfs_error)?;
    Ok(None)
}

fn rename_entry(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let new_name = local_string(machine, frame_index, 1)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    let meta = vfs
        .stat(&path)
        .map_err(map_vfs_error)?
        .ok_or(LcduiFault::Guest(ClassId::IoException))?;
    let is_dir = meta.kind == VfsEntryKind::Directory;
    let target = path
        .with_renamed_leaf(&new_name, is_dir)
        .map_err(map_vfs_error)?;
    vfs.rename(&path, &target).map_err(map_vfs_error)?;
    let canonical = target.escaped_url(is_dir);
    Ok(Some(alloc_java_string(machine, &canonical)?))
}

fn truncate_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let new_len = local_long(machine, frame_index, 1)?;
    if new_len < 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.truncate(&path, new_len as u64, now)
        .map_err(map_vfs_error)?;
    Ok(None)
}

fn set_attr(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let attr = local_int(machine, frame_index, 1)?;
    let value = local_int(machine, frame_index, 2)? != 0;
    let patch = match attr {
        ATTR_READABLE => VfsAttributePatch {
            readable: Some(value),
            ..Default::default()
        },
        ATTR_WRITABLE => VfsAttributePatch {
            writable: Some(value),
            ..Default::default()
        },
        ATTR_HIDDEN => VfsAttributePatch {
            hidden: Some(value),
            ..Default::default()
        },
        _ => return Err(LcduiFault::Guest(ClassId::IllegalArgumentException)),
    };
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.set_attributes(&path, patch).map_err(map_vfs_error)?;
    Ok(None)
}

fn set_file_connection(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let current = parse_url_arg(machine, frame_index, 0)?;
    let name = local_string(machine, frame_index, 1)?;
    let mode = local_int(machine, frame_index, 2)?;
    let cur_meta = vfs
        .stat(&current)
        .map_err(map_vfs_error)?
        .ok_or(LcduiFault::Guest(ClassId::IoException))?;
    if cur_meta.kind != VfsEntryKind::Directory {
        return Err(LcduiFault::Guest(ClassId::IoException));
    }
    let next = if name == ".." {
        current
            .parent()
            .ok_or(LcduiFault::Guest(ClassId::IoException))?
    } else {
        let candidate = current.child(&name, false).map_err(map_vfs_error)?;
        let Some(meta) = vfs.stat(&candidate).map_err(map_vfs_error)? else {
            return Err(LcduiFault::Guest(ClassId::IoException));
        };
        let is_dir = meta.kind == VfsEntryKind::Directory;
        current.child(&name, is_dir).map_err(map_vfs_error)?
    };
    check_mode_permission(vfs.permission(next.root()), mode)?;
    let is_dir = match vfs.stat(&next) {
        Ok(Some(m)) => m.kind == VfsEntryKind::Directory,
        _ => next.is_root() || next.trailing_slash(),
    };
    let canonical = next.escaped_url(is_dir);
    Ok(Some(alloc_java_string(machine, &canonical)?))
}

fn path_part(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let part = local_int(machine, frame_index, 1)?;
    let is_dir = services
        .and_then(SessionServiceHandler::vfs)
        .and_then(|vfs| vfs.stat(&path).ok().flatten())
        .map_or(path.is_root() || path.trailing_slash(), |m| {
            m.kind == VfsEntryKind::Directory
        });
    let text = match part {
        PART_NAME => path.unescaped_name(is_dir),
        PART_PATH => path.unescaped_path(),
        PART_URL => path.escaped_url(is_dir),
        _ => return Err(LcduiFault::Guest(ClassId::IllegalArgumentException)),
    };
    Ok(Some(alloc_java_string(machine, &text)?))
}

fn read_at(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let vfs = require_vfs(services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let offset = local_long(machine, frame_index, 1)?;
    if offset < 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    let arr_val = machine.frames[frame_index]
        .locals
        .get(3)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 4)?;
    let len = local_int(machine, frame_index, 5)?;
    let arr_len = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .len();
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(LcduiFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let Some(end) = start.checked_add(count).filter(|&e| e <= arr_len) else {
        return Err(LcduiFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let mut temp = vec![0u8; count];
    let n = vfs
        .read_at(&path, offset as u64, &mut temp)
        .map_err(map_vfs_error)?;
    let Some(record) = heap_object_mut(&mut machine.objects, arr_id) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let ObjectBody::ByteArray(dst) = &mut record.body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    for (slot, &byte) in dst[start..start + n].iter_mut().zip(&temp[..n]) {
        *slot = byte as i8;
    }
    let _ = end;
    Ok(Some(Value::Int(n as i32)))
}

fn write_at(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let offset = local_long(machine, frame_index, 1)?;
    if offset < 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    let arr_val = machine.frames[frame_index]
        .locals
        .get(3)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 4)?;
    let len = local_int(machine, frame_index, 5)?;
    let bytes = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(LcduiFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let Some(end) = start.checked_add(count).filter(|&e| e <= bytes.len()) else {
        return Err(LcduiFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let payload: Vec<u8> = bytes[start..end].iter().map(|&b| b as u8).collect();
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    let written = vfs
        .write_at(&path, offset as u64, &payload, now)
        .map_err(map_vfs_error)?;
    Ok(Some(Value::Int(written as i32)))
}

fn sync_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(LcduiFault::Guest(ClassId::ConnectionNotFoundException))?;
    vfs.sync(&path).map_err(map_vfs_error)?;
    Ok(None)
}
