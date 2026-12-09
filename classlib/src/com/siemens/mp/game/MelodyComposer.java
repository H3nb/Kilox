// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.game;

import javax.microedition.media.control.ToneControl;

/**
 * Clean-room Siemens MIDP 1.0 MelodyComposer compiling notes to JSR-135 ToneControl sequences.
 */
public class MelodyComposer {
    public static final int TONE_C0 = 0;
    public static final int TONE_CIS0 = 1;
    public static final int TONE_D0 = 2;
    public static final int TONE_DIS0 = 3;
    public static final int TONE_E0 = 4;
    public static final int TONE_F0 = 5;
    public static final int TONE_FIS0 = 6;
    public static final int TONE_G0 = 7;
    public static final int TONE_GIS0 = 8;
    public static final int TONE_A0 = 9;
    public static final int TONE_AIS0 = 10;
    public static final int TONE_H0 = 11;

    public static final int TONE_C1 = 12;
    public static final int TONE_CIS1 = 13;
    public static final int TONE_D1 = 14;
    public static final int TONE_DIS1 = 15;
    public static final int TONE_E1 = 16;
    public static final int TONE_F1 = 17;
    public static final int TONE_FIS1 = 18;
    public static final int TONE_G1 = 19;
    public static final int TONE_GIS1 = 20;
    public static final int TONE_A1 = 21;
    public static final int TONE_AIS1 = 22;
    public static final int TONE_H1 = 23;

    public static final int TONE_C2 = 24;
    public static final int TONE_CIS2 = 25;
    public static final int TONE_D2 = 26;
    public static final int TONE_DIS2 = 27;
    public static final int TONE_E2 = 28;
    public static final int TONE_F2 = 29;
    public static final int TONE_FIS2 = 30;
    public static final int TONE_G2 = 31;
    public static final int TONE_GIS2 = 32;
    public static final int TONE_A2 = 33;
    public static final int TONE_AIS2 = 34;
    public static final int TONE_H2 = 35;

    public static final int TONE_C3 = 36;
    public static final int TONE_CIS3 = 37;
    public static final int TONE_D3 = 38;
    public static final int TONE_DIS3 = 39;
    public static final int TONE_E3 = 40;
    public static final int TONE_F3 = 41;
    public static final int TONE_FIS3 = 42;
    public static final int TONE_G3 = 43;
    public static final int TONE_GIS3 = 44;
    public static final int TONE_A3 = 45;
    public static final int TONE_AIS3 = 46;
    public static final int TONE_H3 = 47;

    public static final int TONE_C4 = 48;
    public static final int TONE_CIS4 = 49;
    public static final int TONE_D4 = 50;
    public static final int TONE_DIS4 = 51;
    public static final int TONE_E4 = 52;
    public static final int TONE_F4 = 53;
    public static final int TONE_FIS4 = 54;
    public static final int TONE_G4 = 55;
    public static final int TONE_GIS4 = 56;
    public static final int TONE_A4 = 57;

    public static final int TONE_PAUSE = 58;
    public static final int NO_TONE = 59;
    public static final int TONE_STOP = 60;
    public static final int TONE_REPEAT = 61;
    public static final int TONE_REPEV = 62;
    public static final int TONE_REPON = 63;
    public static final int TONE_MARK = 64;
    public static final int TONE_REPEAT_MARK = 65;
    public static final int TONE_REPEV_MARK = 66;
    public static final int TONE_REPON_MARK = 67;

    public static final int BPM = 60;

    public static final int TONELENGTH_1_1 = 0;
    public static final int TONELENGTH_1_2 = 1;
    public static final int TONELENGTH_1_4 = 2;
    public static final int TONELENGTH_1_8 = 3;
    public static final int TONELENGTH_1_16 = 4;
    public static final int TONELENGTH_1_32 = 5;
    public static final int TONELENGTH_1_64 = 6;
    public static final int TONELENGTH_DOTTED_1_1 = 7;
    public static final int TONELENGTH_DOTTED_1_2 = 8;
    public static final int TONELENGTH_DOTTED_1_4 = 9;
    public static final int TONELENGTH_DOTTED_1_8 = 10;
    public static final int TONELENGTH_DOTTED_1_16 = 11;
    public static final int TONELENGTH_DOTTED_1_32 = 12;
    public static final int TONELENGTH_DOTTED_1_64 = 13;

    private static final int MAX_LENGTH = 256;
    private static final int MAX_COMPILED_NOTES = 2048;
    // TONE_C0 maps to MIDI C3 (48) so TONE_A1 (21) matches concert A4 (MIDI 69, 440 Hz).
    private static final int MIDI_BASE_C0 = 48;
    private static final byte TONE_RESOLUTION = 64;
    // Durations in 1/64-note units for TONELENGTH_1_1 (0) through TONELENGTH_DOTTED_1_64 (13).
    private static final byte[] LENGTH_UNITS = new byte[] {
        64, 32, 16, 8, 4, 2, 1,
        96, 48, 24, 12, 6, 3, 2
    };

    private final int[] tones = new int[MAX_LENGTH];
    private final int[] lengths = new int[MAX_LENGTH];
    private int count = 0;
    private int bpm = BPM;

    public MelodyComposer() {
    }

