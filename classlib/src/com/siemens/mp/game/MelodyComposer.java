// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

/**
 * Clean-room Siemens MIDP MelodyComposer extension stub.
 */
public class MelodyComposer {
    private int bpm = 120;

    public MelodyComposer() {
    }

    public MelodyComposer(int[] notes, int bpm) {
        this.bpm = bpm;
    }

    public void setBPM(int bpm) {
        this.bpm = bpm;
    }

    public void appendNote(int note, int length) {
    }

    public Melody getMelody() {
        return new Melody();
    }

    public void resetMelody() {
    }

    public int length() {
        return 0;
    }

    public static int maxLength() {
        return 256;
    }
}
