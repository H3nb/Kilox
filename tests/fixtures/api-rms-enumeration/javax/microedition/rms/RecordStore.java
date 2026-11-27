/* SPDX-License-Identifier: GPL-3.0-only */
package javax.microedition.rms;

public class RecordStore {
    public static RecordStore openRecordStore(String name, boolean create)
            throws RecordStoreException, RecordStoreFullException,
            RecordStoreNotFoundException {
        return null;
    }

    public int addRecord(byte[] data, int offset, int length)
            throws RecordStoreNotOpenException, RecordStoreException,
            RecordStoreFullException {
        return 0;
    }

    public void closeRecordStore()
            throws RecordStoreNotOpenException, RecordStoreException {
    }

    public void deleteRecord(int id)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException {
    }

    public int getNumRecords() throws RecordStoreNotOpenException {
        return 0;
    }

    public byte[] getRecord(int id)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException {
        return null;
    }

    public void setRecord(int id, byte[] data, int offset, int length)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException, RecordStoreFullException {
    }

    public RecordEnumeration enumerateRecords(RecordFilter filter,
            RecordComparator comparator, boolean keepUpdated)
            throws RecordStoreNotOpenException {
        return null;
    }
}
