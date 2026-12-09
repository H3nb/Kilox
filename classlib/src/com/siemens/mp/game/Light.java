// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

import com.nokia.mid.ui.DeviceControl;

/**
 * Clean-room Siemens MIDP 1.0 Light backed by Kilox's DeviceFeedback bridge.
 */
public class Light {
    public Light() {
    }

    public static void setLightOn() {
        DeviceControl.setLights(0, 100);
    }

    public static void setLightOff() {
        DeviceControl.setLights(0, 0);
    }
}
