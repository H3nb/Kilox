// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

// Compile-only declarations for RmsTimeMidlet.
public class RecordStore {
    public static native RecordStore openRecordStore(String name, boolean create) throws RecordStoreException;
    public native void closeRecordStore() throws RecordStoreException;
    public native long getLastModified() throws RecordStoreNotOpenException;
    public native int getVersion() throws RecordStoreNotOpenException;
    public native void addRecordListener(RecordListener listener);
    public native int addRecord(byte[] data, int offset, int length) throws RecordStoreException;
    public native void setRecord(int id, byte[] data, int offset, int length) throws RecordStoreException;
    public native void deleteRecord(int id) throws RecordStoreException;
    public native int getNumRecords() throws RecordStoreNotOpenException;
    public native byte[] getRecord(int id) throws RecordStoreException;
}
