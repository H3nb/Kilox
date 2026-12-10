// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 GCF HTTP networking and RMS RecordStore execution bindings.

#[allow(unused_imports)]
use crate::profile::extensions::*;
pub(super) mod http_connection;
pub(super) mod rms;
pub(super) mod rms_binding;

pub(super) use rms_binding::RmsCall;
