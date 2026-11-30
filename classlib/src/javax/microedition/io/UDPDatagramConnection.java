// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;

/** Clean-room MIDP 2.0 UDPDatagramConnection interface. */
public interface UDPDatagramConnection extends DatagramConnection {
    String getLocalAddress() throws IOException;

    int getLocalPort() throws IOException;
}
