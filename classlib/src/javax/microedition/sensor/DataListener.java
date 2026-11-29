// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

/**
 * Clean-room JSR-256 DataListener interface.
 */
public interface DataListener {
    void dataReceived(SensorConnection sensor, Data[] data, boolean isDataLost);
}
