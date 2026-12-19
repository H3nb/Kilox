// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 PitchControl interface. */
public interface PitchControl extends Control {
    int setPitch(int millisemitones);

    int getPitch();

    int getMaxPitch();

    int getMinPitch();
}
