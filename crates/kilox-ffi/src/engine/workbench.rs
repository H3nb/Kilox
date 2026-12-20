// SPDX-License-Identifier: MPL-2.0
//! Rust-only workbench support. No mutable runtime escape or foreign exports.
use super::KiloxEngine;
use kilox::execution::{InspectError, PrimitiveValue, TraceEvent, TraceMask, WatchAddress};
use kilox::session::MidletRuntime;

impl KiloxEngine {
    /// Read-only diagnostic source for telemetry, console streams, scans and
    /// heap inspection. Drop the borrow before advancing or editing the VM.
    pub fn inspection(&self) -> &MidletRuntime {
        &self.runtime
    }

    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        self.runtime.set_trace_mask(mask, capacity);
    }

    pub fn drain_trace_events(&mut self) -> Vec<TraceEvent> {
        self.runtime.drain_trace_events()
    }

    /// Bind watches and cached object identities to this engine and epoch.
    pub fn watch_epoch(&self) -> u64 {
        self.watch_epoch
    }

    /// Returns false if the watch predates a successful restore. The VM
    /// validates the address and primitive type before every write.
    pub fn edit_watch(
        &mut self,
        epoch: u64,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<bool, InspectError> {
        if epoch != self.watch_epoch {
            return Ok(false);
        }
        self.runtime.write_primitive(address, value)?;
        Ok(true)
    }
}
