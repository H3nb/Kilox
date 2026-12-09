// SPDX-License-Identifier: GPL-3.0-only
//! Profile (MIDP) calls dispatched through the single neutral
//! `Op::ProfileCall` opcode.
//!
//! The typed payloads keep their existing signature and allocation-budget
//! helpers, so verifier (`verify/`) and pre-flight GC (`gc/budget.rs`)
//! behaviour is unchanged: they match on the `ProfileCall` variant and
//! delegate to the same payload metadata as before. Interpreter dispatch
//! remains in `interpreter/`; `hot_loop.rs`/`hot_ops.rs` never execute
//! profile calls. A future profile trait (L3.4) can replace this typed
//! payload with a numeric profile-call id without changing `Op`.
//!
//! The `Midlet*` payloads retain their symbolic `owner: ClassId`: those
//! ops are self-contained after invoke rewriting (no callee/call-site id
//! survives), and the verifier/runtime receiver checks use exactly that
//! owner. Moving the owner to a call-site table is left to L3.4, where
//! call context is available at dispatch.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ProfileCall {
    CommandInit(CommandConstructor),
    CommandCall(CommandCall),
    HttpCall(http_connection::Call),
    RmsCall(RmsCall),
    Media(media::Call),
    GameCanvasInit,
    GameCanvas(GameCanvasCall),
    Form(form_binding::Call),
    Lcdui(LcduiCall),
    MidletNotify(MidletNotification, ClassId),
    MidletAppProperty(ClassId),
    MidletPlatformRequest(ClassId),
}

/// Stable name for the typed profile-call payload carried by `Op::ProfileCall`.
pub(in crate::execution) type ProfileCallId = ProfileCall;
