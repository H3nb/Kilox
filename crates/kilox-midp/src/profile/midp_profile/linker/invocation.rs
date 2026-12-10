// SPDX-License-Identifier: GPL-3.0-only

use super::lifecycle::{is_midlet_app_property, is_midlet_platform_request, resolve_notification};
use super::*;
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) fn lower_library_call(
    (owner, name, descriptor): (&[u8], &[u8], &[u8]),
    is_static: bool,
    allow_session_services: bool,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<Option<Op>, PrepareError> {
    if is_static {
        if let Some(call) = http_connection::open_call(owner, name, descriptor) {
            return http_connection::lower_connector_call(
                queue,
                owner,
                name,
                descriptor,
                call,
                allow_session_services,
                pc,
            )
            .map(Some);
        }
    }
    if let Some(call) = RmsCall::resolve(owner, name, descriptor, is_static) {
        if call == RmsCall::EnumerateRecords {
            return rms_binding::enqueue_enumeration_factory(queue, pc)
                .map(|id| Some(Op::Call(id)));
        }
        if matches!(
            call,
            RmsCall::AddRecord | RmsCall::SetRecord | RmsCall::DeleteRecord
        ) {
            rms_binding::enqueue_event_dispatch(queue, pc)?;
        }
        return MidpCall::RmsCall(call).op(queue.environment, pc).map(Some);
    }
    if is_static && image_stream::resolves(owner, name, descriptor) {
        return image_stream::enqueue(queue, pc).map(|id| Some(Op::Call(id)));
    }
    LcduiCall::resolve(owner, name, descriptor, is_static)
        .map(|call| MidpCall::Lcdui(call).op(queue.environment, pc))
        .transpose()
}

pub(super) fn lower_application_call(
    env: &mut ClassEnvironment,
    declaring: ClassId,
    receiver: ClassId,
    (name, descriptor): (&[u8], &[u8]),
    stage: ApplicationCallStage,
    pc: usize,
) -> Result<Option<Op>, PrepareError> {
    if declaring != env.midp_id(MidpClass::Midlet) {
        return Ok(None);
    }
    if !matches!(stage, ApplicationCallStage::SpecialTarget) {
        if is_midlet_app_property(name, descriptor) {
            return MidpCall::MidletAppProperty(receiver).op(env, pc).map(Some);
        }
        if is_midlet_platform_request(name, descriptor) {
            return MidpCall::MidletPlatformRequest(receiver)
                .op(env, pc)
                .map(Some);
        }
    }
    if !matches!(stage, ApplicationCallStage::SpecialResolve) {
        return resolve_notification(name, descriptor)
            .map(|notification| MidpCall::MidletNotify(notification, receiver).op(env, pc))
            .transpose();
    }
    Ok(None)
}

pub(super) fn lower_profile_constructor(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    methods: &mut Vec<Option<MethodProgram>>,
    env: &mut ClassEnvironment,
    pc: usize,
) -> Result<Option<Op>, PrepareError> {
    if owner == env.midp_id(MidpClass::Command) && name == b"<init>" {
        return command::constructor_target(owner, descriptor, methods, env, pc)
            .map(|id| Some(Op::Call(id)));
    }
    Ok(None)
}
