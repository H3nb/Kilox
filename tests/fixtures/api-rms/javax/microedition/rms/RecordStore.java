/* SPDX-License-Identifier: GPL-3.0-only */
package javax.microedition.rms;

public class RecordStore {
    public static RecordStore openRecordStore(String name, boolean create)
            throws RecordStoreException, RecordStoreFullException,
            RecordStoreNotFoundException {
        return null;
    }

    public static void deleteRecordStore(String name)
            throws RecordStoreException, RecordStoreNotFoundException {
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

    public int getRecordSize(int id)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException {
        return 0;
    }

    public byte[] getRecord(int id)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException {
        return null;
    }

    public int getRecord(int id, byte[] buffer, int offset)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException {
        return 0;
    }

    public void setRecord(int id, byte[] data, int offset, int length)
            throws RecordStoreNotOpenException, InvalidRecordIDException,
            RecordStoreException, RecordStoreFullException {
    }
}
