// SPDX-License-Identifier: GPL-3.0-only
//! Terminal compressed-audio failures reported to the host by the mixer.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlaybackFailureKind {
    InvalidStream,
    DecoderUnavailable,
    ReadFailed,
    DecodeFailed,
    RewindFailed,
    NoSamplesAfterRewind,
}

impl fmt::Display for PlaybackFailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidStream => "could not open the compressed audio stream",
            Self::DecoderUnavailable => "audio decoder unavailable in this build",
            Self::ReadFailed => "could not read the compressed audio stream",
            Self::DecodeFailed => "could not decode the audio stream",
            Self::RewindFailed => "could not rewind the audio stream",
            Self::NoSamplesAfterRewind => "audio stream produced no samples after rewind",
        })
    }
}

/// A terminal failure for a compressed voice identified by its host-supplied handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PlaybackFailure {
    pub handle: u64,
    pub kind: PlaybackFailureKind,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StreamEnd {
    EndOfMedia,
    Failed(PlaybackFailureKind),
    FailureReported,
}

impl StreamEnd {
    pub(crate) fn is_failure(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::FailureReported)
    }

    pub(crate) fn take_failure(&mut self) -> Option<PlaybackFailureKind> {
        let Self::Failed(kind) = *self else {
            return None;
        };
        *self = Self::FailureReported;
        Some(kind)
    }
}
