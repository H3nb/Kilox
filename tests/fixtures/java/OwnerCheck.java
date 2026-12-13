// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.rms.*;

public final class OwnerCheck {
    public static int reopen() throws RecordStoreException {
        RecordStore store = RecordStore.openRecordStore("slot", "Kilox", "Demo");
        int value = store.getRecord(1)[0];
        store.closeRecordStore();
        return value;
    }

    public static int check() throws RecordStoreException {
        try {
            RecordStore.openRecordStore("slot", "Kilox", "Demo");
            return -2;
        } catch (RecordStoreNotFoundException expected) {}

        RecordStore local = RecordStore.openRecordStore("slot", true);
        int id = local.addRecord(new byte[] {42}, 0, 1);
        int outcome;
        try {
            RecordStore shared = RecordStore.openRecordStore("slot", "Kilox", "Demo");
            if (shared != local) return -3;
            shared.closeRecordStore();
            outcome = 1;
        } catch (RecordStoreNotFoundException missing) {
            outcome = 2;
        }
        if (local.getRecord(id)[0] != 42) return -4;
        local.closeRecordStore();
        try {
            local.getRecord(id);
            return -5;
        } catch (RecordStoreNotOpenException closed) {
            return outcome;
        }
    }
}
