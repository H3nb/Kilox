// SPDX-License-Identifier: MPL-2.0
//! Rust-only workbench support. No mutable runtime escape or foreign exports.
use super::KiloxEngine;
use kilox::execution::{InspectError, PrimitiveValue, TraceEvent, TraceMask, WatchAddress};
use kilox::session::MidletRuntime;

#[derive(Default)]
pub(super) struct State {
    pub(super) watch_epoch: u64,
    pub(super) device_only: bool,
}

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
        self.workbench.watch_epoch
    }

    /// Returns false if the watch predates a successful restore. The VM
    /// validates the address and primitive type before every write.
    pub fn edit_watch(
        &mut self,
        epoch: u64,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<bool, InspectError> {
        if epoch != self.workbench.watch_epoch {
            return Ok(false);
        }
        self.runtime.write_primitive(address, value)?;
        Ok(true)
    }
}

impl KiloxEngine {
    /// Transfer ownership after the host has admitted a package and attached
    /// services. Offline tooling does not start device synthesis.
    #[doc(hidden)]
    pub fn from_workbench_runtime(runtime: MidletRuntime, custom_renderer: bool) -> Self {
        use kilox::session::{BootPhase, MidletOperation};
        let phase = match runtime.pending_operation() {
            Some(MidletOperation::Construct) => BootPhase::Construct,
            Some(MidletOperation::Start) => BootPhase::Start,
            _ => BootPhase::Ready,
        };
        let mut engine = Self::assemble(runtime, 44100, None, Default::default(), custom_renderer);
        engine.boot_phase = phase;
        engine.workbench.device_only = true;
        engine
    }

    /// Skip device synchronization in headless workbench runs without a puller.
    pub fn set_device_audio_only(&mut self, enabled: bool) {
        self.workbench.device_only = enabled;
    }

    /// Supply Desktop's recorded clock before constructor execution.
    pub fn seed_workbench_clock(&mut self, millis: i64) {
        if self.runtime.session().scheduler().executed_steps() == 0 {
            self.runtime.set_wall_clock_millis(millis);
        }
    }

    pub fn set_stop_on_clock_spin(&mut self, enabled: bool) {
        self.runtime.set_stop_on_clock_spin(enabled);
    }

    /// Window creation can finish after package admission, before the first tick.
    pub fn install_startup_renderer(
        &mut self,
        renderer: Box<dyn crate::Renderer3d + Send>,
    ) -> Result<(), crate::FfiError> {
        if self.runtime.session().scheduler().executed_steps() != 0 {
            return Err(crate::FfiError::Midlet(crate::MidletError::InvalidState));
        }
        self.runtime.set_renderer_3d(renderer);
        self.custom_renderer_3d = true;
        Ok(())
    }

    /// Desktop accepts only completed startup snapshots. Reject other phases
    /// during staging, before publishing any guest or host changes.
    pub fn load_ready_state(&mut self, bytes: &[u8]) -> Result<(), crate::FfiError> {
        self.restore_filtered(
            bytes,
            |phase| phase == super::BootPhase::Ready,
            Self::sync_audio,
        )
    }

    /// Commit at the replay input boundary, including target and queue validation.
    #[doc(hidden)]
    pub fn commit_text(
        &mut self,
        input: &crate::TextInput,
        text: &str,
    ) -> Result<bool, crate::MidletError> {
        self.runtime.submit_text(input, text)
    }

    /// Compatibility alias for [Self::open_audio_device].
    #[doc(hidden)]
    pub fn open_workbench_device(
        &mut self,
        rate: u32,
        bank: Option<crate::SoundBank>,
    ) -> Result<super::AudioPuller, crate::FfiError> {
        self.open_audio_device(rate, bank)
    }

    pub fn delivered_midi_sequence(&self, handle: u64) -> u64 {
        self.mixer.delivered_midi_sequence(handle)
    }
}
