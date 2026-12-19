// SPDX-License-Identifier: MPL-2.0
package javax.microedition.sensor;

/**
 * Clean-room JSR-256 DataListener interface.
 */
public interface DataListener {
    void dataReceived(SensorConnection sensor, Data[] data, boolean isDataLost);
}
