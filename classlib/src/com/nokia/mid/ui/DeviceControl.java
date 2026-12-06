// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI API 1.1–1.4 DeviceControl backed by NativeRegistry.
 */
public class DeviceControl {
    // 0 = unset, 1..=101 = backlight level 0..=100 (zero-initialized without <clinit>).
    private static int backlightLevelPlusOne;
    // Virtual-clock timestamp (nanos) of the last user input or inactivity reset.
    private static long lastActivityNanos;

    private DeviceControl() {
    }

    public static native void setLights(int num, int level);

    public static native void flashLights(long duration);

    public static native void startVibra(int freq, long duration);

    public static native void stopVibra();

    public static native int getUserInactivityTime();

    public static native void resetUserInactivityTime();
}
