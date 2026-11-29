// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

/** Clean-room JSR-135 MMAPI TempoControl interface. */
public interface TempoControl extends RateControl {
    int setTempo(int millitempo);
    int getTempo();
}
