// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

final class RecordStoreEvents {
    private static native RecordListener[] listeners(RecordStore store);

    static void dispatch(RecordStore store, int id, int event) {
        RecordListener[] snapshot = listeners(store);
        if (snapshot == null) return;
        for (int i = 0; i < snapshot.length; i++) {
            RecordListener listener = snapshot[i];
            if (event == 0) listener.recordAdded(store, id);
            else if (event == 1) listener.recordChanged(store, id);
            else listener.recordDeleted(store, id);
        }
    }
}
