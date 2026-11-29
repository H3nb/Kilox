// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.VolumeControl;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;

public final class MidiRmsMidlet extends MIDlet {
    private Player midiPlayer;
    static int midiReady;
    static int toneReady;
    static int recordSum;
    static int badRejected;

    protected void startApp() {
        try {
            InputStream stream = getClass().getResourceAsStream("/song.mid");
            midiPlayer = Manager.createPlayer(stream, "audio/midi");
            midiPlayer.realize();
            if ("audio/midi".equals(midiPlayer.getContentType())
                && midiPlayer.getDuration() == 1000000L) {
                midiPlayer.prefetch();
                VolumeControl vol = (VolumeControl) midiPlayer.getControl("VolumeControl");
                if (vol != null && vol.setLevel(75) == 75) {
                    midiPlayer.setLoopCount(-1);
                    midiPlayer.start();
                    if (midiPlayer.getState() == Player.STARTED) {
                        midiReady = 1;
                    }
                }
            }

            try {
                Manager.createPlayer(new ByteArrayInputStream(new byte[] { 1, 2, 3, 4 }), "audio/midi");
            } catch (MediaException expected) {
                badRejected += 1;
            }
            try {
                Manager.createPlayer(new ByteArrayInputStream(new byte[] { 77, 84, 104, 100 }), "audio/x-wav");
            } catch (MediaException expected) {
                badRejected += 1;
            }

            Manager.playTone(69, 250, 90);
            toneReady = 1;
            try {
                Manager.playTone(128, 100, 50);
            } catch (IllegalArgumentException expected) {
                toneReady = 2;
            }

            RecordStore store = RecordStore.openRecordStore("save", true);
            if (store.getNumRecords() == 0) {
                byte[] initial = new byte[] { 11, 22, 33 };
                store.addRecord(initial, 0, initial.length);
                recordSum = -1;
            } else {
                byte[] loaded = store.getRecord(1);
                recordSum = (loaded[0] & 0xff) + (loaded[1] & 0xff) + (loaded[2] & 0xff);
            }
            store.closeRecordStore();
        } catch (Throwable err) {
            midiReady = -1;
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {
        if (midiPlayer != null) {
            midiPlayer.close();
        }
    }
}
