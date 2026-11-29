// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.sound;

/** Clean-room Nokia UI 1.1 SoundListener interface. */
public interface SoundListener {
    void soundStateChanged(Sound sound, int event);
}
