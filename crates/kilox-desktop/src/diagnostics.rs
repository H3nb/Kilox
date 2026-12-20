// SPDX-License-Identifier: GPL-3.0-only
//! Live console ring buffer, incremental guest stdout/stderr draining, and
//! structured VM/RMS telemetry snapshots for CLI and GUI frontends.

use kilox::execution::midp::*;
use std::collections::VecDeque;
use std::fmt;

use kilox::execution::{SchedulerTerminalOutcome, SchedulerThreadState, TraceCategory, TraceEvent};
use kilox::session::{MidletRuntime, MidletState};
use serde::{Deserialize, Serialize};

const DEFAULT_MAX_ENTRIES: usize = 4_096;
const MAX_STACK_FRAMES: usize = 12;

/// Origin channel for a console log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsoleChannel {
    Stdout,
    Stderr,
    Vm,
    Audio,
    Rms,
    Host,
}

impl ConsoleChannel {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Stdout => "OUT",
            Self::Stderr => "ERR",
            Self::Vm => "VM",
            Self::Audio => "AUD",
            Self::Rms => "RMS",
            Self::Host => "HOST",
        }
    }
}

impl fmt::Display for ConsoleChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

/// One timestamped line recorded in the desktop diagnostics console.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleEntry {
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub channel: ConsoleChannel,
    pub message: String,
}

/// Structured thread snapshot suitable for both text logs and GUI inspectors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSnapshot {
    pub id: u64,
    pub state: String,
    pub is_selected: bool,
    pub uncaught_exception: Option<String>,
    pub stack_frames: Vec<String>,
}

/// Structured RMS store summary for debugging persistence state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RmsStoreSnapshot {
    pub name: String,
    pub record_count: usize,
    pub size_bytes: usize,
    pub version: u32,
}

/// Point-in-time snapshot of observable VM, scheduler, UI, and RMS state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub virtual_time_ms: u64,
    pub state: String,
    pub display_class: Option<String>,
    pub display_monitor_owner: Option<u64>,
    pub is_painting: bool,
    pub visible_commands: Vec<String>,
    pub object_count: usize,
    pub executed_steps: u64,
    pub gc_collections: u64,
    pub gc_reclaimed_objects: u64,
    pub thread_count: usize,
    pub threads: Vec<ThreadSnapshot>,
    pub rms_available_bytes: usize,
    pub rms_stores: Vec<RmsStoreSnapshot>,
}

/// Bounded in-memory console log + incremental guest stream cursor tracker.
pub struct DiagnosticsHub {
    entries: VecDeque<ConsoleEntry>,
    max_entries: usize,
    next_sequence: u64,
    stdout_cursor: usize,
    stderr_cursor: usize,
    pending_stdout: Vec<u8>,
    pending_stderr: Vec<u8>,
    echo_to_terminal: bool,
}

impl Default for DiagnosticsHub {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES, false)
    }
}

impl DiagnosticsHub {
    pub fn new(max_entries: usize, echo_to_terminal: bool) -> Self {
        Self {
            entries: VecDeque::with_capacity(max_entries.min(256)),
            max_entries: max_entries.max(1),
            next_sequence: 1,
            stdout_cursor: 0,
            stderr_cursor: 0,
            pending_stdout: Vec::new(),
            pending_stderr: Vec::new(),
            echo_to_terminal,
        }
    }

    pub fn set_echo_to_terminal(&mut self, enabled: bool) {
        self.echo_to_terminal = enabled;
    }

    /// Resets stream cursors after a snapshot restore or runtime reload.
    #[cfg(feature = "gui")]
    pub fn reset_stream_cursors(&mut self, runtime: &MidletRuntime) {
        let scheduler = runtime.session().scheduler();
        self.stdout_cursor = scheduler.standard_output().map_or(0, <[i8]>::len);
        self.stderr_cursor = scheduler.standard_error().map_or(0, <[i8]>::len);
        self.pending_stdout.clear();
        self.pending_stderr.clear();
    }

