// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File};
use std::io::{self, BufReader};

use kilox_ffi::SoundBank;
use kilox_host::{storage::FileRecordStorage, RecordStorageError};

use crate::abi::{Callbacks, LOG_INFO, LOG_WARN};

const GET_SYSTEM_DIRECTORY: u32 = 9;
const GET_SAVE_DIRECTORY: u32 = 31;
// Same host-side bounds as Android (`RecordLimits::large()` wire size is ~4.3 MiB).
const MAX_RECORD_BLOB_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOUNDFONT_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn record_storage(
    callbacks: Callbacks,
    digest: &[u8; 32],
) -> Result<Option<FileRecordStorage>, RecordStorageError> {
    let Some(directory) = callbacks.directory(GET_SAVE_DIRECTORY, "save") else {
        return Ok(None);
    };
    let directory = directory.join("kilox");
    fs::create_dir_all(&directory).map_err(io_error)?;

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut filename = String::with_capacity(68);
    for &byte in digest {
        filename.push(char::from(HEX[usize::from(byte >> 4)]));
        filename.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    filename.push_str(".rms");
    FileRecordStorage::try_open_file(&directory.join(filename), MAX_RECORD_BLOB_BYTES)
        .map_err(io_error)?
        .map(Some)
        .ok_or(RecordStorageError::Busy)
}

pub(crate) fn sound_bank(callbacks: Callbacks) -> Option<SoundBank> {
    if let Some(directory) = callbacks.directory(GET_SYSTEM_DIRECTORY, "system") {
        for filename in ["kilox/soundfont.sf2", "default.sf2"] {
            let path = directory.join(filename);
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    callbacks.warn(format_args!(
                        "Kilox cannot open {}: {error}",
                        path.display()
                    ));
                    continue;
                }
            };
            match file.metadata() {
                Ok(metadata) if metadata.len() <= MAX_SOUNDFONT_BYTES => (),
                Ok(_) => {
                    callbacks.warn(format_args!(
                        "Kilox SoundFont exceeds 256 MiB: {}",
                        path.display()
                    ));
                    continue;
                }
                Err(error) => {
                    callbacks.warn(format_args!(
                        "Kilox cannot inspect {}: {error}",
                        path.display()
                    ));
                    continue;
                }
            }
            match SoundBank::from_seekable_reader(&mut BufReader::new(file)) {
                Ok(bank) => return Some(bank),
                Err(error) => callbacks.warn(format_args!(
                    "Kilox cannot load {}: {error}",
                    path.display()
                )),
            }
        }
    }
    match SoundBank::builtin() {
        Ok(bank) => {
            callbacks.osd(
                c"Kilox: Using built-in SoundFont (add system/kilox/soundfont.sf2 to override)",
                4_000,
                LOG_INFO,
            );
            Some(bank)
        }
        Err(error) => {
            callbacks.warn(format_args!(
                "Kilox failed to load built-in SoundFont ({error}). MIDI is muted."
            ));
            callbacks.osd(
                c"Kilox: No SoundFont found (MIDI muted). Add system/kilox/soundfont.sf2",
                4_000,
                LOG_WARN,
            );
            None
        }
    }
}

fn io_error(error: io::Error) -> RecordStorageError {
    RecordStorageError::Io(error.to_string())
}
