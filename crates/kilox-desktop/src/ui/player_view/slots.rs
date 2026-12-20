// SPDX-License-Identifier: GPL-3.0-only
use super::ActivePlayer;
use crate::{library::save_slot_paths, session::write_png};
use std::fs;
impl ActivePlayer {
    pub(in crate::ui) fn save_slot(&mut self, slot: u8) {
        let Some((state_path, thumb_path)) = save_slot_paths(&self.digest_hex, slot) else {
            self.status_toast = Some("Could not resolve save directory".to_owned());
            return;
        };
        if let Some(parent) = state_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match self.session.save_snapshot_bytes() {
            Ok(bytes) => {
                if let Err(err) = fs::write(&state_path, &bytes) {
                    self.status_toast = Some(format!("Slot {slot} write error: {err}"));
                    return;
                }
                if let Ok(Some(surface)) = self.session.engine.read_cpu_surface() {
                    let _ = write_png(&thumb_path, surface);
                }
                self.status_toast = Some(format!(
                    "Saved Slot {slot} ({} KB)",
                    bytes.len().div_ceil(1024)
                ));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    pub(in crate::ui) fn after_restore(&mut self) {
        self.watch_manager.after_restore(&self.session.engine);
        self.editor = None;
        self.paused = self.session.runtime().session().is_paused();
    }

    pub(in crate::ui) fn load_slot(&mut self, slot: u8) {
        let Some((state_path, _)) = save_slot_paths(&self.digest_hex, slot) else {
            self.status_toast = Some("Could not resolve save directory".to_owned());
            return;
        };
        let bytes = match fs::read(&state_path) {
            Ok(b) => b,
            Err(err) => {
                self.status_toast = Some(format!("Slot {slot} unavailable: {err}"));
                return;
            }
        };
        match self.session.restore_snapshot_bytes(&bytes) {
            Ok(()) => {
                self.fault_banner = None;
                self.screen_dirty = true;
                self.after_restore();
                self.status_toast = Some(format!("Loaded Slot {slot}"));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }
}
