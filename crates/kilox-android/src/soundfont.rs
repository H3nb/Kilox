// SPDX-License-Identifier: GPL-3.0-only
use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

use kilox_audio::{AudioError, SoundBank};

pub(crate) const MAX_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn load(path: &Path) -> Result<SoundBank, AudioError> {
    let file = File::open(path).map_err(AudioError::Io)?;
    if file.metadata().map_err(AudioError::Io)?.len() > MAX_BYTES {
        return Err(AudioError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "SoundFont exceeds 256 MiB",
        )));
    }
    SoundBank::from_seekable_reader(&mut BufReader::new(file))
}
