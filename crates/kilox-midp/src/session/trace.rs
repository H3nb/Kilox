// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in VM diagnostic tracer controls forwarded through `HeadlessSession` and
//! `MidletRuntime`.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_vm::execution::{TraceEvent, TraceMask};

use super::{HeadlessSession, MidletRuntime};

impl HeadlessSession {
    /// Configures the opt-in VM diagnostic tracer. Pass `TraceMask::EMPTY` or
    /// `capacity == 0` to disable tracing with zero runtime overhead.
    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        self.scheduler.set_trace_mask(mask, capacity);
    }

    /// Returns the currently active diagnostic trace mask.
    pub fn trace_mask(&self) -> TraceMask {
        self.scheduler.trace_mask()
    }

    /// Drains all buffered diagnostic trace events in FIFO order.
    pub fn drain_trace_events(&mut self) -> Vec<TraceEvent> {
        self.scheduler.drain_trace_events()
    }

    /// Returns how many oldest trace events were evicted due to ring-buffer capacity.
    pub fn trace_dropped_count(&self) -> u64 {
        self.scheduler.trace_dropped_count()
    }
}

impl MidletRuntime {
    /// Configures the opt-in VM diagnostic tracer. Pass `TraceMask::EMPTY` or
    /// `capacity == 0` to disable tracing with zero runtime overhead.
    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        self.session.set_trace_mask(mask, capacity);
    }

    /// Returns the currently active diagnostic trace mask.
    pub fn trace_mask(&self) -> TraceMask {
        self.session.trace_mask()
    }

    /// Drains all buffered diagnostic trace events in FIFO order.
    pub fn drain_trace_events(&mut self) -> Vec<TraceEvent> {
        self.session.drain_trace_events()
    }

    /// Returns how many oldest trace events were evicted due to ring-buffer capacity.
    pub fn trace_dropped_count(&self) -> u64 {
        self.session.trace_dropped_count()
    }
}
