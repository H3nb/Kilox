// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

import java.io.IOException;
import javax.microedition.io.Connection;

/**
 * Clean-room JSR-82 L2CAPConnection interface.
 */
public interface L2CAPConnection extends Connection {
    int DEFAULT_MTU = 672;
    int MINIMUM_MTU = 48;

    int getTransmitMTU() throws IOException;
    int getReceiveMTU() throws IOException;
    void send(byte[] data) throws IOException;
    int receive(byte[] inBuf) throws IOException;
    boolean ready() throws IOException;
}
