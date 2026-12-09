// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 StopTimeControl implementation backed by VM Player stop-time clock.
 */
public final class KiloxStopTimeControl implements StopTimeControl {
    private Player player;

    public void setStopTime(long stopTime) {
        nativeSetStopTime(this.player, stopTime);
    }

    public long getStopTime() {
        return nativeGetStopTime(this.player);
    }

    private static native void nativeSetStopTime(Player player, long stopTime);

    private static native long nativeGetStopTime(Player player);
}