    /// Records a host, VM, audio, or RMS message.
    pub fn push(&mut self, timestamp_ms: u64, channel: ConsoleChannel, message: impl Into<String>) {
        let message = message.into();
        if self.entries.len() == self.max_entries {
            self.entries.pop_front();
        }
        let entry = ConsoleEntry {
            sequence: self.next_sequence,
            timestamp_ms,
            channel,
            message,
        };
        self.next_sequence = self.next_sequence.saturating_add(1);
        if self.echo_to_terminal {
            let line = format!(
                "[{:>7} ms][{}] {}",
                entry.timestamp_ms, entry.channel, entry.message
            );
            match entry.channel {
                ConsoleChannel::Stderr => eprintln!("{line}"),
                _ => println!("{line}"),
            }
        }
        self.entries.push_back(entry);
    }

    /// Incrementally drains new bytes appended to guest `System.out` and `System.err`.
    pub fn poll_guest_streams(&mut self, runtime: &MidletRuntime) {
        let now_ms = runtime.session().timeline().now_nanos() / 1_000_000;
        let scheduler = runtime.session().scheduler();

        let stdout_delta = extract_delta(scheduler.standard_output(), &mut self.stdout_cursor);
        let stderr_delta = extract_delta(scheduler.standard_error(), &mut self.stderr_cursor);

        if !stdout_delta.is_empty() {
            self.ingest_stream_bytes(now_ms, ConsoleChannel::Stdout, &stdout_delta);
        }
        if !stderr_delta.is_empty() {
            self.ingest_stream_bytes(now_ms, ConsoleChannel::Stderr, &stderr_delta);
        }
    }

    /// Drains opt-in VM diagnostic trace events (if enabled) into the console ring buffer.
    pub fn poll_trace_events(&mut self, engine: &mut kilox_ffi::KiloxEngine) {
        let runtime = engine.inspection();
        if runtime.trace_mask().is_empty() {
            return;
        }
        let now_ms = runtime.session().timeline().now_nanos() / 1_000_000;
        let events = engine.drain_trace_events();
        for event in events {
            self.push_trace_event(now_ms, &event);
        }
    }

    /// Polls both guest stdout/stderr streams and opt-in VM diagnostic trace events.
    pub fn poll_runtime(&mut self, engine: &mut kilox_ffi::KiloxEngine, mirror_trace: bool) {
        self.poll_guest_streams(engine.inspection());
        if mirror_trace {
            self.poll_trace_events(engine);
        }
    }

    fn push_trace_event(&mut self, timestamp_ms: u64, event: &TraceEvent) {
        let channel = match event.category {
            TraceCategory::Media => ConsoleChannel::Audio,
            TraceCategory::Rms => ConsoleChannel::Rms,
            _ => ConsoleChannel::Vm,
        };
        let location = match (&event.method, event.pc) {
            (Some(method), Some(pc)) => format!(" ({method}@{pc})"),
            (Some(method), None) => format!(" ({method})"),
            _ => String::new(),
        };
        self.push(
            timestamp_ms,
            channel,
            format!(
                "[trace:{}] {}{}",
                event.category.label(),
                event.summary,
                location
            ),
        );
    }

    /// Flushes any trailing partial lines that did not end with `\n`.
    pub fn flush_partial_lines(&mut self, timestamp_ms: u64) {
        if !self.pending_stdout.is_empty() {
            let bytes = std::mem::take(&mut self.pending_stdout);
            let text = strip_trailing_cr(&String::from_utf8_lossy(&bytes));
            if !text.is_empty() {
                self.push(timestamp_ms, ConsoleChannel::Stdout, text);
            }
        }
        if !self.pending_stderr.is_empty() {
            let bytes = std::mem::take(&mut self.pending_stderr);
            let text = strip_trailing_cr(&String::from_utf8_lossy(&bytes));
            if !text.is_empty() {
                self.push(timestamp_ms, ConsoleChannel::Stderr, text);
            }
        }
    }

