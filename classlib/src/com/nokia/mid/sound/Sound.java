// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.sound;

/**
 * Clean-room Nokia UI 1.1 Sound state machine in pure Java.
 */
public class Sound {
    public static final int SOUND_PLAYING = 0;
    public static final int SOUND_STOPPED = 1;
    public static final int SOUND_UNINITIALIZED = 3;
    public static final int FORMAT_TONE = 1;
    public static final int FORMAT_WAV = 5;

    private int state;
    private int gain;
    private SoundListener listener;

    public Sound(byte[] data, int type) {
        this.state = SOUND_UNINITIALIZED;
        this.gain = 255;
        init(data, type);
    }

    public Sound(int freq, long duration) {
        this.state = SOUND_UNINITIALIZED;
        this.gain = 255;
        init(freq, duration);
    }

    public void init(byte[] data, int type) {
        if (data == null) {
            throw new NullPointerException();
        }
        if (type != FORMAT_TONE && type != FORMAT_WAV) {
            throw new IllegalArgumentException();
        }
        setState(SOUND_STOPPED);
    }

    public void init(int freq, long duration) {
        if (freq < 0 || duration <= 0L) {
            throw new IllegalArgumentException();
        }
        setState(SOUND_STOPPED);
    }

    public void play(int loop) {
        if (loop < 0) {
            throw new IllegalArgumentException();
        }
        if (this.state == SOUND_UNINITIALIZED) {
            return;
        }
        setState(SOUND_PLAYING);
        // Without a live audio sink attached yet, complete playback cleanly.
        if (loop > 0) {
            setState(SOUND_STOPPED);
        }
    }

    public void stop() {
        if (this.state == SOUND_PLAYING) {
            setState(SOUND_STOPPED);
        }
    }

    public void resume() {
        if (this.state == SOUND_STOPPED) {
            setState(SOUND_PLAYING);
        }
    }

    public void release() {
        if (this.state != SOUND_UNINITIALIZED) {
            setState(SOUND_UNINITIALIZED);
        }
    }

    public int getState() {
        return this.state;
    }

    public int getGain() {
        return this.gain;
    }

    public void setGain(int gain) {
        if (gain < 0) {
            this.gain = 0;
        } else if (gain > 255) {
            this.gain = 255;
        } else {
            this.gain = gain;
        }
    }

    public void setSoundListener(SoundListener listener) {
        this.listener = listener;
    }

    public static int getConcurrentSoundCount(int type) {
        return (type == FORMAT_TONE || type == FORMAT_WAV) ? 1 : 0;
    }

    public static int[] getSupportedFormats() {
        return new int[] { FORMAT_TONE, FORMAT_WAV };
    }

    private void setState(int next) {
        if (this.state != next) {
            this.state = next;
            SoundListener l = this.listener;
            if (l != null) {
                l.soundStateChanged(this, next);
            }
        }
    }
}
