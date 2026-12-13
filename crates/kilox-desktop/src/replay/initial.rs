// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::config::RunConfig;
use crate::save::{digest_hex, InitialRms};
use crate::session::{host_clock_ms, OpenRuntimeParams};
use kilox::session::MidletRuntime;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialState {
    pub clock_ms: i64,
    pub jad_digest: Option<String>,
    pub entry: String,
    pub device: String,
    pub step_budget: usize,
    pub heap_profile: String,
    pub object_records: usize,
    pub array_bytes: usize,
    pub image_bytes: usize,
    pub instance_field_slots: Option<usize>,
    pub rms: InitialRms,
    pub gpu_scale: Option<u32>,
}

impl InitialState {
    pub fn new(
        params: &OpenRuntimeParams<'_>,
        jad_digest: Option<String>,
        clock_ms: i64,
        step_budget: usize,
    ) -> Self {
        let heap = params.limits.heap;
        Self {
            clock_ms,
            jad_digest,
            entry: params.main_class.map_or_else(
                || format!("MIDlet-{}", params.midlet_number),
                |name| format!("class:{name}"),
            ),
            device: format!("{:?}", params.device_profile),
            step_budget,
            heap_profile: format!("{:?}", heap.profile),
            object_records: heap.object_records,
            array_bytes: heap.array_bytes,
            image_bytes: heap.image_bytes,
            instance_field_slots: heap.instance_field_slots,
            rms: InitialRms::Disabled,
            gpu_scale: None,
        }
    }
}

impl InputRecording {
    pub fn clock(recording: Option<&Self>) -> i64 {
        recording
            .and_then(|r| r.initial.as_ref())
            .map_or_else(host_clock_ms, |s| s.clock_ms)
    }

    pub fn start(config: &RunConfig, runtime: &MidletRuntime, initial: InitialState) -> Self {
        Self {
            schema_version: REPLAY_SCHEMA_VERSION,
            jar_name: config
                .jar_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned()),
            package_digest: Some(digest_hex(runtime.package_digest())),
            width: config.width,
            height: config.height,
            fps: config.fps,
            initial: Some(initial),
            total_ticks: 0,
            expected_final_frame_hash: None,
            events: Vec::new(),
        }
    }

    pub fn validate(
        &self,
        runtime: &MidletRuntime,
        initial: &InitialState,
        screen: (u32, u32),
        fps: u32,
        ticks: u32,
        strict: bool,
    ) -> Result<(), String> {
        let digest = digest_hex(runtime.package_digest());
        let problems = [
            (
                self.schema_version == 1,
                "v1 recording has incomplete initial conditions",
            ),
            (
                self.package_digest.as_ref() != Some(&digest),
                "package digest mismatch",
            ),
            (
                (self.width, self.height) != screen || self.fps != fps,
                "screen size or FPS mismatch",
            ),
            (
                self.initial.as_ref().is_some_and(|s| s != initial),
                "initial configuration mismatch",
            ),
            (initial.rms == InitialRms::Unknown, "unknown initial RMS"),
            (self.total_ticks != ticks, "tick count mismatch"),
            (
                self.expected_final_frame_hash.is_none(),
                "missing expected frame hash",
            ),
            (
                self.events
                    .iter()
                    .any(|event| event.tick >= self.total_ticks),
                "input outside recorded ticks",
            ),
        ];
        for (problem, message) in problems {
            if problem {
                if strict {
                    return Err(format!("replay: {message}"));
                }
                eprintln!("warning: replay: {message}");
            }
        }
        Ok(())
    }
}
