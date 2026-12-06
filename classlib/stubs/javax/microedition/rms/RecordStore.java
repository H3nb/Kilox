// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

public class RecordStore {
    RecordStore() {}
    public byte[] getRecord(int recordId) throws RecordStoreException { return null; }
    public void addRecordListener(RecordListener listener) {}
    public void removeRecordListener(RecordListener listener) {}
}
