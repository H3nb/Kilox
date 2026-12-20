// SPDX-License-Identifier: GPL-3.0-only
//! Host-side durable RMS RecordStore directory selection and lock attachment.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use kilox::session::{HeadlessSession, RecordSlot, SessionRecords};

use crate::config::RunConfig;

/// Resolves the per-user Kilox application data directory without OS-unsafe APIs.
pub fn data_root_dir() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .filter(|val| !val.is_empty())
            .map(PathBuf::from)
            .map(|root| root.join("kilox"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .filter(|val| !val.is_empty())
            .map(|home| PathBuf::from(home).join("Library/Application Support/kilox"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|val| !val.is_empty())
            .map(|xdg| PathBuf::from(xdg).join("kilox"))
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|val| !val.is_empty())
                    .map(|home| PathBuf::from(home).join(".local/share/kilox"))
            })
    }
}

pub(crate) fn digest_hex(digest: &[u8; 32]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

pub fn content_digest(bytes: &[u8]) -> String {
    digest_hex(&HeadlessSession::content_digest(bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InitialRms {
    Disabled,
    Empty,
    Digest(String),
    Unknown,
}

pub fn attach_record_slot(runtime: &mut kilox_ffi::KiloxEngine, config: &RunConfig) -> InitialRms {
    if config.no_save {
        return InitialRms::Disabled;
    }

    let dir = match &config.save_dir {
        Some(explicit) => explicit.clone(),
        None if config.smoke_ticks.is_none() => {
            let Some(root) = data_root_dir() else {
                eprintln!("warning: could not determine user data directory; RMS saves disabled");
                return InitialRms::Unknown;
            };
            root.join("saves")
                .join(digest_hex(runtime.package_digest()))
        }
        None => return InitialRms::Disabled,
    };

    if let Err(err) = fs::create_dir_all(&dir) {
        eprintln!(
            "warning: failed to create save directory '{}': {err}; running without disk RMS",
            dir.display()
        );
        return InitialRms::Unknown;
    }

    let record_limits = runtime.inspection().session().records().limits();
    let slot = match RecordSlot::open_with_limits(&dir, record_limits) {
        Ok(slot) => slot,
        Err(err) => {
            eprintln!(
                "warning: could not lock save slot '{}': {err:?}; running without disk RMS",
                dir.display()
            );
            return InitialRms::Unknown;
        }
    };

    match runtime.set_record_storage(Box::new(slot)) {
        Ok(loaded_existing) => {
            if config.smoke_ticks.is_none() {
                let status = if loaded_existing {
                    "loaded existing records"
                } else {
                    "new save slot"
                };
                eprintln!("Save slot: {} ({status})", dir.display());
            }
            let records = runtime.inspection().session().records();
            if records == &SessionRecords::new_with_limits(records.limits()) {
                return InitialRms::Empty;
            }
            let mut bytes = Vec::new();
            if bytes.try_reserve_exact(records.wire_len()).is_err() {
                return InitialRms::Unknown;
            }
            records.encode_into(&mut bytes);
            InitialRms::Digest(content_digest(&bytes))
        }
        Err(err) => {
            eprintln!(
                "warning: failed to load save slot '{}': {err:?}; continuing with empty RMS",
                dir.display()
            );
            InitialRms::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox::session::{MidletLimits, RecordLimits};
    use kilox::surface::Surface;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn digest_hex_formats_32_bytes_as_64_lowercase_hex() {
        let mut digest = [0u8; 32];
        digest[0] = 0xab;
        digest[31] = 0x0f;
        let hex = digest_hex(&digest);
        assert_eq!(hex.len(), 64);
        assert!(hex.starts_with("ab"));
        assert!(hex.ends_with("0f"));
    }

    #[test]
    fn attach_record_slot_persists_large_frontend_rms_payloads() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("android-embedding.jar");
        let jar_bytes = fs::read(&jar_path).expect("fixture jar should exist");
        let save_dir = std::env::temp_dir().join(format!(
            "kilox-desktop-rms-large-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&save_dir);

        let limits = MidletLimits::frontend_defaults();
        assert_eq!(limits.records, RecordLimits::large());

        let config = RunConfig::parse([
            jar_path.to_string_lossy().into_owned(),
            "--save-dir".into(),
            save_dir.to_string_lossy().into_owned(),
        ])
        .expect("config should parse")
        .expect("config should be present");

        let mut fresh = kilox_ffi::KiloxEngine::prepare_runtime(&jar_bytes, None, 1, 32, 32, {
            let mut cfg = kilox_ffi::EngineConfig::default();
            cfg.limits = limits;
            cfg
        })
        .expect("runtime should open");
        assert_eq!(attach_record_slot(&mut fresh, &config), InitialRms::Empty);
        assert_eq!(
            fresh.inspection().session().records().size_available(),
            RecordLimits::large().max_payload_bytes
        );
        drop(fresh);

        // Exceed the legacy 256 KiB total / 64 KiB single-record defaults.
        let payload = vec![0x5au8; 300 * 1024];
        let mut writer = HeadlessSession::new_for_midlet(
            &jar_bytes,
            b"AndroidEmbeddingMidlet",
            Surface::new(32, 32, 0).expect("surface"),
        )
        .expect("writer session");
        writer
            .set_record_limits(limits.records)
            .expect("set large limits");
        writer
            .records_mut()
            .create_store("opera")
            .expect("create store");
        writer
            .records_mut()
            .add_record("opera", &payload)
            .expect("add 300 KiB record");
        let mut slot =
            RecordSlot::open_with_limits(&save_dir, limits.records).expect("open large slot");
        writer
            .save_records_to(&mut slot)
            .expect("save large RMS slot");
        drop(slot);

        let mut reopened = kilox_ffi::KiloxEngine::prepare_runtime(&jar_bytes, None, 1, 32, 32, {
            let mut cfg = kilox_ffi::EngineConfig::default();
            cfg.limits = limits;
            cfg
        })
        .expect("reopened runtime should open");
        assert!(matches!(
            attach_record_slot(&mut reopened, &config),
            InitialRms::Digest(_)
        ));
        assert_eq!(
            reopened.inspection().session().records().get("opera", 1),
            Some(payload.as_slice())
        );

        let _ = fs::remove_dir_all(&save_dir);
    }
}
