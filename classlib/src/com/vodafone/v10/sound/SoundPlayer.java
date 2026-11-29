// SPDX-License-Identifier: GPL-3.0-only
package com.vodafone.v10.sound;

/**
 * Clean-room Vodafone v10 SoundPlayer extension stub.
 */
public class SoundPlayer {
    private static final SoundPlayer INSTANCE = new SoundPlayer();
    private final SoundTrack[] tracks = new SoundTrack[] {
        new SoundTrack(), new SoundTrack(), new SoundTrack(), new SoundTrack()
    };

    private SoundPlayer() {
    }

    public static SoundPlayer getPlayer() {
        return INSTANCE;
    }

    public SoundTrack getTrack() {
        return tracks[0];
    }

    public SoundTrack getTrack(int track) {
        return tracks[track >= 0 && track < tracks.length ? track : 0];
    }

    public void disposeTrack(SoundTrack track) {
        if (track != null) {
            track.stop();
            track.removeSound();
        }
    }

    public int getTrackCount() {
        return tracks.length;
    }

    public void pause() {
        for (int i = 0; i < tracks.length; i++) {
            tracks[i].pause();
        }
    }

    public void resume() {
        for (int i = 0; i < tracks.length; i++) {
            tracks[i].resume();
        }
    }

    public void kill() {
        for (int i = 0; i < tracks.length; i++) {
            tracks[i].stop();
        }
    }
}
