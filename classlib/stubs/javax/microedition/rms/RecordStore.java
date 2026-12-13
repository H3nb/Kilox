// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

public class RecordStore {
    public static final int AUTHMODE_PRIVATE = 0;
    public static final int AUTHMODE_ANY = 1;

    RecordStore() {}
    public static RecordStore openRecordStore(String recordStoreName, boolean createIfNecessary)
            throws RecordStoreException { return null; }
    public static RecordStore openRecordStore(
            String recordStoreName, boolean createIfNecessary, int authmode, boolean writable)
            throws RecordStoreException { return null; }
    public static RecordStore openRecordStore(
            String recordStoreName, String vendorName, String suiteName)
            throws RecordStoreException { return null; }
    public void closeRecordStore() throws RecordStoreException {}
    public byte[] getRecord(int recordId) throws RecordStoreException { return null; }
    public void addRecordListener(RecordListener listener) {}
    public void removeRecordListener(RecordListener listener) {}
}
