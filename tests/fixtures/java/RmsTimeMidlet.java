// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.*;

public final class RmsTimeMidlet extends MIDlet implements RecordListener {
    public long before, after, other, now;
    public int step, events, version, failures, value;

    protected void startApp() {
        try {
            RecordStore a = RecordStore.openRecordStore("a", true);
            RecordStore b = RecordStore.openRecordStore("b", true);
            before = a.getLastModified();
            a.addRecordListener(this);
            try {
                if (step == 1) a.addRecord(new byte[]{7}, 0, 1);
                if (step == 2) a.setRecord(1, new byte[]{8}, 0, 1);
                if (step == 3) a.setRecord(2, new byte[]{9}, 0, 1);
                if (step == 4) a.deleteRecord(1);
            } catch (RecordStoreException rejected) {
                failures++;
            }
            value = a.getNumRecords() == 0 ? -1 : a.getRecord(1)[0];
            version = a.getVersion();
            after = a.getLastModified();
            other = b.getLastModified();
            now = System.currentTimeMillis();
            a.closeRecordStore();
            b.closeRecordStore();
            step++;
        } catch (RecordStoreException unexpected) {
            step = -1;
        }
    }

    public void recordAdded(RecordStore store, int id) { events = events * 10 + 1; }
    public void recordChanged(RecordStore store, int id) { events = events * 10 + 2; }
    public void recordDeleted(RecordStore store, int id) { events = events * 10 + 3; }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
