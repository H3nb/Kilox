// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;
import java.io.OutputStream;

/**
 * Clean-room OutputStream over an optional host SocketTransport handle.
 */
final class KiloxSocketOutputStream extends OutputStream {
    private static final int MAX_CHUNK = 16384;

    private final KiloxSocketConnection owner;
    private final long handle;
    private final boolean closeOwnerOnClose;
    private final byte[] oneByte = new byte[1];
    private boolean closed;

    KiloxSocketOutputStream(KiloxSocketConnection owner, long handle, boolean closeOwnerOnClose) {
        this.owner = owner;
        this.handle = handle;
        this.closeOwnerOnClose = closeOwnerOnClose;
    }

    public void write(int b) throws IOException {
        ensureOpen();
        oneByte[0] = (byte) b;
        int n = KiloxSocketConnection.nativeWrite(handle, oneByte, 0, 1);
        if (n <= 0) {
            throw new IOException("Socket write failed");
        }
    }

    public void write(byte[] b, int off, int len) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        if (off < 0 || len < 0 || off > b.length || b.length - off < len) {
            throw new IndexOutOfBoundsException();
        }
        ensureOpen();
        int written = 0;
        while (written < len) {
            int chunk = len - written;
            if (chunk > MAX_CHUNK) {
                chunk = MAX_CHUNK;
            }
            int n = KiloxSocketConnection.nativeWrite(handle, b, off + written, chunk);
            if (n <= 0) {
                throw new IOException("Socket write failed");
            }
            written += n;
        }
    }

    public void flush() throws IOException {
        ensureOpen();
        KiloxSocketConnection.nativeFlush(handle);
    }

    public void close() throws IOException {
        if (!closed) {
            try {
                if (owner.isOpen()) {
                    KiloxSocketConnection.nativeFlush(handle);
                    KiloxSocketConnection.nativeShutdownOutput(handle);
                }
            } finally {
                closed = true;
                if (closeOwnerOnClose) {
                    owner.close();
                }
            }
        }
    }

    private void ensureOpen() throws IOException {
        if (closed || !owner.isOpen()) {
            throw new IOException("Stream closed");
        }
    }
}
