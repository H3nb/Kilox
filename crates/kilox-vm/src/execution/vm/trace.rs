// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in, zero-overhead VM diagnostic tracer for surfacing swallowed exceptions,
//! handset/JSR capability probes (`System.getProperty`, `MIDlet.getAppProperty`,
//! `Class.forName`), and host/API boundary events (LCDUI, MMAPI, RMS, GCF, 3D).
//!
//! When disabled (`IntMachine::trace` is `None`), every instrumentation site
//! reduces to a single `Option::is_some` branch with zero heap allocation or
//! string formatting, and guest execution semantics and snapshot layouts remain
//! completely unchanged.

use std::collections::VecDeque;

use super::{heap_object, ClassId, IntMachine, ObjectBody, ObjectId, SchedulerMachine, Value};

/// Default maximum number of buffered diagnostic trace events before oldest
/// entries are evicted.
pub const DEFAULT_TRACE_CAPACITY: usize = 2048;

const MAX_TRACE_PREVIEW_CHARS: usize = 120;

/// Kind of runtime event emitted by the VM diagnostic tracer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TraceCategory {
    /// A guest or VM exception caught by an exception handler (`try { ... } catch`).
    ExceptionCaught,
    /// A guest or VM exception that unwound all frames without a handler.
    ExceptionUncaught,
    /// A `System.getProperty` or `MIDlet.getAppProperty` lookup.
    Property,
    /// A `Class.forName` lookup.
    Reflection,
    /// A `Display.setCurrent` / `setCurrentItem` transition.
    Lcdui,
    /// A `Manager.createPlayer` attempt.
    Media,
    /// A `RecordStore` open or delete call.
    Rms,
    /// A `Connector.open*` network/GCF attempt.
    Network,
    /// A 3D graphics warning or resource/target failure (M3G, GLES, Mascot Capsule).
    Graphics3d,
}

impl TraceCategory {
    /// Short lowercase identifier suitable for logs, JSON reports, and CLI filters.
    pub fn label(self) -> &'static str {
        match self {
            Self::ExceptionCaught => "exception-caught",
            Self::ExceptionUncaught => "exception-uncaught",
            Self::Property => "property",
            Self::Reflection => "reflection",
            Self::Lcdui => "lcdui",
            Self::Media => "media",
            Self::Rms => "rms",
            Self::Network => "network",
            Self::Graphics3d => "3d",
        }
    }
}

/// Bitmask selecting which [`TraceCategory`] events the VM records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TraceMask(u32);

impl TraceMask {
    /// Tracing disabled (`IntMachine::trace` stays `None`, zero overhead).
    pub const EMPTY: Self = Self(0);
    /// Both caught and uncaught guest/VM exceptions.
    pub const EXCEPTIONS: Self = Self(1 << 0);
    /// `System.getProperty` and `MIDlet.getAppProperty` lookups.
    pub const PROPERTIES: Self = Self(1 << 1);
    /// `Class.forName` capability probes.
    pub const REFLECTION: Self = Self(1 << 2);
    /// `Display.setCurrent` / `setCurrentItem` transitions.
    pub const LCDUI: Self = Self(1 << 3);
    /// `Manager.createPlayer` attempts.
    pub const MEDIA: Self = Self(1 << 4);
    /// `RecordStore` open and delete calls.
    pub const RMS: Self = Self(1 << 5);
    /// `Connector.open*` calls.
    pub const NETWORK: Self = Self(1 << 6);
    /// 3D graphics (M3G / GLES / Mascot Capsule) warnings and failures.
    pub const GRAPHICS_3D: Self = Self(1 << 7);

    /// Shorthand for `PROPERTIES | REFLECTION`.
    pub const PROBES: Self = Self(Self::PROPERTIES.0 | Self::REFLECTION.0);
    /// Shorthand for `LCDUI | MEDIA | RMS | NETWORK | GRAPHICS_3D`.
    pub const API: Self =
        Self(Self::LCDUI.0 | Self::MEDIA.0 | Self::RMS.0 | Self::NETWORK.0 | Self::GRAPHICS_3D.0);
    /// All supported diagnostic trace categories.
    pub const ALL: Self = Self(Self::EXCEPTIONS.0 | Self::PROBES.0 | Self::API.0);

