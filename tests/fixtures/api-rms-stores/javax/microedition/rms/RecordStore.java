// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

// Compile-only declarations for the store ownership and name probes.
public class RecordStore {
    public static native RecordStore openRecordStore(String name, boolean create)
            throws RecordStoreException;
    public static native RecordStore openRecordStore(String name, String vendor, String suite)
            throws RecordStoreException;
    public native int addRecord(byte[] data, int offset, int length) throws RecordStoreException;
    public native byte[] getRecord(int id) throws RecordStoreException;
    public native void closeRecordStore() throws RecordStoreException;
    public static native String[] listRecordStores();
    public native String getName() throws RecordStoreNotOpenException;
}