    #[cfg(feature = "gui")]
    pub fn entries(&self) -> &VecDeque<ConsoleEntry> {
        &self.entries
    }

    #[cfg(feature = "gui")]
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns up to the last `max_lines` lines for a specific channel.
    pub fn tail_channel(&self, channel: ConsoleChannel, max_lines: usize) -> Vec<String> {
        if max_lines == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = self
            .entries
            .iter()
            .rev()
            .filter(|entry| entry.channel == channel)
            .take(max_lines)
            .map(|entry| entry.message.clone())
            .collect();
        lines.reverse();
        lines
    }

    fn ingest_stream_bytes(&mut self, timestamp_ms: u64, channel: ConsoleChannel, delta: &[u8]) {
        let pending = match channel {
            ConsoleChannel::Stdout => &mut self.pending_stdout,
            _ => &mut self.pending_stderr,
        };
        pending.extend_from_slice(delta);

        let mut completed = Vec::new();
        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = pending.drain(..=pos).collect();
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            completed.push(String::from_utf8_lossy(&line).into_owned());
        }

        for line in completed {
            self.push(timestamp_ms, channel, line);
        }
    }
}

fn extract_delta(stream: Option<&[i8]>, cursor: &mut usize) -> Vec<u8> {
    let Some(bytes) = stream else {
        return Vec::new();
    };
    if bytes.len() < *cursor {
        *cursor = 0;
    }
    if bytes.len() == *cursor {
        return Vec::new();
    }
    let slice = &bytes[*cursor..];
    *cursor = bytes.len();
    slice.iter().map(|&b| b as u8).collect()
}

fn strip_trailing_cr(s: &str) -> String {
    s.trim_end_matches('\r').to_owned()
}

/// Captures a complete, serializable telemetry snapshot of the current runtime.
pub fn capture_telemetry(runtime: &MidletRuntime) -> TelemetrySnapshot {
    let session = runtime.session();
    let scheduler = session.scheduler();
    let now_ms = session.timeline().now_nanos() / 1_000_000;

    let display = scheduler.current_displayable();
    let display_class = display
        .and_then(|handle| scheduler.object_class_name(handle))
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
    let display_monitor_owner = display.and_then(|handle| scheduler.monitor_owner(handle));
    let selected_thread = scheduler.selected_thread_id();

    let visible_commands = scheduler
        .visible_commands()
        .map(|cmd| String::from_utf16_lossy(cmd.short_label))
        .collect();

    let mut threads = Vec::new();
    for id in scheduler.thread_ids() {
        let Some(state) = scheduler.thread_state(id) else {
            continue;
        };
        if matches!(
            state,
            SchedulerThreadState::Terminated(outcome)
                if !matches!(outcome, SchedulerTerminalOutcome::Uncaught(_))
        ) {
            continue;
        }
        let uncaught_exception = scheduler.thread_uncaught_exception(id).map(|exception| {
            let class = scheduler
                .object_class_name(exception)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .or_else(|| scheduler.exception_class_name(exception).map(str::to_owned))
                .unwrap_or_else(|| "<unknown>".to_owned());
            match scheduler
                .throwable_message_string(exception)
                .as_deref()
                .filter(|msg| !msg.is_empty())
            {
                Some(detail) => format!("{class}: {detail}"),
                None => class,
            }
        });
        let depth = scheduler.thread_frames(id).map_or(0, <[_]>::len);
        let mut stack_frames = Vec::new();
        for index in (depth.saturating_sub(MAX_STACK_FRAMES)..depth).rev() {
            if let (Some(owner), Some((method, desc)), Some(pc)) = (
                scheduler.thread_frame_owner_name(id, index),
                scheduler.thread_frame_method_signature(id, index),
                scheduler.thread_frame_pc(id, index),
            ) {
                stack_frames.push(format!(
                    "{}.{}{} pc={pc}",
                    String::from_utf8_lossy(owner),
                    String::from_utf8_lossy(method),
                    String::from_utf8_lossy(desc),
                ));
            }
        }
        threads.push(ThreadSnapshot {
            id,
            state: format!("{state:?}"),
            is_selected: selected_thread == Some(id),
            uncaught_exception,
            stack_frames,
        });
    }

    let records = session.records();
    let mut rms_stores = Vec::new();
    for name in records.store_names() {
        let record_count = records.record_count(name).unwrap_or(0);
        let size_bytes = records.store_size(name).unwrap_or(0);
        let version = records.store_version(name).unwrap_or(0);
        rms_stores.push(RmsStoreSnapshot {
            name: name.to_owned(),
            record_count,
            size_bytes,
            version,
        });
    }

    TelemetrySnapshot {
        virtual_time_ms: now_ms,
        state: format_midlet_state(runtime.state()),
        display_class,
        display_monitor_owner,
        is_painting: session.is_painting(),
        visible_commands,
        object_count: scheduler.object_count(),
        executed_steps: scheduler.executed_steps(),
        gc_collections: scheduler.gc_collections(),
        gc_reclaimed_objects: scheduler.gc_reclaimed_objects(),
        thread_count: scheduler.thread_count(),
        threads,
        rms_available_bytes: records.size_available(),
        rms_stores,
    }
}

