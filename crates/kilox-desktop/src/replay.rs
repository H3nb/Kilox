// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic TAS-style input recording and frame-locked replay (`.krec.json`).
//!
//! Captures logical-frame key presses/releases, softkey activations, and canvas
//! pointer events into a compact JSON script that can be replayed deterministically
//! inside the interactive GUI, CLI `--smoke-ticks`, or `kilox-desktop diagnose`.

use std::fs;
use std::path::Path;

use kilox::session::{KeyInput, PointerInput};
use kilox::surface::Point;
use serde::{Deserialize, Serialize};

use crate::keymap::{KEY_SOFT_LEFT, KEY_SOFT_RIGHT};
use crate::session::DesktopSession;

mod initial;
pub use initial::InitialState;
pub const REPLAY_SCHEMA_VERSION: u32 = 2;

/// Portable, deterministic input recording saved as `.krec.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRecording {
    pub schema_version: u32,
    pub initial: Option<InitialState>,
    pub jar_name: Option<String>,
    pub package_digest: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub total_ticks: u32,
    pub expected_final_frame_hash: Option<u64>,
    pub events: Vec<RecordedInputEvent>,
}

/// One logical-tick input event inside an [`InputRecording`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedInputEvent {
    pub tick: u32,
    pub kind: RecordedEventKind,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedText(String);
impl std::fmt::Debug for RecordedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<text>")
    }
}

pub fn commit_editor(
    session: &mut DesktopSession,
    recorder: Option<&mut InputRecorder>,
    id: u64,
    target: &kilox::session::TextInput,
    value: &str,
) -> Result<(), kilox::session::MidletError> {
    use kilox::session::MidletError;
    match session.engine.submit_text_input(id, Some(value)) {
        Ok(true) => {}
        Err(kilox_ffi::FfiError::Midlet(err)) => return Err(err),
        _ => return Err(MidletError::InvalidState),
    }
    if let Some(rec) = recorder {
        rec.record(if target.sensitive() {
            RecordedEventKind::SensitiveTextOmitted
        } else {
            RecordedEventKind::TextInput {
                slot: target.slot,
                text: RecordedText(value.to_owned()),
            }
        });
    }
    Ok(())
}

/// Concrete MIDP input action recorded on a tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecordedEventKind {
    TextInput { slot: usize, text: RecordedText },
    SensitiveTextOmitted,
    KeyPress { code: i32 },
    KeyRelease { code: i32 },
    KeyRepeat { code: i32 },
    Softkey { slot: usize },
    PointerPress { x: i32, y: i32 },
    PointerDrag { x: i32, y: i32 },
    PointerRelease { x: i32, y: i32 },
}

impl InputRecording {
    /// Loads and validates a `.krec.json` input recording from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|err| format!("failed to read replay '{}': {err}", path.display()))?;
        let mut recording: Self = serde_json::from_str(&text)
            .map_err(|err| format!("failed to parse replay '{}': {err}", path.display()))?;
        if recording.schema_version == 1 {
            recording.initial = None;
        } else if recording.schema_version != REPLAY_SCHEMA_VERSION {
            return Err(format!(
                "unsupported replay schema_version {} in '{}' (expected 1 or {REPLAY_SCHEMA_VERSION})",
                recording.schema_version,
                path.display()
            ));
        } else if recording.initial.is_none() {
            return Err("missing initial state in replay v2".to_owned());
        }
        if recording.width == 0 || recording.height == 0 || recording.fps == 0 {
            return Err("invalid replay dimensions or FPS".to_owned());
        }
        if recording
            .events
            .iter()
            .any(|e| matches!(e.kind, RecordedEventKind::SensitiveTextOmitted))
        {
            return Err(
                "cannot replay this recording because sensitive text was omitted".to_owned(),
            );
        }
        // Preserve author event order within each tick while ensuring monotonic tick ordering.
        recording.events.sort_by_key(|event| event.tick);
        Ok(recording)
    }

    /// Serializes this recording to pretty-printed JSON on disk.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|err| {
                format!("failed to create directory '{}': {err}", parent.display())
            })?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| format!("failed to serialize replay JSON: {err}"))?;
        fs::write(path, json)
            .map_err(|err| format!("failed to write replay '{}': {err}", path.display()))
    }
}