    /// Returns `true` when no trace categories are enabled.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when all bits in `other` are set in `self`.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns the union of two masks.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `self` with all bits from `other` cleared.
    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Returns `true` if `category` is enabled in this mask.
    #[inline]
    pub const fn matches(self, category: TraceCategory) -> bool {
        let bit = match category {
            TraceCategory::ExceptionCaught | TraceCategory::ExceptionUncaught => Self::EXCEPTIONS.0,
            TraceCategory::Property => Self::PROPERTIES.0,
            TraceCategory::Reflection => Self::REFLECTION.0,
            TraceCategory::Lcdui => Self::LCDUI.0,
            TraceCategory::Media => Self::MEDIA.0,
            TraceCategory::Rms => Self::RMS.0,
            TraceCategory::Network => Self::NETWORK.0,
            TraceCategory::Graphics3d => Self::GRAPHICS_3D.0,
        };
        (self.0 & bit) != 0
    }

    /// Parses a comma-separated list of category tokens (e.g. `"exceptions,probes,api"` or `"all"`).
    pub fn parse_spec(spec: &str) -> Result<Self, String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err("empty trace specification".to_owned());
        }
        let mut mask = Self::EMPTY;
        for raw in trimmed.split(',') {
            let token = raw.trim().to_ascii_lowercase();
            if token.is_empty() {
                continue;
            }
            let part = match token.as_str() {
                "none" | "off" => {
                    mask = Self::EMPTY;
                    continue;
                }
                "all" => Self::ALL,
                "exceptions" | "exception" | "exc" => Self::EXCEPTIONS,
                "properties" | "property" | "props" | "prop" => Self::PROPERTIES,
                "reflection" | "reflect" | "class" | "forname" => Self::REFLECTION,
                "probes" | "probe" => Self::PROBES,
                "api" => Self::API,
                "lcdui" | "ui" | "display" => Self::LCDUI,
                "media" | "audio" | "mmapi" => Self::MEDIA,
                "rms" | "records" => Self::RMS,
                "network" | "net" | "http" | "gcf" => Self::NETWORK,
                "3d" | "graphics3d" | "gles" | "m3g" | "mascot" => Self::GRAPHICS_3D,
                other => {
                    return Err(format!(
                        "unknown trace category '{other}' (expected: all, none, exceptions, properties, reflection, probes, api, lcdui, media, rms, net, 3d)"
                    ));
                }
            };
            mask = mask.union(part);
        }
        Ok(mask)
    }
}

/// Single diagnostic event emitted while tracing is enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEvent {
    /// Monotonic 1-based sequence number assigned by the VM tracer.
    pub sequence: u64,
    /// Category of the event.
    pub category: TraceCategory,
    /// Guest method where the event occurred (`owner.name`), if available.
    pub method: Option<String>,
    /// Bytecode PC in `method`, if available.
    pub pc: Option<usize>,
    /// Concise human-readable description of the event.
    pub summary: String,
}

#[derive(Debug)]
pub(in crate::execution) struct DiagnosticTrace {
    pub(in crate::execution) mask: TraceMask,
    capacity: usize,
    next_sequence: u64,
    dropped: u64,
    events: VecDeque<TraceEvent>,
}

