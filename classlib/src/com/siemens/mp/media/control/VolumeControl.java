// SPDX-License-Identifier: MPL-2.0
package com.siemens.mp.media.control;

import com.siemens.mp.media.Control;

public interface VolumeControl extends Control {
    int getLevel();
    int setLevel(int level);
    boolean isMuted();
    void setMute(boolean mute);
}
