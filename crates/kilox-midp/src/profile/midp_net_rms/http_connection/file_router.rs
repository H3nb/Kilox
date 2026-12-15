// SPDX-License-Identifier: GPL-3.0-only
//! Route Connector.open calls into the installed classlib adapter (`file:` / `socket:`)
//! and enqueue `KiloxHttpOutputStream` methods when HTTP output streams are referenced.

use super as http_connection;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    enqueue_bundle_method, error, parameter_local_slots, BundleMethodQueue, IntMachine,
    MachineOutcome, MidpCall, Op, PrepareError, PrepareErrorKind, Step, MAX_FRAMES,
};
use crate::profile::ExecutionError;

pub(crate) const KILOX_CONNECTOR_NAME: &[u8] = b"javax/microedition/io/KiloxConnector";
pub(crate) const KILOX_HTTP_OUTPUT_STREAM_NAME: &[u8] =
    b"javax/microedition/io/KiloxHttpOutputStream";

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
    if matches!(
        call,
        http_connection::Call::ConnectorOpenOutputStream
            | http_connection::Call::ConnectorOpenDataOutputStream
    ) {
        enqueue_http_output_stream_methods(queue, pc)?;
    }
    MidpCall::HttpCall(call).op(queue.environment, pc)
}

/// Ensures virtual `OutputStream` overrides on `KiloxHttpOutputStream` are compiled
/// whenever guest bytecode opens an HTTP output stream.
pub(crate) fn enqueue_http_output_stream_methods(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(), PrepareError> {
    let Some(stream_class) = queue.environment.id_for_name(KILOX_HTTP_OUTPUT_STREAM_NAME) else {
        return Ok(());
    };
    const METHODS: [(&[u8], &[u8]); 4] = [
        (b"write", b"(I)V"),
        (b"write", b"([BII)V"),
        (b"flush", b"()V"),
        (b"close", b"()V"),
    ];
    for &(name, descriptor) in &METHODS {
        if let Some(member) = queue.environment.class(stream_class).and_then(|class| {
            class
                .methods
                .iter()
                .position(|m| m.name == name && m.descriptor == descriptor)
        }) {
            let _ = enqueue_bundle_method(stream_class, member, queue, pc)?;
        }
    }
    Ok(())
}

/// Dispatches `file:` and `socket:` URLs from `Connector.open*` into `KiloxConnector`
/// without adding extra frames or steps to HTTP calls.
pub(crate) fn try_dispatch_classlib_connector(
    machine: &mut IntMachine,
    call: http_connection::Call,
    current: usize,
    pc: usize,
    url: &str,
) -> Option<Step> {
    let is_file = url
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("file:"));
    let is_socket = url
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("socket:"));
    let is_ssl = url.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("ssl:"));
    let is_https = url
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("https:"));
    if !is_file && !is_socket && !is_ssl && !is_https {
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
    let arg_slots = parameter_local_slots(&machine.program.methods[target].parameters, false);
    if let Err(reason) = machine.push_zero_copy_frame(current, target, arg_slots, None, Some(pc)) {
        machine.outcome = MachineOutcome::Failed(reason);
        return Some(Step::Failed(reason));
    }
    Some(Step::Advanced {
        next_pc: machine.pc(),
    })
}