impl DiagnosticTrace {
    pub(in crate::execution) fn new(mask: TraceMask, capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            mask,
            capacity: cap,
            next_sequence: 1,
            dropped: 0,
            events: VecDeque::with_capacity(cap.min(256)),
        }
    }

    pub(in crate::execution) fn reconfigure(&mut self, mask: TraceMask, capacity: usize) {
        self.mask = mask;
        self.capacity = capacity.max(1);
        while self.events.len() > self.capacity {
            self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    pub(in crate::execution) fn push(
        &mut self,
        category: TraceCategory,
        method: Option<String>,
        pc: Option<usize>,
        summary: String,
    ) {
        if self.events.len() >= self.capacity {
            self.events.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.events.push_back(TraceEvent {
            sequence,
            category,
            method,
            pc,
            summary,
        });
    }

    pub(in crate::execution) fn drain(&mut self) -> Vec<TraceEvent> {
        self.events.drain(..).collect()
    }

    pub(in crate::execution) fn dropped(&self) -> u64 {
        self.dropped
    }
}

impl IntMachine {
    /// Configures the opt-in VM diagnostic tracer. Passing `TraceMask::EMPTY` or
    /// `capacity == 0` disables tracing and frees the event ring buffer.
    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        if mask.is_empty() || capacity == 0 {
            self.trace = None;
            return;
        }
        if let Some(trace) = self.trace.as_mut() {
            trace.reconfigure(mask, capacity);
        } else {
            self.trace = Some(DiagnosticTrace::new(mask, capacity));
        }
    }

    /// Returns the currently active diagnostic trace mask (`TraceMask::EMPTY` when off).
    pub fn trace_mask(&self) -> TraceMask {
        self.trace
            .as_ref()
            .map_or(TraceMask::EMPTY, |trace| trace.mask)
    }

    /// Drains all buffered diagnostic trace events in FIFO order.
    pub fn drain_trace_events(&mut self) -> Vec<TraceEvent> {
        self.trace
            .as_mut()
            .map_or_else(Vec::new, DiagnosticTrace::drain)
    }

    /// Returns how many oldest trace events were evicted due to ring-buffer capacity.
    pub fn trace_dropped_count(&self) -> u64 {
        self.trace.as_ref().map_or(0, DiagnosticTrace::dropped)
    }

    /// Fast inline check used at VM instrumentation sites.
    #[inline]
    pub(in crate::execution) fn trace_enabled(&self, category: TraceCategory) -> bool {
        self.trace
            .as_ref()
            .is_some_and(|trace| trace.mask.matches(category))
    }

    pub(in crate::execution) fn record_trace(
        &mut self,
        category: TraceCategory,
        pc: Option<usize>,
        summary: String,
    ) {
        let method = self
            .frames
            .last()
            .and_then(|frame| self.format_method_name(frame.method));
        let resolved_pc = pc.or_else(|| self.current_frame_pc());
        if let Some(trace) = self.trace.as_mut() {
            if trace.mask.matches(category) {
                trace.push(category, method, resolved_pc, summary);
            }
        }
    }

    pub(in crate::execution) fn record_trace_at_frame(
        &mut self,
        category: TraceCategory,
        frame_index: usize,
        pc: Option<usize>,
        summary: String,
    ) {
        let method = self
            .frames
            .get(frame_index)
            .and_then(|frame| self.format_method_name(frame.method));
        let resolved_pc = pc.or_else(|| self.trace_frame_pc(frame_index));
        if let Some(trace) = self.trace.as_mut() {
            if trace.mask.matches(category) {
                trace.push(category, method, resolved_pc, summary);
            }
        }
    }

    pub(in crate::execution) fn trace_class_name(&self, class: ClassId) -> String {
        self.program
            .class_environment
            .class(class)
            .map(|info| String::from_utf8_lossy(&info.name).into_owned())
            .unwrap_or_else(|| format!("<class:{class:?}>"))
    }

    pub(in crate::execution) fn trace_object_class_name(&self, id: ObjectId) -> String {
        heap_object(&self.objects, id)
            .map(|obj| self.trace_class_name(obj.class))
            .unwrap_or_else(|| format!("<obj#{}>", id.logical_id()))
    }

    pub(in crate::execution) fn trace_value_string_preview(&self, value: Value) -> Option<String> {
        let Value::Object(id) = value else {
            return None;
        };
        let obj = heap_object(&self.objects, id)?;
        let ObjectBody::String { value, .. } = &obj.body else {
            return None;
        };
        Some(truncate_preview(&String::from_utf16_lossy(
            value.as_units(),
        )))
    }

    pub(in crate::execution) fn format_method_name(&self, method_index: usize) -> Option<String> {
        let method = self.program.methods.get(method_index)?;
        let owner = self.trace_class_name(method.owner);
        let name = String::from_utf8_lossy(&method.name);
        Some(format!("{owner}.{name}"))
    }

    pub(in crate::execution) fn trace_throw(
        &mut self,
        throwable_id: ObjectId,
        thrown_class: ClassId,
        throwing_pc: usize,
        handler: Option<(usize, usize)>,
    ) {
        let category = if handler.is_some() {
            TraceCategory::ExceptionCaught
        } else {
            TraceCategory::ExceptionUncaught
        };
        if !self.trace_enabled(category) {
            return;
        }
        let exc_name = self.trace_class_name(thrown_class);
        let detail = self
            .throwable_message(throwable_id)
            .and_then(|val| self.trace_value_string_preview(val));
        let target = match handler {
            Some((frame_index, handler_index)) => {
                let handler_method = self
                    .frames
                    .get(frame_index)
                    .and_then(|frame| self.format_method_name(frame.method))
                    .unwrap_or_else(|| "<unknown>".to_owned());
                let handler_pc = self
                    .frames
                    .get(frame_index)
                    .and_then(|frame| self.program.methods.get(frame.method))
                    .and_then(|method| method.instructions.get(handler_index))
                    .map_or(handler_index, |inst| inst.pc);
                format!("caught at {handler_method}@{handler_pc}")
            }
            None => "uncaught".to_owned(),
        };
        let summary = match detail {
            Some(msg) => format!("{exc_name}: \"{msg}\" ({target})"),
            None => format!("{exc_name} ({target})"),
        };
        self.record_trace(category, Some(throwing_pc), summary);
    }

    fn current_frame_pc(&self) -> Option<usize> {
        let idx = self.frames.len().checked_sub(1)?;
        self.trace_frame_pc(idx)
    }

    fn trace_frame_pc(&self, frame_index: usize) -> Option<usize> {
        let frame = self.frames.get(frame_index)?;
        let method = self.program.methods.get(frame.method)?;
        method
            .instructions
            .get(frame.position)
            .map(|inst| inst.pc)
            .or(frame.call_site_pc)
    }
}

impl SchedulerMachine {
    /// Configures the opt-in VM diagnostic tracer on the underlying execution engine.
    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        self.engine.set_trace_mask(mask, capacity);
    }

    /// Returns the currently active diagnostic trace mask (`TraceMask::EMPTY` when off).
    pub fn trace_mask(&self) -> TraceMask {
        self.engine.trace_mask()
    }

    /// Drains all buffered diagnostic trace events in FIFO order.
    pub fn drain_trace_events(&mut self) -> Vec<TraceEvent> {
        self.engine.drain_trace_events()
    }

    /// Returns how many oldest trace events were evicted due to ring-buffer capacity.
    pub fn trace_dropped_count(&self) -> u64 {
        self.engine.trace_dropped_count()
    }
}

