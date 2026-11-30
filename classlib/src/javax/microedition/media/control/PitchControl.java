// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 PitchControl interface. */
public interface PitchControl extends Control {
    int setPitch(int millisemitones);

    int getPitch();

    int getMaxPitch();

    int getMinPitch();
}
