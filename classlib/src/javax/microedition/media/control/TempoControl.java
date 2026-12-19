// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media.control;

/** Clean-room JSR-135 MMAPI TempoControl interface. */
public interface TempoControl extends RateControl {
    int setTempo(int millitempo);
    int getTempo();
}
