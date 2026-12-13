// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.*;

public final class RmsNamesProbe extends MIDlet {
    public static int result;
    public static int liveLimit;
    private static Object[] retained;

    private static byte[] smallArray() { return new byte[1]; }

    private static void checkNames() throws RecordStoreException {
        if (RecordStore.listRecordStores() != null) return;
        String[] expected = {"a", "b", "c", "d", "e", "f", "\u540d", "\ud83c\udf10"};
        for (int i = 0; i < expected.length; i++) {
            RecordStore store = RecordStore.openRecordStore(expected[i], true);
            if (!expected[i].equals(store.getName())) return;
            store.closeRecordStore();
        }
        for (int i = 0; i < 60; i++) smallArray();
        String[] names;
        try {
            names = RecordStore.listRecordStores();
        } catch (OutOfMemoryError exhausted) {
            result = 777;
            return;
        }
        if (names == null || names.length != expected.length) return;
        for (int i = 0; i < names.length; i++) {
            if (!expected[i].equals(names[i])) return;
        }
        result = names.length;
    }

    protected void pauseApp() {
        retained = new Object[90];
        int count = 0;
        try {
            while (count < retained.length) {
                retained[count] = smallArray();
                count++;
            }
        } catch (OutOfMemoryError full) {
            // Make room for individual strings, but not the whole list.
            for (int i = 0; i < 4; i++) retained[--count] = null;
            try {
                RecordStore.listRecordStores();
            } catch (OutOfMemoryError expected) {
                liveLimit = 1;
            }
        }
    }

    protected void startApp() {
        try {
            checkNames();
        } catch (RecordStoreException unexpected) {
            result = -1;
        }
    }
    protected void destroyApp(boolean unconditional) {}
}
