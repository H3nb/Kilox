// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

import java.io.IOException;
import javax.microedition.io.Connection;

/**
 * Clean-room JSR-256 SensorConnection interface.
 */
public interface SensorConnection extends Connection {
    int STATE_OPENED = 1;
    int STATE_LISTENING = 2;
    int STATE_CLOSED = 4;

    Data[] getData(int bufferSize) throws IOException;
    Data[] getData(int bufferSize, long bufferingPeriod, boolean isTimestampIncluded,
            boolean isUncertaintyIncluded, boolean isValidityIncluded) throws IOException;
    int getState();
    void setDataListener(DataListener listener, int bufferSize);
    void setDataListener(DataListener listener, int bufferSize, long bufferingPeriod,
            boolean isTimestampIncluded, boolean isUncertaintyIncluded,
            boolean isValidityIncluded);
    void removeDataListener();
}
