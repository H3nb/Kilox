// SPDX-License-Identifier: GPL-3.0-only
package net;

import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;
import javax.microedition.rms.RecordStoreException;
import javax.microedition.rms.RecordStoreFullException;

/**
 * Clean-room RMS capacity probe verifying default and opt-in configurable
 * per-record and total payload ceilings.
 */
public final class RmsCapacityProbe extends MIDlet {
    public static int initialAvailable;
    public static int afterWritesAvailable;
    public static int largeWriteOk;
    public static int overflowRejectedOk;
    public static int finalRecordCount;

    protected void startApp() {
        RecordStore rs = null;
        try {
            rs = RecordStore.openRecordStore("heavy", true);
            initialAvailable = rs.getSizeAvailable();
            byte[] chunk = new byte[96 * 1024];
            chunk[0] = 0x2A;
            chunk[chunk.length - 1] = 0x5B;
            try {
                int id1 = rs.addRecord(chunk, 0, chunk.length);
                int id2 = rs.addRecord(chunk, 0, chunk.length);
                int id3 = rs.addRecord(chunk, 0, chunk.length);
                byte[] readBack = rs.getRecord(id3);
                if (id1 == 1 && id2 == 2 && id3 == 3
                        && readBack != null
                        && readBack.length == chunk.length
                        && readBack[0] == 0x2A
                        && readBack[readBack.length - 1] == 0x5B) {
                    largeWriteOk = 1;
                } else {
                    largeWriteOk = -2;
                }
            } catch (RecordStoreFullException full) {
                largeWriteOk = 0;
            }
            afterWritesAvailable = rs.getSizeAvailable();
            // Trigger RecordStoreFullException with an oversized record exceeding remaining quota.
            byte[] huge = new byte[600 * 1024];
            try {
                rs.addRecord(huge, 0, huge.length);
                overflowRejectedOk = -1;
            } catch (RecordStoreFullException expected) {
                overflowRejectedOk = 1;
            }
            finalRecordCount = rs.getNumRecords();
        } catch (RecordStoreException e) {
            largeWriteOk = -99;
        } finally {
            if (rs != null) {
                try {
                    rs.closeRecordStore();
                } catch (RecordStoreException ignored) {
                }
            }
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
