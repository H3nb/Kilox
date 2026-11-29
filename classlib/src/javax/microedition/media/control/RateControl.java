// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 MMAPI RateControl interface. */
public interface RateControl extends Control {
    int setRate(int millirate);
    int getRate();
    int getMaxRate();
    int getMinRate();
}
