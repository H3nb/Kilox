// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::vm::MidpClass;
use kilox_host::vfs::{wildcard_match, MAX_VFS_DEPTH};
use kilox_host::{VfsAttributePatch, VfsEntryKind, VfsError};

use crate::class_library::string::JavaString;
use crate::execution::vm::NativeFault;
use crate::execution::vm::{
    heap_object_mut, ClassId, ExecutionError, IntMachine, ObjectBody, SessionServiceHandler, Value,
};

use super::{
    check_mode_permission, local_int, local_long, local_string, map_string_fault, map_vfs_error,
    now_millis, parse_url_arg, require_vfs, ATTR_HIDDEN, ATTR_READABLE, ATTR_WRITABLE,
    MAX_DIR_WALK_NODES, PART_NAME, PART_PATH, PART_URL, STAT_AVAIL_SIZE, STAT_CAN_READ,
    STAT_CAN_WRITE, STAT_EXISTS, STAT_IS_DIR, STAT_IS_HIDDEN, STAT_LAST_MODIFIED, STAT_SIZE,
    STAT_TOTAL_SIZE, STAT_USED_SIZE,
};

pub(super) fn list_roots(
    machine: &mut IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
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

pub(super) fn open_check(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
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

pub(super) fn validate_stream(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let write = local_int(machine, frame_index, 1)? != 0;
    let access = vfs.permission(path.root());
    if (write && !access.can_write()) || (!write && !access.can_read()) {
        return Err(NativeFault::Guest(ClassId::SecurityException));
    }
    let meta = vfs
        .stat(&path)
        .map_err(map_vfs_error)?
        .ok_or(NativeFault::Guest(ClassId::IoException))?;
    if meta.kind != VfsEntryKind::File {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    if (write && !meta.writable) || (!write && !meta.readable) {
        return Err(NativeFault::Guest(ClassId::SecurityException));
    }
    Ok(Some(Value::Long(meta.size as i64)))
}

pub(super) fn stat_long(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let kind = local_int(machine, frame_index, 1)?;
    let access = vfs.permission(path.root());
    if !access.can_read() {
        return Err(NativeFault::Guest(ClassId::SecurityException));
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
                return Err(NativeFault::Guest(ClassId::SecurityException))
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

pub(super) fn directory_size(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let include_subdirs = local_int(machine, frame_index, 1)? != 0;
    if !vfs.permission(path.root()).can_read() {
        return Err(NativeFault::Guest(ClassId::SecurityException));
    }
    let Some(meta) = vfs.stat(&path).map_err(map_vfs_error)? else {
        return Ok(Some(Value::Long(-1)));
    };
    if meta.kind != VfsEntryKind::Directory {
        return Err(NativeFault::Guest(ClassId::IoException));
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

pub(super) fn list_dir(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let filter = local_string(machine, frame_index, 1)?;
    let include_hidden = local_int(machine, frame_index, 2)? != 0;
    if !vfs.permission(path.root()).can_read() {
        return Err(NativeFault::Guest(ClassId::SecurityException));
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

pub(super) fn create_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.create_file(&path, now).map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn mkdir(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.mkdir(&path, now).map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn delete_entry(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.delete(&path).map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn rename_entry(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let new_name = local_string(machine, frame_index, 1)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    let meta = vfs
        .stat(&path)
        .map_err(map_vfs_error)?
        .ok_or(NativeFault::Guest(ClassId::IoException))?;
    let is_dir = meta.kind == VfsEntryKind::Directory;
    let target = path
        .with_renamed_leaf(&new_name, is_dir)
        .map_err(map_vfs_error)?;
    vfs.rename(&path, &target).map_err(map_vfs_error)?;
    let canonical = target.escaped_url(is_dir);
    Ok(Some(alloc_java_string(machine, &canonical)?))
}

pub(super) fn truncate_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let new_len = local_long(machine, frame_index, 1)?;
    if new_len < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.truncate(&path, new_len as u64, now)
        .map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn set_attr(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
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
        _ => return Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
    };
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.set_attributes(&path, patch).map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn set_file_connection(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let current = parse_url_arg(machine, frame_index, 0)?;
    let name = local_string(machine, frame_index, 1)?;
    let mode = local_int(machine, frame_index, 2)?;
    let cur_meta = vfs
        .stat(&current)
        .map_err(map_vfs_error)?
        .ok_or(NativeFault::Guest(ClassId::IoException))?;
    if cur_meta.kind != VfsEntryKind::Directory {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let next = if name == ".." {
        current
            .parent()
            .ok_or(NativeFault::Guest(ClassId::IoException))?
    } else {
        let candidate = current.child(&name, false).map_err(map_vfs_error)?;
        let Some(meta) = vfs.stat(&candidate).map_err(map_vfs_error)? else {
            return Err(NativeFault::Guest(ClassId::IoException));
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

pub(super) fn path_part(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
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
        _ => return Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
    };
    Ok(Some(alloc_java_string(machine, &text)?))
}

pub(super) fn read_at(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let vfs = require_vfs(machine, services)?;
    let path = parse_url_arg(machine, frame_index, 0)?;
    let offset = local_long(machine, frame_index, 1)?;
    if offset < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let arr_val = machine.frames[frame_index]
        .locals
        .get(3)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 4)?;
    let len = local_int(machine, frame_index, 5)?;
    let arr_len = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .len();
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let Some(end) = start.checked_add(count).filter(|&e| e <= arr_len) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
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

pub(super) fn write_at(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let offset = local_long(machine, frame_index, 1)?;
    if offset < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let arr_val = machine.frames[frame_index]
        .locals
        .get(3)
        .copied()
        .flatten()
        .unwrap_or(Value::Null);
    let Value::Object(arr_id) = arr_val else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let off = local_int(machine, frame_index, 4)?;
    let len = local_int(machine, frame_index, 5)?;
    let bytes = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let (Ok(start), Ok(count)) = (usize::try_from(off), usize::try_from(len)) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let Some(end) = start.checked_add(count).filter(|&e| e <= bytes.len()) else {
        return Err(NativeFault::Guest(ClassId::IndexOutOfBoundsException));
    };
    let payload: Vec<u8> = bytes[start..end].iter().map(|&b| b as u8).collect();
    let now = now_millis(services.as_deref());
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    let written = vfs
        .write_at(&path, offset as u64, &payload, now)
        .map_err(map_vfs_error)?;
    Ok(Some(Value::Int(written as i32)))
}

pub(super) fn sync_file(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let path = parse_url_arg(machine, frame_index, 0)?;
    let vfs = services
        .and_then(SessionServiceHandler::vfs_mut)
        .ok_or(NativeFault::Guest(
            machine.midp_id(MidpClass::ConnectionNotFoundException),
        ))?;
    vfs.sync(&path).map_err(map_vfs_error)?;
    Ok(None)
}

pub(super) fn alloc_java_string(
    machine: &mut IntMachine,
    text: &str,
) -> Result<Value, NativeFault> {
    let java = JavaString::from_modified_utf8(text.as_bytes())
        .map_err(|err| map_string_fault(err.into()))?;
    let id = machine
        .allocate_string(java, false)
        .map_err(map_string_fault)?;
    Ok(Value::Object(id))
}

pub(super) fn alloc_string_array(
    machine: &mut IntMachine,
    items: &[String],
) -> Result<Value, NativeFault> {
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
