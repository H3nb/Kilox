// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

/** Clean-room JSR-256 SensorManager (reports zero hardware sensors on host-neutral VM). */
public final class SensorManager {
    private SensorManager() {}

    public static SensorInfo[] findSensors(String quantity, String contextType) {
        return new SensorInfo[0];
    }

    public static SensorInfo[] findSensors(String url) {
        if (url == null) {
            throw new NullPointerException();
        }
        return new SensorInfo[0];
    }

    public static void addSensorListener(SensorListener listener, SensorInfo info) {
        if (listener == null || info == null) {
            throw new NullPointerException();
        }
    }

    public static void addSensorListener(SensorListener listener, String quantity) {
        if (listener == null || quantity == null) {
            throw new NullPointerException();
        }
    }

    public static void removeSensorListener(SensorListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
    }
}
