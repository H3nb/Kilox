// SPDX-License-Identifier: GPL-3.0-only
//! Compressed voice synchronization and host delivery of terminal failures.

use super::ReadyPcm;
use crate::aac_voice::{AacFingerprint, ActiveAac};
use crate::mp3_voice::{ActiveMp3, Mp3Fingerprint};
use crate::{AacVoiceInput, Mp3VoiceInput, PlaybackFailure, PlaybackFailureKind};

#[derive(Clone, Copy, PartialEq, Eq)]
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
    ready: Vec<(StreamKey, ReadyPcm)>,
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
        self.ready.retain(|(key, _)| batch.contains(key));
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
                if active.update_from(v) {
                    clear_ready(
                        &mut self.ready,
                        StreamKey::Mp3(active.handle, active.fingerprint),
                    );
                }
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
                if active.update_from(v) {
                    clear_ready(
                        &mut self.ready,
                        StreamKey::Aac(active.handle, active.fingerprint),
                    );
                }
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
        self.ready.clear();
        failures
    }

    pub(super) fn begin_pull(&mut self) {
        for voice in &mut self.aac {
            voice.begin_pull();
        }
    }

    pub(super) fn render(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        for voice in &mut self.mp3 {
            voice.mix_into(rate, left, right);
        }
        for voice in &mut self.aac {
            voice.mix_chunk(rate, left, right);
        }
    }
}

fn clear_ready(rings: &mut Vec<(StreamKey, ReadyPcm)>, key: StreamKey) {
    if let Some(pos) = rings.iter().position(|(id, _)| *id == key) {
        rings[pos].1.clear();
        rings.remove(pos);
    }
}

/// Host-owned decoder state. Device callbacks have access only to the PCM rings.
pub(crate) struct BufferedStreams {
    streams: Streams,
    left: Vec<f32>,
    right: Vec<f32>,
    rate: u32,
}

impl BufferedStreams {
    pub(crate) fn new(rate: u32) -> Self {
        // 60 ms of lead at ordinary output rates. Above 192 kHz cap the
        // staging allocation, without imposing a guest codec limit.
        let frames = (u64::from(rate.min(192_000)) * 60 / 1000) as usize;
        Self {
            streams: Streams::default(),
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            rate,
        }
    }

    pub(super) fn reset(&mut self) {
        let _ = self.streams.clear();
    }

    pub(super) fn prepare(
        &mut self,
        mp3: &[Mp3VoiceInput<'_>],
        aac: &[AacVoiceInput<'_>],
    ) -> (Vec<ReadyPcm>, Vec<PlaybackFailure>) {
        let streams = &mut self.streams;
        if mp3.is_empty() && aac.is_empty() {
            return (Vec::new(), streams.clear());
        }
        let batch = StreamBatch::new(mp3, aac);
        let new = streams.missing(&batch).prepare();
        let mut failures = streams.sync(&batch, new);

        for voice in &mut streams.mp3 {
            let key = StreamKey::Mp3(voice.handle, voice.fingerprint);
            let pcm = Self::entry(&mut streams.ready, key, self.left.len());
            pcm.refill(&mut self.left, &mut self.right, |left, right| {
                voice.mix_into(self.rate, left, right)
            });
        }
        for voice in &mut streams.aac {
            let key = StreamKey::Aac(voice.handle, voice.fingerprint);
            let pcm = Self::entry(&mut streams.ready, key, self.left.len());
            pcm.refill(&mut self.left, &mut self.right, |left, right| {
                voice.mix_into(self.rate, left, right)
            });
        }
        failures.extend(streams.take_failures());
        (
            streams.ready.iter().map(|(_, pcm)| pcm.clone()).collect(),
            failures,
        )
    }

    fn entry(rings: &mut Vec<(StreamKey, ReadyPcm)>, key: StreamKey, frames: usize) -> &ReadyPcm {
        let index = rings
            .iter()
            .position(|(id, _)| *id == key)
            .unwrap_or_else(|| {
                let index = rings.len();
                rings.push((key, ReadyPcm::new(frames)));
                index
            });
        &rings[index].1
    }
}

#[cfg(test)]
mod tests;
