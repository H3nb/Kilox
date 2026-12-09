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

pub const REPLAY_SCHEMA_VERSION: u32 = 1;

/// Portable, deterministic input recording saved as `.krec.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRecording {
    pub schema_version: u32,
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

/// Concrete MIDP input action recorded on a tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecordedEventKind {
    KeyPress { code: i32 },
    KeyRelease { code: i32 },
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
        if recording.schema_version != REPLAY_SCHEMA_VERSION {
            return Err(format!(
                "unsupported replay schema_version {} in '{}' (expected {REPLAY_SCHEMA_VERSION})",
                recording.schema_version,
                path.display()
            ));
        }
        // Preserve author event order within each tick while ensuring monotonic tick ordering.
        recording.events.sort_by_key(|event| event.tick);
        Ok(recording)
    }

    /// Serializes this recording to pretty-printed JSON on disk.
    #[cfg(any(feature = "wgpu", test))]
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

/// Live frame-indexed input recorder used in interactive GUI and CLI windows.
#[cfg(any(feature = "wgpu", test))]
#[derive(Debug, Clone)]
pub struct InputRecorder {
    jar_name: Option<String>,
    package_digest: Option<String>,
    width: u32,
    height: u32,
    fps: u32,
    current_tick: u32,
    events: Vec<RecordedInputEvent>,
}

#[cfg(any(feature = "wgpu", test))]
impl InputRecorder {
    pub fn new(
        jar_name: Option<String>,
        package_digest: Option<String>,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Self {
        Self {
            jar_name,
            package_digest,
            width,
            height,
            fps: fps.max(1),
            current_tick: 0,
            events: Vec::new(),
        }
    }

    pub fn record(&mut self, kind: RecordedEventKind) {
        self.events.push(RecordedInputEvent {
            tick: self.current_tick,
            kind,
        });
    }

    pub fn record_key(&mut self, input: KeyInput) {
        let kind = match input {
            KeyInput::Pressed(code) => RecordedEventKind::KeyPress { code },
            KeyInput::Released(code) => RecordedEventKind::KeyRelease { code },
            _ => return,
        };
        self.record(kind);
    }

    pub fn record_softkey(&mut self, slot: usize) {
        self.record(RecordedEventKind::Softkey { slot });
    }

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
        self.current_tick = self.current_tick.saturating_add(1);
    }

    #[cfg(feature = "gui")]
    pub fn current_tick(&self) -> u32 {
        self.current_tick
    }

    #[cfg(feature = "gui")]
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    pub fn finish(self, expected_final_frame_hash: Option<u64>) -> InputRecording {
        InputRecording {
            schema_version: REPLAY_SCHEMA_VERSION,
            jar_name: self.jar_name,
            package_digest: self.package_digest,
            width: self.width,
            height: self.height,
            fps: self.fps,
            total_ticks: self.current_tick,
            expected_final_frame_hash,
            events: self.events,
        }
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
    pub fn apply_tick(&mut self, tick: u32, session: &mut DesktopSession) -> usize {
        while self.cursor < self.recording.events.len()
            && self.recording.events[self.cursor].tick < tick
        {
            self.cursor += 1;
        }
        let mut dispatched = 0usize;
        while self.cursor < self.recording.events.len()
            && self.recording.events[self.cursor].tick == tick
        {
            dispatch_event(&self.recording.events[self.cursor].kind, session);
            self.cursor += 1;
            dispatched += 1;
        }
        self.current_tick = tick.saturating_add(1);
        dispatched
    }

    /// Applies events for the internal `current_tick` and advances by 1 tick.
    #[cfg(feature = "gui")]
    pub fn apply_next_tick(&mut self, session: &mut DesktopSession) -> usize {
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

fn dispatch_event(kind: &RecordedEventKind, session: &mut DesktopSession) {
    match *kind {
        RecordedEventKind::KeyPress { code } => {
            session.enqueue_key(KeyInput::Pressed(code));
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_roundtrips_through_json_and_preserves_tick_order() {
        let mut recorder = InputRecorder::new(
            Some("demo.jar".to_owned()),
            Some("deadbeef".to_owned()),
            240,
            320,
            60,
        );
        recorder.advance_tick();
        recorder.advance_tick();
        recorder.record_key(KeyInput::Pressed(-5));
        recorder.advance_tick();
        recorder.record_pointer(PointerInput::Pressed(Point { x: 10, y: 20 }));
        recorder.record_softkey(0);
        recorder.advance_tick();
        recorder.record_key(KeyInput::Released(-5));

        let rec = recorder.finish(Some(0x1234_5678));
        assert_eq!(rec.total_ticks, 4);
        assert_eq!(rec.events.len(), 4);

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
