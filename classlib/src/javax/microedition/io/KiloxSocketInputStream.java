// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;
import java.io.InputStream;

/**
 * Clean-room InputStream over an optional host SocketTransport handle.
 */
final class KiloxSocketInputStream extends InputStream {
    private static final int MAX_CHUNK = 16384;

    private final KiloxSocketConnection owner;
    private final long handle;
    private final boolean closeOwnerOnClose;
    private final byte[] oneByte = new byte[1];
    private boolean closed;

    KiloxSocketInputStream(KiloxSocketConnection owner, long handle, boolean closeOwnerOnClose) {
        this.owner = owner;
        this.handle = handle;
        this.closeOwnerOnClose = closeOwnerOnClose;
    }

    public int read() throws IOException {
        ensureOpen();
        while (true) {
            int n = KiloxSocketConnection.nativeRead(handle, oneByte, 0, 1);
            if (n == KiloxSocketConnection.IO_WOULD_BLOCK) {
                KiloxSocketConnection.sleepShort();
                ensureOpen();
                continue;
            }
            if (n <= 0) {
                return -1;
            }
            return oneByte[0] & 0xFF;
        }
    }

    public int read(byte[] b, int off, int len) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        if (off < 0 || len < 0 || off > b.length || b.length - off < len) {
            throw new IndexOutOfBoundsException();
        }
        ensureOpen();
        if (len == 0) {
            return 0;
        }
        int chunk = len > MAX_CHUNK ? MAX_CHUNK : len;
        while (true) {
            int n = KiloxSocketConnection.nativeRead(handle, b, off, chunk);
            if (n == KiloxSocketConnection.IO_WOULD_BLOCK) {
                KiloxSocketConnection.sleepShort();
                ensureOpen();
                continue;
            }
            return n <= 0 ? -1 : n;
        }
    }

    public int available() throws IOException {
        ensureOpen();
        return KiloxSocketConnection.nativeAvailable(handle);
    }

    public void close() throws IOException {
        if (!closed) {
            closed = true;
            if (owner.isOpen()) {
                KiloxSocketConnection.nativeShutdownInput(handle);
            }
            if (closeOwnerOnClose) {
                owner.close();
            }
        }
    }

    private void ensureOpen() throws IOException {
        if (closed || !owner.isOpen()) {
            throw new IOException("Stream closed");
        }
    }
}
