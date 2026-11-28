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
    static RecordStore otherStore;
    static RecordEnumeration otherEnumeration;
    static int minimum;
    static int mode;
    static int callbackEntered;
    static int callbackSpins;
    static int callbackAdded;
    static int filterCalls;
    static int comparatorCalls;
    static int otherCallbackEntered;
    static int otherMutationStarted;
    static int otherMutationDone;

    public boolean matches(byte[] candidate) {
        filterCalls = filterCalls + 1;
        if (mode == 3) {
            throw new RuntimeException();
        }
        if (candidate.length == 0) {
            return mode == 4;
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
        if (mode == 5 && callbackEntered == 0) {
            callbackEntered = 1;
            while (callbackAdded == 0) {
                Thread.yield();
            }
        }
        if (mode == 6 && value == 20 && otherMutationStarted != 0
                && otherCallbackEntered == 0) {
            otherCallbackEntered = 1;
            Thread.yield();
        }
        if (mode == 6 && value == 7 && callbackEntered == 0) {
            callbackEntered = 1;
            while (otherCallbackEntered == 0) {
                Thread.yield();
            }
            throw new RuntimeException();
        }
        candidate[0] = (byte) 99;
        return value >= minimum;
    }

    public int compare(byte[] first, byte[] second) {
        comparatorCalls = comparatorCalls + 1;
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

    public static int liveUpdates() {
        try {
            store = RecordStore.openRecordStore("enum-live", true);
            int first = store.addRecord(new byte[] { 2 }, 0, 1);
            int second = store.addRecord(new byte[] { 4 }, 0, 1);
            int third = store.addRecord(new byte[] { 6 }, 0, 1);
            mode = 0;
            minimum = 0;
            filterCalls = 0;
            comparatorCalls = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), new RmsEnumerationProof(), true);
            if (!enumeration.isKeptUpdated() || enumeration.numRecords() != 3) return -1;
            if (enumeration.nextRecordId() != first) return -2;
            int before = filterCalls;
            store.setRecord(third, new byte[] { 1 }, 0, 1);
            if (filterCalls <= before || enumeration.nextRecordId() != second) return -3;

            enumeration.reset();
            minimum = 4;
            enumeration.rebuild();
            if (enumeration.numRecords() != 1 || enumeration.nextRecordId() != second) return -4;
            minimum = 0;
            enumeration.rebuild();
            enumeration.reset();
            if (enumeration.nextRecordId() != third) return -5;
            store.setRecord(second, new byte[] { 0 }, 0, 1);
            if (enumeration.nextRecordId() != first) return -6;
            int fourth = store.addRecord(new byte[] { 3 }, 0, 1);
            if (enumeration.nextRecordId() != fourth) return -7;
            store.deleteRecord(third);
            enumeration.reset();
            if (enumeration.numRecords() != 3
                    || enumeration.nextRecordId() != second
                    || enumeration.nextRecordId() != first
                    || enumeration.nextRecordId() != fourth) {
                return -8;
            }

            enumeration.keepUpdated(false);
            if (enumeration.isKeptUpdated()) return -9;
            int staleCount = enumeration.numRecords();
            int fifth = store.addRecord(new byte[] { 5 }, 0, 1);
            if (enumeration.numRecords() != staleCount) return -10;
            enumeration.keepUpdated(true);
            if (!enumeration.isKeptUpdated()
                    || enumeration.numRecords() != 4
                    || enumeration.nextRecordId() != fifth) {
                return -11;
            }

            mode = 3;
            try {
                store.addRecord(new byte[] { 9 }, 0, 1);
                return -12;
            } catch (RuntimeException expected) {
                if (store.getNumRecords() != 5 || enumeration.isKeptUpdated()) return -13;
            }
            return 42;
        } catch (Exception failure) {
            return -14;
        }
    }

    public static int liveReentrantMutation() {
        try {
            store = RecordStore.openRecordStore("enum-live-reentrant", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            mode = 1;
            callbackAdded = 0;
            filterCalls = 0;
            minimum = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            if (callbackAdded != 1
                    || !enumeration.isKeptUpdated()
                    || enumeration.numRecords() != 2
                    || filterCalls != 3) {
                return -1;
            }
            return 42;
        } catch (Exception failure) {
            return -2;
        }
    }

    public static int concurrentSameStoreRefresh() {
        try {
            store = RecordStore.openRecordStore("enum-shared-refresh", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            mode = 0;
            callbackEntered = 0;
            callbackAdded = 0;
            minimum = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            mode = 5;
            filterCalls = 0;
            store.addRecord(new byte[] { 8 }, 0, 1);
            return enumeration.isKeptUpdated()
                    && enumeration.numRecords() == 3
                    && filterCalls == 5 ? 42 : -1;
        } catch (Exception failure) {
            return -2;
        }
    }

    public static int concurrentSameStoreMutation() {
        int turns = 0;
        while (store == null || callbackEntered == 0) {
            Thread.yield();
            if (++turns > 1000) return -1;
        }
        try {
            store.addRecord(new byte[] { 9 }, 0, 1);
            callbackAdded = 1;
            return 42;
        } catch (RecordStoreException failure) {
            return -2;
        }
    }

    public static int concurrentStoreFailureIsolation() {
        try {
            store = RecordStore.openRecordStore("enum-failure-first", true);
            store.addRecord(new byte[] { 7 }, 0, 1);
            mode = 0;
            callbackEntered = 0;
            otherCallbackEntered = 0;
            otherMutationStarted = 0;
            otherMutationDone = 0;
            minimum = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            mode = 6;
            try {
                store.addRecord(new byte[] { 8 }, 0, 1);
                return -1;
            } catch (RuntimeException expected) {
            }
            int turns = 0;
            while (otherMutationDone == 0) {
                Thread.yield();
                if (++turns > 1000) return -2;
            }
            return !enumeration.isKeptUpdated()
                    && otherEnumeration.isKeptUpdated()
                    && otherEnumeration.numRecords() == 2 ? 42 : -3;
        } catch (Exception failure) {
            return -4;
        }
    }

    public static int concurrentIndependentStoreMutation() {
        int turns = 0;
        while (store == null || callbackEntered == 0) {
            Thread.yield();
            if (++turns > 1000) return -1;
        }
        try {
            otherStore = RecordStore.openRecordStore("enum-failure-second", true);
            otherStore.addRecord(new byte[] { 20 }, 0, 1);
            otherEnumeration = otherStore.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            otherMutationStarted = 1;
            otherStore.addRecord(new byte[] { 21 }, 0, 1);
            otherMutationDone = 1;
            return otherEnumeration.isKeptUpdated()
                    && otherEnumeration.numRecords() == 2 ? 42 : -2;
        } catch (RecordStoreException failure) {
            return -3;
        }
    }

    public static int emptyRecord() {
        try {
            store = RecordStore.openRecordStore("enum-empty", true);
            store.addRecord(new byte[0], 0, 0);
            mode = 4;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            if (enumeration.numRecords() != 1) return -1;
            byte[] record = enumeration.nextRecord();
            return record != null && record.length == 0 ? 42 : -2;
        } catch (Exception failure) {
            return -3;
        }
    }

    public static int manualRebuildCallbackThrowsKeepsUpdates() {
        try {
            store = RecordStore.openRecordStore("enum-manual-refresh-throws", true);
            store.addRecord(new byte[] { 2 }, 0, 1);
            mode = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            mode = 3;
            try {
                enumeration.rebuild();
                return -1;
            } catch (RuntimeException expected) {
                if (!enumeration.isKeptUpdated()) return -2;
            }
            mode = 0;
            store.addRecord(new byte[] { 1 }, 0, 1);
            return enumeration.isKeptUpdated() && enumeration.numRecords() == 2 ? 42 : -3;
        } catch (Exception failure) {
            return -4;
        }
    }

    public static int checkpointInsideLiveUpdate() {
        try {
            store = RecordStore.openRecordStore("enum-live-checkpoint", true);
            store.addRecord(new byte[] { 2 }, 0, 1);
            store.addRecord(new byte[] { 1 }, 0, 1);
            mode = 0;
            minimum = 0;
            callbackEntered = 0;
            callbackSpins = 0;
            RecordEnumeration enumeration = store.enumerateRecords(
                    new RmsEnumerationProof(), null, true);
            mode = 2;
            store.addRecord(new byte[] { 3 }, 0, 1);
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
            RecordEnumeration enumeration = store.enumerateRecords(null, null, false);
            enumeration.keepUpdated(true);
            return enumeration.isKeptUpdated() ? 42 : -1;
        } catch (Exception failure) {
            return -3;
        }
    }

    public static int enumerateKeepUpdatedTrue() {
        try {
            store = RecordStore.openRecordStore("enum-updated-at-create", true);
            RecordEnumeration enumeration = store.enumerateRecords(null, null, true);
            return enumeration.isKeptUpdated() ? 42 : -1;
        } catch (Exception failure) {
            return -3;
        }
    }

    public static int idle() {
        return 0;
    }
}
