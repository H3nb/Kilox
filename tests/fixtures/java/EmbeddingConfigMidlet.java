// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.m3g.Graphics3D;
import javax.microedition.m3g.Image2D;
import javax.microedition.media.Manager;
import javax.microedition.media.Player;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;
import javax.microedition.rms.RecordStoreNotFoundException;

public final class EmbeddingConfigMidlet extends MIDlet {
    static int constructedValue;
    static int startValue;
    static int profileMatches;
    static int leftToHost;
    static int pauseCalls;
    static int startCalls;
    static int destroyCalls;
    private Player song;

    public EmbeddingConfigMidlet() {
        constructedValue = readRecord();
        if ("SonyEricssonK800".equals(System.getProperty("microedition.platform"))) {
            profileMatches = 1;
        }
        Graphics3D graphics = Graphics3D.getInstance();
        graphics.bindTarget(new Image2D(Image2D.RGB, 2, 2));
        graphics.releaseTarget();
        try {
            if (platformRequest("https://fixture.invalid/boot")) leftToHost = 1;
        } catch (Exception failure) {
            leftToHost = -1;
        }
    }

    private static int readRecord() {
        try {
            RecordStore store = RecordStore.openRecordStore("settings", false);
            byte[] data = store.getRecord(1);
            store.closeRecordStore();
            return data[0];
        } catch (RecordStoreNotFoundException empty) {
            return -1;
        } catch (Exception failure) {
            return -2;
        }
    }

    protected void startApp() {
        startCalls++;
        startValue = readRecord();
        try {
            if (startValue == -1) {
                RecordStore store = RecordStore.openRecordStore("settings", true);
                store.addRecord(new byte[] { 73 }, 0, 1);
                store.closeRecordStore();
            }
            song = Manager.createPlayer("resource:/note.mid");
            song.setLoopCount(-1);
            song.start();
        } catch (Exception failure) {
            startValue = -3;
        }
    }

    protected void pauseApp() {
        pauseCalls++;
        if (song != null) song.close();
    }

    protected void destroyApp(boolean unconditional) {
        destroyCalls++;
        if (song != null) song.close();
    }
}
