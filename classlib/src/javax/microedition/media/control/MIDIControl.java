// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Control;
import javax.microedition.media.MediaException;

/** Clean-room JSR-135 MMAPI MIDIControl interface. */
public interface MIDIControl extends Control {
    int NOTE_ON = 144;
    int CONTROL_CHANGE = 176;

    boolean isBankQuerySupported();
    int[] getProgram(int channel) throws MediaException;
    int getChannelVolume(int channel);
    void setProgram(int channel, int bank, int program);
    void shortMidiEvent(int type, int data1, int data2);
    int longMidiEvent(byte[] data, int offset, int length);
    int[] getBankList(boolean custom) throws MediaException;
    int[] getProgramList(int bank) throws MediaException;
    String getProgramName(int bank, int prog) throws MediaException;
    String getKeyName(int bank, int prog, int key) throws MediaException;
    void setChannelVolume(int channel, int volume);
}
