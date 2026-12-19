// SPDX-License-Identifier: MPL-2.0
package javax.microedition.sensor;

/** Clean-room JSR-256 SensorListener interface. */
public interface SensorListener {
    void sensorAvailable(SensorInfo info);
    void sensorUnavailable(SensorInfo info);
}
