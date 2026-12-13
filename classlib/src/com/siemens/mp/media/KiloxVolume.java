// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

import com.siemens.mp.media.control.VolumeControl;

final class KiloxVolume implements VolumeControl {
    private final javax.microedition.media.control.VolumeControl volume;

    KiloxVolume(javax.microedition.media.control.VolumeControl volume) {
        this.volume = volume;
    }

    public int setLevel(int level) { return volume.setLevel(level); }
    public int getLevel() { return volume.getLevel(); }
    public void setMute(boolean mute) { volume.setMute(mute); }
    public boolean isMuted() { return volume.isMuted(); }
}
