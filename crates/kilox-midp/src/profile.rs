// SPDX-License-Identifier: GPL-3.0-only
//! Native bindings and runtime services supplied by Kilox's MIDP profile.

mod natives;

pub(crate) fn factory() -> kilox_vm::execution::ProfileFactory {
    kilox_vm::execution::bundle_profile_factory().with_native_bindings(natives::BINDINGS)
}