    public MelodyComposer(int[] notes, int bpm) {
        this.bpm = bpm;
        if (notes != null) {
            int pairs = notes.length / 2;
            if (pairs > MAX_LENGTH) {
                pairs = MAX_LENGTH;
            }
            for (int i = 0; i < pairs; i++) {
                int tone = notes[i * 2];
                int len = notes[i * 2 + 1];
                if (isValidEntry(tone, len)) {
                    tones[count] = tone;
                    lengths[count] = len;
                    count++;
                }
            }
        }
    }

    public void setBPM(int bpm) {
        this.bpm = bpm;
    }

    public void appendNote(int note, int length) throws Exception {
        if (count >= MAX_LENGTH) {
            throw new Exception("Melody exceeds maximum length");
        }
        if (!isValidEntry(note, length)) {
            throw new Exception("Invalid tone or length");
        }
        tones[count] = note;
        lengths[count] = length;
        count++;
    }

    public Melody getMelody() {
        byte[] noteOut = new byte[MAX_COMPILED_NOTES];
        byte[] durOut = new byte[MAX_COMPILED_NOTES];
        int emitted = 0;
        int markPos = 0;
        int loopCount = 1;

        for (int i = 0; i < count; i++) {
            int tone = tones[i];
            int len = lengths[i];
            if (tone >= TONE_C0 && tone <= NO_TONE) {
                if (emitted < MAX_COMPILED_NOTES) {
                    noteOut[emitted] = (tone <= TONE_A4)
                        ? (byte) (MIDI_BASE_C0 + tone)
                        : ToneControl.SILENCE;
                    durOut[emitted] = lengthToUnits(len);
                    emitted++;
                }
            } else if (tone == TONE_MARK) {
                markPos = emitted;
            } else if (tone == TONE_STOP) {
                break;
            } else if (tone == TONE_REPEAT || tone == TONE_REPON) {
                emitted = appendSegmentCopies(noteOut, durOut, 0, emitted, emitted, len);
                if (tone == TONE_REPEAT) {
                    break;
                }
            } else if (tone == TONE_REPEAT_MARK || tone == TONE_REPON_MARK) {
                emitted = appendSegmentCopies(noteOut, durOut, markPos, emitted, emitted, len);
                if (tone == TONE_REPEAT_MARK) {
                    break;
                }
            } else if (tone == TONE_REPEV) {
                if (emitted > 0) {
                    loopCount = -1;
                }
                break;
            } else if (tone == TONE_REPEV_MARK) {
                if (markPos == 0 && emitted > 0) {
                    loopCount = -1;
                } else if (emitted > markPos) {
                    // Unroll marked loop segment within bounded output budget.
                    emitted = appendSegmentCopies(noteOut, durOut, markPos, emitted, emitted, 16);
                }
                break;
            }
        }

        byte tempo = bpmToToneTempo(bpm);
        byte[] sequence = new byte[6 + emitted * 2];
        sequence[0] = ToneControl.VERSION;
        sequence[1] = 1;
        sequence[2] = ToneControl.TEMPO;
        sequence[3] = tempo;
        sequence[4] = ToneControl.RESOLUTION;
        sequence[5] = TONE_RESOLUTION;
        for (int i = 0; i < emitted; i++) {
            sequence[6 + i * 2] = noteOut[i];
            sequence[6 + i * 2 + 1] = durOut[i];
        }
        return new Melody(sequence, loopCount);
    }

    public void resetMelody() {
        count = 0;
    }

    public int length() {
        return count;
    }

    public static int maxLength() {
        return MAX_LENGTH;
    }

    private static boolean isValidEntry(int note, int length) {
        if (note >= TONE_C0 && note <= NO_TONE) {
            return length >= TONELENGTH_1_1 && length <= TONELENGTH_DOTTED_1_64;
        }
        if (note == TONE_REPEAT || note == TONE_REPON
                || note == TONE_REPEAT_MARK || note == TONE_REPON_MARK) {
            return length >= 0;
        }
        return note == TONE_STOP || note == TONE_REPEV
            || note == TONE_MARK || note == TONE_REPEV_MARK;
    }

    private static byte lengthToUnits(int length) {
        if (length < 0 || length >= LENGTH_UNITS.length) {
            return LENGTH_UNITS[TONELENGTH_1_4];
        }
        return LENGTH_UNITS[length];
    }

    private static byte bpmToToneTempo(int bpm) {
        int effective = bpm <= 0 ? BPM : bpm;
        int tempo = (effective + 2) / 4;
        if (tempo < 5) {
            tempo = 5;
        } else if (tempo > 127) {
            tempo = 127;
        }
        return (byte) tempo;
    }

    private static int appendSegmentCopies(
        byte[] notes,
        byte[] durs,
        int start,
        int end,
        int emitted,
        int repeatCount
    ) {
        int segLen = end - start;
        if (segLen <= 0 || repeatCount <= 0) {
            return emitted;
        }
        int out = emitted;
        for (int r = 0; r < repeatCount && out < MAX_COMPILED_NOTES; r++) {
            for (int j = 0; j < segLen && out < MAX_COMPILED_NOTES; j++) {
                notes[out] = notes[start + j];
                durs[out] = durs[start + j];
                out++;
            }
        }
        return out;
    }
}
