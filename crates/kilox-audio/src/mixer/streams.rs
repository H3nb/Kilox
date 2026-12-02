// SPDX-License-Identifier: GPL-3.0-only
//! Compressed voice synchronization and host delivery of terminal failures.

use crate::aac_voice::{AacFingerprint, ActiveAac};
use crate::mp3_voice::{ActiveMp3, Mp3Fingerprint};
use crate::{AacVoiceInput, Mp3VoiceInput, PlaybackFailure, PlaybackFailureKind};

#[derive(PartialEq, Eq)]
enum StreamKey {
    Mp3(u64, Mp3Fingerprint),
    Aac(u64, AacFingerprint),
}

pub(super) struct StreamBatch<'a> {
    mp3: Vec<(&'a Mp3VoiceInput<'a>, Mp3Fingerprint)>,
    aac: Vec<(&'a AacVoiceInput<'a>, AacFingerprint)>,
}

impl<'a> StreamBatch<'a> {
    pub(super) fn new(mp3: &'a [Mp3VoiceInput<'a>], aac: &'a [AacVoiceInput<'a>]) -> Self {
        Self {
            mp3: mp3
                .iter()
                .map(|voice| (voice, Mp3Fingerprint::of(voice)))
                .collect(),
            aac: aac
                .iter()
                .map(|voice| (voice, AacFingerprint::of(voice)))
                .collect(),
        }
    }

    fn contains(&self, key: &StreamKey) -> bool {
        match *key {
            StreamKey::Mp3(handle, fp) => {
                self.mp3.iter().any(|(v, f)| v.handle == handle && *f == fp)
            }
            StreamKey::Aac(handle, fp) => {
                self.aac.iter().any(|(v, f)| v.handle == handle && *f == fp)
            }
        }
    }

    pub(super) fn prepare(self) -> PreparedStreams {
        let mut prepared = PreparedStreams {
            mp3: Vec::with_capacity(self.mp3.len()),
            aac: Vec::with_capacity(self.aac.len()),
            rejected: Vec::new(),
        };
        for (input, fp) in self.mp3 {
            if let Some(voice) = ActiveMp3::new(input, fp) {
                prepared.mp3.push(voice);
            } else {
                prepared.rejected.push((
                    StreamKey::Mp3(input.handle, fp),
                    PlaybackFailureKind::InvalidStream,
                ));
            }
        }
        for (input, fp) in self.aac {
            if let Some(voice) = ActiveAac::new(input, fp) {
                prepared.aac.push(voice);
            } else {
                let kind = if cfg!(feature = "aac") {
                    PlaybackFailureKind::InvalidStream
                } else {
                    PlaybackFailureKind::DecoderUnavailable
                };
                prepared
                    .rejected
                    .push((StreamKey::Aac(input.handle, fp), kind));
            }
        }
        prepared
    }
}

pub(super) struct PreparedStreams {
    mp3: Vec<ActiveMp3>,
    aac: Vec<ActiveAac>,
    rejected: Vec<(StreamKey, PlaybackFailureKind)>,
}

#[derive(Default)]
pub(super) struct Streams {
    mp3: Vec<ActiveMp3>,
    aac: Vec<ActiveAac>,
    // A rejected source stays rejected while the same snapshot keeps submitting it.
    rejected: Vec<StreamKey>,
}

impl Streams {
    pub(super) fn missing<'a>(&self, batch: &StreamBatch<'a>) -> StreamBatch<'a> {
        StreamBatch {
            mp3: batch
                .mp3
                .iter()
                .copied()
                .filter(|(v, fp)| {
                    !self.rejected.contains(&StreamKey::Mp3(v.handle, *fp))
                        && !self
                            .mp3
                            .iter()
                            .any(|active| active.handle == v.handle && active.fingerprint == *fp)
                })
                .collect(),
            aac: batch
                .aac
                .iter()
                .copied()
                .filter(|(v, fp)| {
                    !self.rejected.contains(&StreamKey::Aac(v.handle, *fp))
                        && !self
                            .aac
                            .iter()
                            .any(|active| active.handle == v.handle && active.fingerprint == *fp)
                })
                .collect(),
        }
    }

    pub(super) fn take_failures(&mut self) -> Vec<PlaybackFailure> {
        let mut failures = Vec::new();
        for voice in &mut self.mp3 {
            if let Some(kind) = voice.take_failure() {
                failures.push(PlaybackFailure {
                    handle: voice.handle,
                    kind,
                });
            }
        }
        #[cfg(feature = "aac")]
        for voice in &mut self.aac {
            if let Some(kind) = voice.take_failure() {
                failures.push(PlaybackFailure {
                    handle: voice.handle,
                    kind,
                });
            }
        }
        failures
    }

    pub(super) fn sync(
        &mut self,
        batch: &StreamBatch<'_>,
        prepared: PreparedStreams,
    ) -> Vec<PlaybackFailure> {
        // Read the terminal flags under the same lock that retires or seeks voices.
        let mut failures = self.take_failures();
        self.rejected.retain(|key| batch.contains(key));
        for (key, kind) in prepared.rejected {
            if !self.rejected.contains(&key) {
                let (StreamKey::Mp3(handle, _) | StreamKey::Aac(handle, _)) = key;
                self.rejected.push(key);
                failures.push(PlaybackFailure { handle, kind });
            }
        }
        self.mp3.retain_mut(|active| {
            if let Some((v, _)) = batch
                .mp3
                .iter()
                .find(|(v, fp)| v.handle == active.handle && *fp == active.fingerprint)
            {
                active.update_from(v);
                true
            } else {
                false
            }
        });
        self.aac.retain_mut(|active| {
            if let Some((v, _)) = batch
                .aac
                .iter()
                .find(|(v, fp)| v.handle == active.handle && *fp == active.fingerprint)
            {
                active.update_from(v);
                true
            } else {
                false
            }
        });
        for voice in prepared.mp3 {
            if !self.mp3.iter().any(|active| active.handle == voice.handle) {
                self.mp3.push(voice);
            }
        }
        for voice in prepared.aac {
            if !self.aac.iter().any(|active| active.handle == voice.handle) {
                self.aac.push(voice);
            }
        }
        failures
    }

    pub(super) fn clear(&mut self) -> Vec<PlaybackFailure> {
        let failures = self.take_failures();
        self.mp3.clear();
        self.aac.clear();
        self.rejected.clear();
        failures
    }

    pub(super) fn render(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        for voice in &mut self.mp3 {
            voice.mix_into(rate, left, right);
        }
        for voice in &mut self.aac {
            voice.mix_into(rate, left, right);
        }
    }
}

#[cfg(test)]
mod tests;
