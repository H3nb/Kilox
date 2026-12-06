// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.0/1.1 standard-library native execution bindings (Strings, Math,
//! boxed integrals, streams, readers/writers, charsets, System, and Thread).

pub(super) mod boxed_integral;
pub(super) mod byte_input;
pub(super) mod byte_io;
pub(super) mod double_text;
pub(super) mod java_thread;
pub(super) mod legacy_charset;
pub(super) mod math;
pub(super) mod package_input;
pub(super) mod reader;
pub(super) mod standard_streams;
pub(super) mod strings;
pub(super) mod system;
pub(super) mod writer;

pub(super) use byte_io::IoCall;
pub(super) use java_thread::{ThreadCall, ThreadConstructor};
pub(super) use math::MathCall;
pub(super) use strings::{StringCall, StringConstructor, StringFault};
pub(super) use system::SystemCall;
