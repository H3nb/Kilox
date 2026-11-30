// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

/** Clean-room JSR-256 SensorListener interface. */
public interface SensorListener {
    void sensorAvailable(SensorInfo info);
    void sensorUnavailable(SensorInfo info);
}
