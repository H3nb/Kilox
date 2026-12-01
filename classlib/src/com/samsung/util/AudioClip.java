// SPDX-License-Identifier: GPL-3.0-only
package com.samsung.util;

import java.io.IOException;

/**
 * Clean-room Samsung MIDP AudioClip extension stub.
 */
public class AudioClip {
    public static final int TYPE_MMF = 1;
    public static final int TYPE_MP3 = 2;
    public static final int TYPE_MIDI = 3;

    public static final int STOPPED = 0;
    public static final int PLAYING = 1;
    public static final int PAUSED = 2;

    private int status = STOPPED;

    public AudioClip(int type, byte[] audioData, int audioOffset, int audioLength) {
        if (audioData == null) {
            throw new NullPointerException();
        }
        if (audioOffset < 0 || audioLength < 0 || audioOffset + audioLength > audioData.length) {
            throw new ArrayIndexOutOfBoundsException();
        }
    }

    public AudioClip(int type, String filename) throws IOException {
        if (filename == null) {
            throw new NullPointerException();
        }
    }

    public static boolean isSupported() {
        // Silent stub: report unsupported so MIDlets fall back to working MMAPI audio.
        return false;
    }

    public void play(int loop, int volume) {
        if (volume < 0 || volume > 5) {
            throw new IllegalArgumentException();
        }
        status = PLAYING;
    }

    public void stop() {
        status = STOPPED;
    }

    public void pause() {
        if (status == PLAYING) {
            status = PAUSED;
        }
    }

    public void resume() {
        if (status == PAUSED) {
            status = PLAYING;
        }
    }

    public int getStatus() {
        return status;
    }
}