fn format_midlet_state(state: Option<MidletState>) -> String {
    match state {
        None => "Booting".to_owned(),
        Some(other) => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_evicts_oldest_entries_when_full() {
        let mut hub = DiagnosticsHub::new(3, false);
        hub.push(10, ConsoleChannel::Host, "one");
        hub.push(20, ConsoleChannel::Vm, "two");
        hub.push(30, ConsoleChannel::Stdout, "three");
        hub.push(40, ConsoleChannel::Stderr, "four");

        let msgs: Vec<&str> = hub.entries.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(msgs, ["two", "three", "four"]);
        assert_eq!(hub.entries[0].sequence, 2);
        assert_eq!(hub.entries[2].sequence, 4);
    }

    #[test]
    fn stream_ingestion_splits_crlf_and_flushes_partial_lines() {
        let mut hub = DiagnosticsHub::new(16, false);
        hub.ingest_stream_bytes(100, ConsoleChannel::Stdout, b"hello\r\nwor");
        assert_eq!(hub.entries.len(), 1);
        assert_eq!(hub.entries[0].message, "hello");

        hub.ingest_stream_bytes(110, ConsoleChannel::Stdout, b"ld\ntrailing");
        assert_eq!(hub.entries.len(), 2);
        assert_eq!(hub.entries[1].message, "world");

        hub.flush_partial_lines(120);
        assert_eq!(hub.entries.len(), 3);
        assert_eq!(hub.entries[2].message, "trailing");
        assert_eq!(
            hub.tail_channel(ConsoleChannel::Stdout, 2),
            vec!["world".to_owned(), "trailing".to_owned()]
        );
    }

    #[test]
    fn extract_delta_handles_growth_and_reset() {
        let mut cursor = 0;
        let first: Vec<i8> = b"abc".iter().map(|&b| b as i8).collect();
        assert_eq!(extract_delta(Some(&first), &mut cursor), b"abc");
        assert_eq!(cursor, 3);
        assert!(extract_delta(Some(&first), &mut cursor).is_empty());

        let grown: Vec<i8> = b"abcde".iter().map(|&b| b as i8).collect();
        assert_eq!(extract_delta(Some(&grown), &mut cursor), b"de");
        assert_eq!(cursor, 5);

        let shorter: Vec<i8> = b"xy".iter().map(|&b| b as i8).collect();
        assert_eq!(extract_delta(Some(&shorter), &mut cursor), b"xy");
        assert_eq!(cursor, 2);
    }
}
