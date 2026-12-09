// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

import com.nokia.mid.ui.DeviceControl;

/**
 * Clean-room Siemens MIDP 1.0 Vibrator backed by Kilox's DeviceFeedback bridge.
 */
public class Vibrator {
    private static final long CONTINUOUS_VIBRA_MS = (long) Integer.MAX_VALUE;

    public Vibrator() {
    }

    public static void triggerVibrator(int duration) {
        if (duration <= 0) {
            return;
        }
        try {
            DeviceControl.startVibra(100, (long) duration);
        } catch (IllegalStateException ignored) {
            // Siemens Vibrator does not throw when hardware declines vibration.
        }
    }

    public static void startVibrator() {
        try {
            DeviceControl.startVibra(100, CONTINUOUS_VIBRA_MS);
        } catch (IllegalStateException ignored) {
            // Siemens Vibrator does not throw when hardware declines vibration.
        }
    }

    public static void stopVibrator() {
        DeviceControl.stopVibra();
    }
}
