// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.DataInput;
import java.io.DataOutput;
import java.io.IOException;

/**
 * Clean-room CLDC 1.1 Datagram interface.
 */
public interface Datagram extends DataInput, DataOutput {
    String getAddress();
    byte[] getData();
    int getLength();
    int getOffset();
    void setAddress(String addr) throws IOException;
    void setAddress(Datagram reference);
    void setLength(int len);
    void setData(byte[] buffer, int offset, int len);
    void reset();
}
