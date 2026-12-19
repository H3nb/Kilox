// SPDX-License-Identifier: MPL-2.0
package javax.microedition.rms;

public interface RecordComparator {
    int EQUIVALENT = 0;
    int PRECEDES = -1;
    int FOLLOWS = 1;

    int compare(byte[] first, byte[] second);
}
