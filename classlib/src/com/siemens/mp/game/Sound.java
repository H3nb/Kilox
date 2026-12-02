// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

import javax.microedition.media.MediaException;
import javax.microedition.media.Player;

/** Siemens Game API frequency tone, backed by the VM's PCM player. */
public class Sound {
    public static void playTone(int toneFreq, int toneTime) {
        // The Siemens SDK does not define behavior for nonpositive values.
        if (toneFreq <= 0 || toneTime <= 0) {
            return;
        }
        try {
            nativeCreateFreqPlayer(toneFreq, toneTime).start();
        } catch (MediaException ignored) {
            // This vendor API has no checked playback error.
        }
    }

    private static native Player nativeCreateFreqPlayer(int frequencyHz, long durationMillis);
}
