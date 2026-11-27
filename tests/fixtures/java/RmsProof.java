/* SPDX-License-Identifier: GPL-3.0-only */
import javax.microedition.rms.InvalidRecordIDException;
import javax.microedition.rms.RecordStore;
import javax.microedition.rms.RecordStoreException;
import javax.microedition.rms.RecordStoreNotFoundException;
import javax.microedition.rms.RecordStoreNotOpenException;

public final class RmsProof {
    private static RecordStore store;
    private static int recordId;
    private static int emptyRecordId;
    private static int phase;

    public static int prepare() {
        if (phase == 1) {
            return -1;
        }
        phase = 0;
        store = null;
        recordId = 0;
        emptyRecordId = 0;

        try {
            try {
                RecordStore.deleteRecordStore("rms-proof");
            } catch (RecordStoreNotFoundException expected) {
            }

            RecordStore first = RecordStore.openRecordStore("rms-proof", true);
            RecordStore second = RecordStore.openRecordStore("rms-proof", false);
            if (first != second) {
                return -2;
            }
            if (first.getNumRecords() != 0) {
                return -3;
            }

            byte[] source = { 0x55, 0x12, 0x23, 0x34, 0x66 };
            recordId = first.addRecord(source, 1, 3);
            emptyRecordId = first.addRecord(null, 0, 0);
            if (recordId <= 0 || emptyRecordId <= 0 || recordId == emptyRecordId) {
                return -4;
            }

            first.closeRecordStore();
            store = second;
            if (store.getNumRecords() != 2) {
                return -5;
            }
            phase = 1;
            return 15;
        } catch (RecordStoreException failure) {
            return -90;
        }
    }

    public static int finish() {
        if (phase != 1 || store == null) {
            return -10;
        }
        int score = 0;
        try {
            if (store.getNumRecords() != 2 || store.getRecordSize(recordId) != 3) {
                return -11;
            }
            byte[] copy = store.getRecord(recordId);
            if (copy == null || copy.length != 3 || copy[0] != 0x12
                    || copy[1] != 0x23 || copy[2] != 0x34) {
                return -12;
            }
            copy[0] = 0x7f;
            byte[] unchanged = store.getRecord(recordId);
            if (unchanged == null || unchanged.length != 3 || unchanged[0] != 0x12) {
                return -13;
            }
            byte[] destination = { -1, 0, 0, 0, -1 };
            if (store.getRecord(recordId, destination, 1) != 3
                    || destination[0] != -1 || destination[1] != 0x12
                    || destination[2] != 0x23 || destination[3] != 0x34
                    || destination[4] != -1) {
                return -24;
            }
            try {
                store.getRecord(recordId, destination, 3);
                return -25;
            } catch (ArrayIndexOutOfBoundsException expected) {
                if (destination[3] != 0x34 || destination[4] != -1) return -26;
            }
            if (store.getRecord(emptyRecordId, destination, destination.length) != 0) return -27;
            score = score + 1;

            if (store.getRecord(emptyRecordId) != null || store.getRecordSize(emptyRecordId) != 0) {
                return -14;
            }
            score = score + 2;

            byte[] replacement = { 0x66, 0x44, 0x55, 0x77 };
            store.setRecord(recordId, replacement, 1, 2);
            byte[] changed = store.getRecord(recordId);
            if (changed == null || changed.length != 2
                    || changed[0] != 0x44 || changed[1] != 0x55
                    || store.getNumRecords() != 2 || store.getRecordSize(recordId) != 2) {
                return -15;
            }
            score = score + 4;

            store.deleteRecord(emptyRecordId);
            if (emptyRecordId <= 0 || store.getNumRecords() != 1) {
                return -16;
            }
            try {
                store.getRecord(emptyRecordId);
                return -17;
            } catch (InvalidRecordIDException expected) {
            }
            try {
                store.getRecordSize(emptyRecordId);
                return -22;
            } catch (InvalidRecordIDException expected) {
            }
            score = score + 8;

            store.closeRecordStore();
            try {
                store.getNumRecords();
                return -18;
            } catch (RecordStoreNotOpenException expected) {
            }
            try {
                store.getRecordSize(recordId);
                return -23;
            } catch (RecordStoreNotOpenException expected) {
            }
            score = score + 16;

            store = RecordStore.openRecordStore("rms-proof", false);
            if (store.getNumRecords() != 1) {
                return -19;
            }
            store.deleteRecord(recordId);
            if (store.getNumRecords() != 0) {
                return -20;
            }
            store.closeRecordStore();
            score = score + 32;

            RecordStore.deleteRecordStore("rms-proof");
            try {
                RecordStore.openRecordStore("rms-proof", false);
                return -21;
            } catch (RecordStoreNotFoundException expected) {
            }
            score = score + 64;
            store = null;
            phase = 2;
            return score;
        } catch (RecordStoreException failure) {
            return -90 - score;
        }
    }
}
