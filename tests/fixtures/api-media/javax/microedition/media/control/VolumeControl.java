// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declaration. Excluded from fixture JARs.
package javax.microedition.media.control;
public interface VolumeControl extends javax.microedition.media.Control {
    int setLevel(int level);
    int getLevel();
    void setMute(boolean mute);
    boolean isMuted();
}