pub(in crate::execution) fn truncate_preview(text: &str) -> String {
    let mut out = String::new();
    for (count, ch) in text.chars().enumerate() {
        if count >= MAX_TRACE_PREVIEW_CHARS {
            out.push_str("...");
            break;
        }
        if ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_spec_handles_aliases_and_rejects_unknown_tokens() {
        assert_eq!(TraceMask::parse_spec("all"), Ok(TraceMask::ALL));
        assert_eq!(TraceMask::parse_spec("none"), Ok(TraceMask::EMPTY));
        assert_eq!(
            TraceMask::parse_spec("exc,props,reflect"),
            Ok(TraceMask::EXCEPTIONS.union(TraceMask::PROBES))
        );
        assert_eq!(
            TraceMask::parse_spec("api"),
            Ok(TraceMask::LCDUI
                .union(TraceMask::MEDIA)
                .union(TraceMask::RMS)
                .union(TraceMask::NETWORK)
                .union(TraceMask::GRAPHICS_3D))
        );
        assert!(TraceMask::parse_spec("invalid_cat").is_err());
        assert!(TraceMask::parse_spec("").is_err());
    }

    #[test]
    fn ring_buffer_evicts_oldest_and_counts_drops() {
        let mut trace = DiagnosticTrace::new(TraceMask::EXCEPTIONS, 2);
        trace.push(TraceCategory::ExceptionCaught, None, Some(1), "a".into());
        trace.push(TraceCategory::ExceptionCaught, None, Some(2), "b".into());
        trace.push(TraceCategory::ExceptionCaught, None, Some(3), "c".into());
        assert_eq!(trace.dropped(), 1);
        let events = trace.drain();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].sequence, 2);
        assert_eq!(events[0].summary, "b");
        assert_eq!(events[1].sequence, 3);
        assert_eq!(events[1].summary, "c");
    }
}
