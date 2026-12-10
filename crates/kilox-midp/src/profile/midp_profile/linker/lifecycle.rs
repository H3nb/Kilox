// SPDX-License-Identifier: GPL-3.0-only

use crate::profile::vm::{ClassFile, Constant, MidletNotification};

pub(super) fn resolve_notification(name: &[u8], descriptor: &[u8]) -> Option<MidletNotification> {
    if descriptor != b"()V" {
        return None;
    }
    match name {
        b"notifyPaused" => Some(MidletNotification::Paused),
        b"notifyDestroyed" => Some(MidletNotification::Destroyed),
        b"resumeRequest" => Some(MidletNotification::ResumeRequested),
        _ => None,
    }
}

pub(super) fn is_midlet_app_property(name: &[u8], descriptor: &[u8]) -> bool {
    name == b"getAppProperty" && descriptor == b"(Ljava/lang/String;)Ljava/lang/String;"
}

pub(super) fn is_midlet_platform_request(name: &[u8], descriptor: &[u8]) -> bool {
    name == b"platformRequest" && descriptor == b"(Ljava/lang/String;)Z"
}

pub(crate) fn references_midlet_platform_request(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = constant
            else {
                return false;
            };
            class.utf8_bytes(*name_index) == Some(b"platformRequest")
                && class.utf8_bytes(*descriptor_index) == Some(b"(Ljava/lang/String;)Z")
        })
    })
}
