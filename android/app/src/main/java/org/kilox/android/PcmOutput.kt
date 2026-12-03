// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.util.Log

internal const val AUDIO_RATE = 48_000
internal const val FRAME_HZ = 60

internal class PcmOutput(private val proof: Boolean) {
    private val samples = ShortArray(AUDIO_RATE / FRAME_HZ * 2)
    private val track: AudioTrack
    private var offset = samples.size
    private var submittedFrames = 0L
    private var firstAudibleFrame = 0L
    private var playbackReported = false

    init {
        val channelMask = AudioFormat.CHANNEL_OUT_STEREO
        val encoding = AudioFormat.ENCODING_PCM_16BIT
        val minimum = AudioTrack.getMinBufferSize(AUDIO_RATE, channelMask, encoding)
        check(minimum > 0) { "AudioTrack rejected stereo PCM ($minimum)" }
        track = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(AudioFormat.Builder()
                .setSampleRate(AUDIO_RATE).setChannelMask(channelMask).setEncoding(encoding).build())
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(maxOf(minimum, samples.size * Short.SIZE_BYTES * 3))
            .build()
        if (track.state != AudioTrack.STATE_INITIALIZED) {
            track.release()
            error("AudioTrack could not initialize")
        }
    }

    fun resume() = track.play()

    fun pause() {
        track.pause()
        track.flush()
        offset = samples.size
        submittedFrames = 0
        firstAudibleFrame = 0
    }

    fun pump(handle: Long) {
        if (offset == samples.size) {
            NativeEngine.pullAudioPcm(handle, samples)
            offset = 0
        }
        val written = track.write(samples, offset, samples.size - offset, AudioTrack.WRITE_NON_BLOCKING)
        check(written >= 0 && written % 2 == 0) { "AudioTrack stereo write failed ($written)" }
        if (proof && !playbackReported) {
            if (firstAudibleFrame == 0L) {
                for (i in offset until offset + written) {
                    if (samples[i].toInt() != 0) {
                        firstAudibleFrame = submittedFrames + (i - offset) / 2 + 1
                        break
                    }
                }
            }
            submittedFrames += written / 2
            val played = Integer.toUnsignedLong(track.playbackHeadPosition)
            if (firstAudibleFrame > 0 && played >= firstAudibleFrame) {
                Log.i(KILOX_LOG, "AudioTrack PCM played: head=$played nonzeroFrame=$firstAudibleFrame rate=$AUDIO_RATE")
                playbackReported = true
            }
        }
        // A short write carries the remaining samples into the next host tick.
        offset += written
    }

    fun close() = track.release()
}
