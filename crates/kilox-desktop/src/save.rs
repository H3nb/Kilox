// SPDX-License-Identifier: GPL-3.0-only
//! Host-side durable RMS RecordStore directory selection and lock attachment.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use kilox::session::{HeadlessSession, MidletRuntime, RecordSlot};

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

pub fn attach_record_slot(runtime: &mut MidletRuntime, config: &RunConfig) -> InitialRms {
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

    let slot = match RecordSlot::open(&dir) {
        Ok(slot) => slot,
        Err(err) => {
            eprintln!(
                "warning: could not lock save slot '{}': {err:?}; running without disk RMS",
                dir.display()
            );
            return InitialRms::Unknown;
        }
    };

    match runtime.attach_record_slot(slot) {
        Ok(loaded_existing) => {
            if config.smoke_ticks.is_none() {
                let status = if loaded_existing {
                    "loaded existing records"
                } else {
                    "new save slot"
                };
                eprintln!("Save slot: {} ({status})", dir.display());
            }
            let records = runtime.session().records();
            if records == &Default::default() {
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
}
