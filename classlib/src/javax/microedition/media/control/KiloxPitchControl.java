// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 PitchControl implementation backed by VM Player pitch offset.
 */
public final class KiloxPitchControl implements PitchControl {
    private Player player;

    public int setPitch(int millisemitones) {
        return nativeSetPitch(this.player, millisemitones);
    }

    public int getPitch() {
        return nativeGetPitch(this.player);
    }

    public int getMaxPitch() {
        return 12000;
    }

    public int getMinPitch() {
        return -12000;
    }

    private static native int nativeSetPitch(Player player, int millisemitones);
    private static native int nativeGetPitch(Player player);
}
