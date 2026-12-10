// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.0/1.1 standard-library native execution bindings (Strings, Math,
//! boxed integrals, streams, readers/writers, charsets, System, and Thread).

pub mod boxed_integral;
pub mod byte_input;
pub mod byte_io;
pub mod double_text;
pub mod java_thread;
pub mod legacy_charset;
pub mod math;
pub mod package_input;
pub mod reader;
pub mod standard_streams;
pub mod strings;
pub mod system;
pub mod writer;

pub use byte_io::IoCall;
pub use java_thread::{ThreadCall, ThreadConstructor};
pub use math::MathCall;
pub use strings::{StringCall, StringConstructor, StringFault};
pub use system::SystemCall;
