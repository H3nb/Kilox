// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI API 1.1 DeviceControl backed by NativeRegistry.
 */
public class DeviceControl {
    // 0 = unset, 1..=101 = backlight level 0..=100 (zero-initialized without <clinit>).
    private static int backlightLevelPlusOne;

    private DeviceControl() {
    }

    public static native void setLights(int num, int level);

    public static native void flashLights(long duration);

    public static native void startVibra(int freq, long duration);

    public static native void stopVibra();
}
