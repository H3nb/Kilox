// SPDX-License-Identifier: MPL-2.0
package javax.microedition.rms;

/**
 * Clean-room MIDP 2.0 RecordListener interface.
 */
public interface RecordListener {
    void recordAdded(RecordStore recordStore, int recordId);
    void recordChanged(RecordStore recordStore, int recordId);
    void recordDeleted(RecordStore recordStore, int recordId);
}
