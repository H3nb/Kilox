// SPDX-License-Identifier: GPL-3.0-only
use super::{ConsoleChannel, DesktopSession};
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl DesktopSession {
    /// Captures an atomic binary snapshot of the entire runtime.
    pub fn save_snapshot_bytes(&mut self) -> Result<Vec<u8>, String> {
        self.runtime().completed_boot_phase().map_err(|err| {
            format!("cannot save during startup or lifecycle transition: {err:?}")
        })?;
        let bytes = self
            .engine
            .save_state()
            .map_err(|err| format!("failed to save state snapshot: {err:?}"))?;
        let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.push(
            now_ms,
            ConsoleChannel::Host,
            format!("Saved snapshot ({} bytes)", bytes.len()),
        );
        Ok(bytes)
    }

    /// Restores an atomic binary snapshot, resetting host audio voices and stream cursors.
    #[cfg(feature = "gui")]
    pub fn restore_snapshot_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.engine
            .load_ready_state(bytes)
            .map_err(|err| format!("failed to restore state snapshot: {err:?}"))?;
        self.diagnostics
            .reset_stream_cursors(self.engine.inspection());
        if let Some(warning) = self.engine.take_restore_audio_warning() {
            let now_ms = self.runtime().session().timeline().now_nanos() / 1_000_000;
            self.diagnostics
                .push(now_ms, ConsoleChannel::Audio, warning.to_string());
        }
        let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.push(
            now_ms,
            ConsoleChannel::Host,
            format!("Restored snapshot ({} bytes)", bytes.len()),
        );
        Ok(())
    }

    /// Saves an in-memory quick checkpoint for instant debugging rewind.
    #[cfg(feature = "gui")]
    pub fn save_quick_checkpoint(&mut self) -> Result<usize, String> {
        let bytes = self.save_snapshot_bytes()?;
        let len = bytes.len();
        self.quick_checkpoint = Some(bytes);
        Ok(len)
    }

    /// Rewinds to the last in-memory quick checkpoint if one exists.
    #[cfg(feature = "gui")]
    pub fn restore_quick_checkpoint(&mut self) -> Result<bool, String> {
        let Some(bytes) = self.quick_checkpoint.take() else {
            return Ok(false);
        };
        let result = self.restore_snapshot_bytes(&bytes);
        self.quick_checkpoint = Some(bytes);
        result?;
        Ok(true)
    }
}