/// A recording grows only after each successfully driven tick.
#[derive(Debug)]
pub struct InputRecorder(InputRecording);

impl InputRecorder {
    pub fn new(recording: InputRecording) -> Self {
        Self(recording)
    }
    #[cfg(any(feature = "wgpu", test))]
    pub fn record(&mut self, kind: RecordedEventKind) {
        self.0.events.push(RecordedInputEvent {
            tick: self.0.total_ticks,
            kind,
        });
    }

    #[cfg(any(feature = "wgpu", test))]
    pub fn record_host_key(&mut self, runtime: &kilox::session::MidletRuntime, input: KeyInput) {
        use kilox::execution::midp::*;
        let scheduler = runtime.session().scheduler();
        if scheduler
            .visible_text_box()
            .into_iter()
            .chain(scheduler.visible_text_fields())
            .any(|field| field.constraints & 0x50000 != 0 && field.constraints & 0x20000 == 0)
        {
            self.record(RecordedEventKind::SensitiveTextOmitted);
            return;
        }
        self.record_key(input);
    }

    #[cfg(any(feature = "wgpu", test))]
    fn record_key(&mut self, input: KeyInput) {
        let kind = match input {
            KeyInput::Pressed(code) => RecordedEventKind::KeyPress { code },
            KeyInput::Repeated(code) => RecordedEventKind::KeyRepeat { code },
            KeyInput::Released(code) => RecordedEventKind::KeyRelease { code },
            _ => return,
        };
        self.record(kind);
    }

    #[cfg(any(feature = "wgpu", test))]
    pub fn record_softkey(&mut self, slot: usize) {
        self.record(RecordedEventKind::Softkey { slot });
    }

    #[cfg(any(feature = "wgpu", test))]
    pub fn record_pointer(&mut self, input: PointerInput) {
        let kind = match input {
            PointerInput::Pressed(Point { x, y }) => RecordedEventKind::PointerPress { x, y },
            PointerInput::Dragged(Point { x, y }) => RecordedEventKind::PointerDrag { x, y },
            PointerInput::Released(Point { x, y }) => RecordedEventKind::PointerRelease { x, y },
            _ => return,
        };
        self.record(kind);
    }

    pub fn advance_tick(&mut self) {
        self.0.total_ticks = self.0.total_ticks.saturating_add(1);
    }

    #[cfg(feature = "gui")]
    pub fn current_tick(&self) -> u32 {
        self.0.total_ticks
    }

    #[cfg(feature = "gui")]
    pub fn event_count(&self) -> usize {
        self.0.events.len()
    }

    pub fn finish(mut self, expected_final_frame_hash: Option<u64>) -> InputRecording {
        // A window can close between input delivery and its next simulation tick.
        let completed = self.0.total_ticks;
        self.0.events.retain(|event| event.tick < completed);
        self.0.expected_final_frame_hash = expected_final_frame_hash;
        self.0
    }
}

/// Deterministic tick-by-tick replayer for an [`InputRecording`].
#[derive(Debug, Clone)]
pub struct InputReplayer {
    recording: InputRecording,
    current_tick: u32,
    cursor: usize,
}

impl InputReplayer {
    pub fn new(recording: InputRecording) -> Self {
        Self {
            recording,
            current_tick: 0,
            cursor: 0,
        }
    }

    pub fn recording(&self) -> &InputRecording {
        &self.recording
    }

    /// Dispatches all recorded events scheduled for `tick` in original order.
    pub fn apply_tick(
        &mut self,
        tick: u32,
        session: &mut DesktopSession,
    ) -> Result<usize, kilox::session::MidletError> {
        while self.cursor < self.recording.events.len()
            && self.recording.events[self.cursor].tick < tick
        {
            self.cursor += 1;
        }
        let mut dispatched = 0usize;
        while self.cursor < self.recording.events.len()
            && self.recording.events[self.cursor].tick == tick
        {
            dispatch_event(&self.recording.events[self.cursor].kind, session)?;
            self.cursor += 1;
            dispatched += 1;
        }
        self.current_tick = tick.saturating_add(1);
        Ok(dispatched)
    }

    /// Applies events for the internal `current_tick` and advances by 1 tick.
    #[cfg(feature = "gui")]
    pub fn apply_next_tick(
        &mut self,
        session: &mut DesktopSession,
    ) -> Result<usize, kilox::session::MidletError> {
        let tick = self.current_tick;
        self.apply_tick(tick, session)
    }

