// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io;

import java.io.IOException;

/** Clean-room MIDP 2.0 UDPDatagramConnection interface. */
public interface UDPDatagramConnection extends DatagramConnection {
    String getLocalAddress() throws IOException;

    int getLocalPort() throws IOException;
}
