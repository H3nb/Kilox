// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.MediaException;
import javax.microedition.media.Player;

/**
 * Clean-room JSR-135 MIDIControl implementation backed by Kilox's VM & SF2 synthesizer.
 */
public final class KiloxMidiControl implements MIDIControl {
    private Player player;

    public boolean isBankQuerySupported() {
        return false;
    }

    public int[] getProgram(int channel) throws MediaException {
        if (channel < 0 || channel > 15) {
            throw new IllegalArgumentException();
        }
        int packed = nativeGetProgram(this.player, channel);
        int bank = (packed >> 8) & 0xFFFF;
        int prog = packed & 0x7F;
        return new int[] { bank, prog };
    }

    public int getChannelVolume(int channel) {
        if (channel < 0 || channel > 15) {
            throw new IllegalArgumentException();
        }
        return nativeGetChannelVolume(this.player, channel);
    }

    public void setProgram(int channel, int bank, int program) {
        if (channel < 0 || channel > 15 || program < 0 || program > 127
                || (bank != -1 && (bank < 0 || bank > 16383))) {
            throw new IllegalArgumentException();
        }
        nativeSetProgram(this.player, channel, bank, program);
    }

    public void shortMidiEvent(int type, int data1, int data2) {
        if (type < 0x80 || type > 0xEF || data1 < 0 || data1 > 127 || data2 < 0 || data2 > 127) {
            throw new IllegalArgumentException();
        }
        nativeShortMidiEvent(this.player, type, data1, data2);
    }

    public int longMidiEvent(byte[] data, int offset, int length) {
        if (data == null || offset < 0 || length < 0 || offset + length > data.length) {
            throw new IllegalArgumentException();
        }
        return nativeLongMidiEvent(this.player, data, offset, length);
    }

    public int[] getBankList(boolean custom) throws MediaException {
        throw new MediaException();
    }

    public int[] getProgramList(int bank) throws MediaException {
        throw new MediaException();
    }

    public String getProgramName(int bank, int prog) throws MediaException {
        throw new MediaException();
    }

    public String getKeyName(int bank, int prog, int key) throws MediaException {
        throw new MediaException();
    }

    public void setChannelVolume(int channel, int volume) {
        if (channel < 0 || channel > 15 || volume < 0 || volume > 127) {
            throw new IllegalArgumentException();
        }
        nativeSetChannelVolume(this.player, channel, volume);
    }

    private static native int nativeGetProgram(Player player, int channel);
    private static native int nativeGetChannelVolume(Player player, int channel);
    private static native void nativeSetProgram(Player player, int channel, int bank, int program);
    private static native void nativeShortMidiEvent(Player player, int type, int data1, int data2);
    private static native int nativeLongMidiEvent(Player player, byte[] data, int offset, int length);
    private static native void nativeSetChannelVolume(Player player, int channel, int volume);
}
