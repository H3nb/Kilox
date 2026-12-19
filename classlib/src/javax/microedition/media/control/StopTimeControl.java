// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 MMAPI StopTimeControl interface. */
public interface StopTimeControl extends Control {
    long RESET = Long.MAX_VALUE;

    void setStopTime(long stopTime);

    long getStopTime();
}
