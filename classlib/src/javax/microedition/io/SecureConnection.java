// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;

/**
 * Clean-room MIDP 2.0 SecureConnection interface (`ssl://host:port`).
 */
public interface SecureConnection extends SocketConnection {
    SecurityInfo getSecurityInfo() throws IOException;
}
