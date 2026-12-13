// SPDX-License-Identifier: GPL-3.0-only
//! Canvas, pointer, and listener callback preparation helpers.

use super::super::{command, form_binding};
use super::{
    CALLBACKS, KEY_REPEATED_EVENT, POINTER_CALLBACKS, POINTER_PRESSED, POINTER_RELEASED,
    REPEAT_CALLBACK,
};
use crate::classfile::{ClassFile, Constant};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    enqueue_bundle_method, error, select_class_implementation, BundleMethodQueue, ClassId,
    MethodProgram, PrepareError, PrepareErrorKind,
};

pub(crate) fn references_call_serially(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = constant
            else {
                return false;
            };
            class.utf8_bytes(*name_index) == Some(b"callSerially")
                && class.utf8_bytes(*descriptor_index) == Some(b"(Ljava/lang/Runnable;)V")
        })
    })
}

pub(super) fn is_pointer(kind: u8) -> bool {
    matches!(kind, POINTER_PRESSED..=POINTER_RELEASED)
}

pub(super) fn callback_signature(kind: u8) -> Option<(&'static [u8], &'static [u8])> {
    if is_pointer(kind) {
        POINTER_CALLBACKS
            .get(usize::from(kind - POINTER_PRESSED))
            .copied()
    } else if kind == KEY_REPEATED_EVENT {
        Some(REPEAT_CALLBACK)
    } else {
        CALLBACKS.get(usize::from(kind)).copied()
    }
}

pub(crate) fn is_canvas_callback(signature: (&[u8], &[u8])) -> bool {
    CALLBACKS.contains(&signature) || POINTER_CALLBACKS.contains(&signature)
}

pub(crate) fn prepare_pointer_callbacks(
    queue: &mut BundleMethodQueue<'_, '_>,
    canvases: &[ClassId],
) -> Result<(), PrepareError> {
    for &canvas in canvases {
        for &(name, descriptor) in POINTER_CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, canvas, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            if owner != queue.environment.midp_id(MidpClass::Canvas) {
                enqueue_bundle_method(owner, index, queue, 0)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn is_listener_callback(method: &MethodProgram) -> bool {
    let signature = (method.name.as_slice(), method.descriptor.as_slice());
    signature == command::ACTION || signature == form_binding::ITEM_STATE_CHANGED
}

pub(crate) fn prepare_listeners(
    queue: &mut BundleMethodQueue<'_, '_>,
    listener: ClassId,
    (name, descriptor): (&[u8], &[u8]),
) -> Result<(), PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_ABSTRACT: u16 = 0x0400;
    if queue.environment.class(listener).is_none() {
        return Ok(());
    }
    for class_index in 0..queue.environment.users.len() {
        let class = &queue.environment.users[class_index];
        if class.is_abstract
            || class.is_interface
            || !queue.environment.is_assignable(class.id, listener)
        {
            continue;
        }
        let (owner, index) =
            select_class_implementation(queue.environment, class.id, name, descriptor)
                .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        let declaration = queue
            .environment
            .class(owner)
            .and_then(|class| class.methods.get(index))
            .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        if declaration.access_flags & (ACC_ABSTRACT | ACC_PUBLIC) != ACC_PUBLIC {
            return Err(error(0, PrepareErrorKind::InvalidMethodReference));
        }
        enqueue_bundle_method(owner, index, queue, 0)?;
    }
    Ok(())
}
