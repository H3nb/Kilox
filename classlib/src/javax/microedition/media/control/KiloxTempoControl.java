// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 TempoControl implementation backed by VM Player tempo & rate.
 */
public final class KiloxTempoControl implements TempoControl {
    private Player player;

    public int setTempo(int millitempo) {
        return nativeSetTempo(this.player, millitempo);
    }

    public int getTempo() {
        return nativeGetTempo(this.player);
    }

    public int setRate(int millirate) {
        return nativeSetRate(this.player, millirate);
    }

    public int getRate() {
        return nativeGetRate(this.player);
    }

    public int getMaxRate() {
        return 400000;
    }

    public int getMinRate() {
        return 25000;
    }

    private static native int nativeSetTempo(Player player, int millitempo);
    private static native int nativeGetTempo(Player player);
    private static native int nativeSetRate(Player player, int millirate);
    private static native int nativeGetRate(Player player);
}
