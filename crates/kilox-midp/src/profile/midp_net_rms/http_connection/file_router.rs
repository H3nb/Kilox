// SPDX-License-Identifier: GPL-3.0-only
//! Route Connector.open calls into the installed package adapter.

use super as http_connection;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    enqueue_bundle_method, error, BundleMethodQueue, IntMachine, MachineOutcome, MidpCall, Op,
    PrepareError, PrepareErrorKind, Step, MAX_FRAMES,
};
use crate::profile::{ExecutionError, IntFrame};

pub(crate) const KILOX_CONNECTOR_NAME: &[u8] = b"javax/microedition/io/KiloxConnector";

/// Prepares `KiloxConnector` methods on-demand when the MIDP classlib bundle is
/// loaded while dispatching HTTP through a profile call site.
pub(crate) fn lower_connector_call(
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
    MidpCall::HttpCall(call).op(queue.environment, pc)
}

/// Dispatches `file:` URLs from `Connector.open*` into `KiloxConnector` without
/// adding any extra frames or steps to HTTP calls.
pub(crate) fn try_dispatch_file_connector(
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
