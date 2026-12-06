// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 GCF HTTP networking and RMS RecordStore execution bindings.

pub(super) mod http_connection;
pub(super) mod rms;
pub(super) mod rms_binding;

pub use rms::{RmsMutation, RmsServiceError};
pub(super) use rms_binding::RmsCall;
