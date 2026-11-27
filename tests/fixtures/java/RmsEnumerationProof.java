// Original MIDP RMS enumeration contract fixture.
import javax.microedition.rms.InvalidRecordIDException;
import javax.microedition.rms.RecordComparator;
import javax.microedition.rms.RecordEnumeration;
import javax.microedition.rms.RecordFilter;
import javax.microedition.rms.RecordStore;
import javax.microedition.rms.RecordStoreException;
import javax.microedition.rms.RecordStoreFullException;
import javax.microedition.rms.RecordStoreNotFoundException;
import javax.microedition.rms.RecordStoreNotOpenException;

public class RmsEnumerationProof implements RecordFilter, RecordComparator {
    static RecordStore store;
    static int minimum;
    static int mode;
    static int callbackEntered;
    static int callbackSpins;
    static int callbackAdded;

    public boolean matches(byte[] candidate) {
        if (mode == 3) {
            throw new RuntimeException();
        }
        int value = candidate[0] & 255;
        if (mode == 1 && callbackAdded == 0) {
            callbackAdded = 1;
            try {
                store.addRecord(new byte[] { 8 }, 0, 1);
            } catch (RecordStoreException failure) {
                throw new RuntimeException();
            }
        }
        if (mode == 2 && callbackEntered == 0) {
            callbackEntered = 1;
            for (int i = 0; i < 200; i++) {
                callbackSpins = callbackSpins + 1;
            }
        }
        candidate[0] = (byte) 99;
        return value >= minimum;
    }

    public int compare(byte[] first, byte[] second) {
        int left = first[0] & 255;
        int right = second[0] & 255;
        first[0] = (byte) 88;
        second[0] = (byte) 77;
        return left < right ? PRECEDES : left == right ? EQUIVALENT : FOLLOWS;
    }

    public static int basic() {
        try {
            store = RecordStore.openRecordStore("enum-basic", true);
            store.addRecord(new byte[] { 3 }, 0, 1);
            store.addRecord(new byte[] { 1 }, 0, 1);
            store.addRecord(new byte[] { 2 }, 0, 1);
            store.addRecord(new byte[] { 3 }, 0, 1);
            mode = 0;
            minimum = 2;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), new RmsEnumerationProof(), false);
            if (enumeration.numRecords() != 3) return -101;
            if (enumeration.isKeptUpdated()) return -102;
            if (!enumeration.hasNextElement()) return -103;
            if (!enumeration.hasPreviousElement()) return -104;
            enumeration.keepUpdated(false);
            if (enumeration.previousRecordId() != 4
                    || !enumeration.hasPreviousElement()
                    || enumeration.nextRecordId() != 4) {
                return -2;
            }
            enumeration.reset();
            if (enumeration.nextRecordId() != 3) {
                return -3;
            }
            byte[] copied = enumeration.nextRecord();
            if (copied[0] != 3) {
                return -4;
            }
            copied[0] = 0;
            if (store.getRecord(1)[0] != 3 || store.getRecord(4)[0] != 3) {
                return -5;
            }
            if (enumeration.nextRecordId() != 4) {
                return -6;
            }
            try {
                enumeration.nextRecordId();
                return -7;
            } catch (InvalidRecordIDException expected) {
            }
            if (enumeration.hasNextElement() || !enumeration.hasPreviousElement()
                    || enumeration.previousRecordId() != 4) {
                return -8;
            }
            store.addRecord(new byte[] { 4 }, 0, 1);
            enumeration.rebuild();
            if (enumeration.numRecords() != 4 || enumeration.nextRecordId() != 3
                    || enumeration.nextRecordId() != 1
                    || enumeration.nextRecordId() != 4
                    || enumeration.nextRecordId() != 5) {
                return -9;
            }
            enumeration.destroy();
            try {
                enumeration.numRecords();
                return -10;
            } catch (IllegalStateException expected) {
            }
            return 42;
        } catch (Exception failure) {
            return -11;
        }
    }

    public static int reentrantMutation() {
        try {
            store = RecordStore.openRecordStore("enum-reentrant", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            mode = 1;
            callbackAdded = 0;
            minimum = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, false);
            if (store.getNumRecords() != 2 || enumeration.numRecords() != 1
                    || enumeration.nextRecordId() != 1
                    || store.getRecord(1)[0] != 7) {
                return -1;
            }
            try {
                enumeration.nextRecordId();
                return -2;
            } catch (InvalidRecordIDException expected) {
            }
            return 42;
        } catch (Exception failure) {
            return -3;
        }
    }

    public static int callbackThrows() {
        try {
            store = RecordStore.openRecordStore("enum-throws", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            mode = 3;
            try {
                store.enumerateRecords(new RmsEnumerationProof(), null, false);
                return -1;
            } catch (RuntimeException expected) {
                return store.getNumRecords() == 1 ? 42 : -2;
            }
        } catch (Exception failure) {
            return -3;
        }
    }

    public static int checkpointInsideCallback() {
        try {
            store = RecordStore.openRecordStore("enum-checkpoint", true);
            store.addRecord(new byte[] { 2 }, 0, 1);
            store.addRecord(new byte[] { 1 }, 0, 1);
            mode = 2;
            minimum = 0;
            callbackEntered = 0;
            callbackSpins = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, false);
            return enumeration.numRecords();
        } catch (Exception failure) {
            return -1;
        }
    }

    public static int closedStore() {
        try {
            store = RecordStore.openRecordStore("enum-closed", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            RecordEnumeration enumeration = store.enumerateRecords(null, null, false);
            store.closeRecordStore();
            if (enumeration.hasNextElement()) {
                return -1;
            }
            try {
                enumeration.nextRecordId();
                return -2;
            } catch (Exception expected) {
                if (!(expected instanceof RecordStoreNotOpenException)) {
                    return -6;
                }
            }
            RecordStore reopened = RecordStore.openRecordStore("enum-closed", false);
            if (reopened.getNumRecords() != 1 || enumeration.hasNextElement()) {
                return -3;
            }
            try {
                enumeration.nextRecordId();
                return -4;
            } catch (Exception expected) {
                if (!(expected instanceof RecordStoreNotOpenException)) {
                    return -7;
                }
            }
            return 42;
        } catch (Exception failure) {
            return -5;
        }
    }

    public static int destroyedAfterClose() {
        try {
            store = RecordStore.openRecordStore("enum-destroyed", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            RecordEnumeration enumeration = store.enumerateRecords(null, null, false);
            store.closeRecordStore();
            enumeration.destroy();
            try {
                enumeration.nextRecordId();
                return -1;
            } catch (IllegalStateException expected) {
            }
            try {
                enumeration.previousRecord();
                return -2;
            } catch (IllegalStateException expected) {
            }
            try {
                enumeration.reset();
                return -3;
            } catch (IllegalStateException expected) {
            }
            try {
                enumeration.hasNextElement();
                return -4;
            } catch (IllegalStateException expected) {
            }
            return 42;
        } catch (Exception failure) {
            return -5;
        }
    }

    public static int keepUpdatedTrue() {
        try {
            store = RecordStore.openRecordStore("enum-updated", true);
            store.enumerateRecords(null, null, true);
            return -1;
        } catch (Exception failure) {
            return -2;
        }
    }

    public static int enumerateKeepUpdatedTrue() {
        try {
            store = RecordStore.openRecordStore("enum-updated-at-create", true);
            store.enumerateRecords(null, null, true);
            return -1;
        } catch (Exception failure) {
            return -2;
        }
    }

    public static int idle() {
        return 0;
    }
}
