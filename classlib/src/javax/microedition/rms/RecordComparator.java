// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

public interface RecordComparator {
    int EQUIVALENT = 0;
    int PRECEDES = -1;
    int FOLLOWS = 1;

    int compare(byte[] first, byte[] second);
}
