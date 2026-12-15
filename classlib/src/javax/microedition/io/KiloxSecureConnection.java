// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;

/**
 * Clean-room MIDP 2.0 SecureConnection (`ssl://host:port`) backed by host SocketTransport TLS.
 */
final class KiloxSecureConnection extends KiloxSocketConnection implements SecureConnection {
    KiloxSecureConnection(long handle, int mode) {
        super(handle, mode);
    }

    static SecureConnection openSecure(String name, int mode, boolean timeouts) throws IOException {
        if (name == null) {
            throw new NullPointerException();
        }
        validateMode(mode);
        long handle = nativeOpen(name, timeouts);
        return new KiloxSecureConnection(handle, mode);
    }

    public SecurityInfo getSecurityInfo() throws IOException {
        ensureOpen();
        SecurityInfo info = KiloxSecurityInfo.parseEncoded(nativeGetSecurityInfo(handle));
        if (info == null) {
            throw new IOException("TLS security info unavailable");
        }
        return info;
    }
}