    #[cfg(feature = "gui")]
    pub fn is_finished(&self) -> bool {
        self.current_tick >= self.recording.total_ticks
            && self.cursor >= self.recording.events.len()
    }

    #[cfg(feature = "gui")]
    pub fn progress(&self) -> (u32, u32) {
        (self.current_tick, self.recording.total_ticks)
    }
}

fn dispatch_event(
    kind: &RecordedEventKind,
    session: &mut DesktopSession,
) -> Result<(), kilox::session::MidletError> {
    use kilox::session::MidletError;
    match *kind {
        RecordedEventKind::SensitiveTextOmitted => return Err(MidletError::InvalidState),
        RecordedEventKind::TextInput { slot, ref text } => {
            let target = session
                .engine
                .text_input(slot)
                .filter(|t| !t.sensitive())
                .ok_or(MidletError::InvalidState)?;
            let id = session
                .engine
                .open_text_input(&target)
                .ok_or(MidletError::InvalidState)?;
            let result = commit_editor(session, None, id, &target, &text.0);
            if result.is_err() {
                let _ = session.engine.submit_text_input(id, None);
            }
            session.engine.drain_events(&mut Vec::new());
            result?;
        }
        RecordedEventKind::KeyPress { code } => {
            session.enqueue_key(KeyInput::Pressed(code));
        }
        RecordedEventKind::KeyRepeat { code } => session.enqueue_key(KeyInput::Repeated(code)),
        RecordedEventKind::KeyRelease { code } => {
            session.enqueue_key(KeyInput::Released(code));
        }
        RecordedEventKind::Softkey { slot } => {
            let fallback = if slot == 0 {
                KEY_SOFT_LEFT
            } else {
                KEY_SOFT_RIGHT
            };
            if !session.activate_softkey(slot) {
                session.enqueue_key(KeyInput::Pressed(fallback));
            }
        }
        RecordedEventKind::PointerPress { x, y } => {
            session.enqueue_pointer(PointerInput::Pressed(Point { x, y }));
        }
        RecordedEventKind::PointerDrag { x, y } => {
            session.enqueue_pointer(PointerInput::Dragged(Point { x, y }));
        }
        RecordedEventKind::PointerRelease { x, y } => {
            session.enqueue_pointer(PointerInput::Released(Point { x, y }));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod format_tests {
    use super::*;

    #[test]
    fn recording_roundtrips_through_json_and_preserves_tick_order() {
        let mut recorder = InputRecorder::new(super::tests::example());
        recorder.advance_tick();
        recorder.advance_tick();
        recorder.record_key(KeyInput::Pressed(-5));
        recorder.advance_tick();
        recorder.record_pointer(PointerInput::Pressed(Point { x: 10, y: 20 }));
        recorder.record_softkey(0);
        recorder.record_key(KeyInput::Released(-5));
        recorder.advance_tick();
        recorder.record_key(KeyInput::Pressed(49));

        let rec = recorder.finish(Some(0x1234_5678));
        assert_eq!(rec.total_ticks, 4);
        assert_eq!(rec.events.len(), 4);
        assert_eq!(
            rec.events[3].kind,
            RecordedEventKind::KeyRelease { code: -5 }
        );

        let path = std::env::temp_dir().join(format!(
            "kilox-replay-roundtrip-{}.krec.json",
            std::process::id()
        ));
        rec.save(&path).expect("save should succeed");
        let loaded = InputRecording::load(&path).expect("load should succeed");
        let _ = fs::remove_file(&path);

        assert_eq!(loaded, rec);
    }

    #[test]
    fn load_rejects_wrong_schema_version() {
        let path = std::env::temp_dir().join(format!(
            "kilox-replay-bad-schema-{}.krec.json",
            std::process::id()
        ));
        let bad = r#"{"schema_version":99,"jar_name":null,"package_digest":null,"width":240,"height":320,"fps":60,"total_ticks":1,"expected_final_frame_hash":null,"events":[]}"#;
        fs::write(&path, bad).expect("write bad json");
        let err = InputRecording::load(&path).expect_err("wrong schema must fail");
        let _ = fs::remove_file(&path);
        assert!(err.contains("schema_version"));
    }
}
