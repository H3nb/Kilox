// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

/**
 * Clean-room Nokia UI API DeviceControl stub.
 */
public class DeviceControl {
    private DeviceControl() {
    }

    public static void setLights(int num, int level) {
        if (level < 0 || level > 100) {
            throw new IllegalArgumentException();
        }
    }

    public static void flashLights(long duration) {
        if (duration < 0) {
            throw new IllegalArgumentException();
        }
    }

    public static void startVibra(int freq, long duration) {
        if (freq < 0 || freq > 100 || duration < 0) {
            throw new IllegalArgumentException();
        }
    }

    public static void stopVibra() {
    }
}
