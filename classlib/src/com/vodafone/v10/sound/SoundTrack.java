// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

/**
 * Clean-room Vodafone v10 SoundTrack extension stub.
 */
public class SoundTrack {
    public static final int NO_DATA = 0;
    public static final int READY = 1;
    public static final int PLAYING = 2;
    public static final int PAUSED = 3;

    private Sound sound;
    private int state = NO_DATA;
    private int volume = 100;

    SoundTrack() {
    }

    public void setSound(Sound p) {
        this.sound = p;
        this.state = p != null ? READY : NO_DATA;
    }

    public Sound getSound() {
        return sound;
    }

    public void removeSound() {
        this.sound = null;
        this.state = NO_DATA;
    }

    public void play() {
        if (sound != null) {
            state = PLAYING;
        }
    }

    public void play(int loop) {
        play();
    }

    public void stop() {
        if (sound != null) {
            state = READY;
        }
    }

    public void pause() {
        if (state == PLAYING) {
            state = PAUSED;
        }
    }

    public void resume() {
        if (state == PAUSED) {
            state = PLAYING;
        }
    }

    public int getState() {
        return state;
    }

    public void setVolume(int value) {
        this.volume = value;
    }

    public int getVolume() {
        return volume;
    }
}
