// SPDX-License-Identifier: MPL-2.0
package com.nokia.mid.sound;

/** Clean-room Nokia UI 1.1 SoundListener interface. */
public interface SoundListener {
    void soundStateChanged(Sound sound, int event);
}
