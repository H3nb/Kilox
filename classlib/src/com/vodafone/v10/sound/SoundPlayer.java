// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

/**
 * Clean-room Vodafone VSCL 1.0/1.1 SoundPlayer track pool manager.
 */
public class SoundPlayer {
    private static final int TRACK_COUNT = 4;
    private static final SoundPlayer INSTANCE = new SoundPlayer();

    private final SoundTrack[] tracks;
    private final boolean[] allocated;

    private SoundPlayer() {
        this.tracks = new SoundTrack[TRACK_COUNT];
        this.allocated = new boolean[TRACK_COUNT];
        for (int i = 0; i < TRACK_COUNT; i++) {
            this.tracks[i] = new SoundTrack(i);
        }
    }

    public static SoundPlayer getPlayer() {
        return INSTANCE;
    }

    public SoundTrack getTrack() {
        // VSCL 1.0/1.1 spec: highest-numbered available track is returned.
        for (int i = TRACK_COUNT - 1; i >= 0; i--) {
            if (!allocated[i]) {
                allocated[i] = true;
                return tracks[i];
            }
        }
        throw new IllegalStateException();
    }

    public SoundTrack getTrack(int track) {
        if (track < 0 || track >= TRACK_COUNT) {
            throw new IllegalArgumentException();
        }
        if (allocated[track]) {
            throw new IllegalStateException();
        }
        allocated[track] = true;
        return tracks[track];
    }

    public void disposeTrack(SoundTrack t) {
        if (t == null) {
            throw new NullPointerException();
        }
        int id = t.getID();
        if (id >= 0 && id < TRACK_COUNT && tracks[id] == t) {
            t.resetForDispose();
            allocated[id] = false;
        }
    }

    public void disposePlayer() {
        for (int i = 0; i < TRACK_COUNT; i++) {
            tracks[i].resetForDispose();
            allocated[i] = false;
        }
    }

    public int getTrackCount() {
        return TRACK_COUNT;
    }

    public void pause() {
        for (int i = 0; i < TRACK_COUNT; i++) {
            tracks[i].pause();
        }
    }

    public void resume() {
        for (int i = 0; i < TRACK_COUNT; i++) {
            tracks[i].resume();
        }
    }

    public void kill() {
        for (int i = 0; i < TRACK_COUNT; i++) {
            tracks[i].forceStopAndClear();
        }
    }
}
