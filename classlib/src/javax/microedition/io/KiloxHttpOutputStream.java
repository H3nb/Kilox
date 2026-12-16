// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;
import java.io.OutputStream;

/**
 * Clean-room bounded OutputStream for HttpConnection POST/request bodies.
 */
public final class KiloxHttpOutputStream extends OutputStream {
    private final HttpConnection owner;
    private boolean closed;

    public KiloxHttpOutputStream(HttpConnection owner) {
        this.owner = owner;
    }

    public void write(int b) throws IOException {
        if (closed) {
            throw new IOException("Stream closed");
        }
        nativeWriteByte(owner, b);
    }

    public void write(byte[] b, int off, int len) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        if (off < 0 || len < 0 || off > b.length || b.length - off < len) {
            throw new IndexOutOfBoundsException();
        }
        if (closed) {
            throw new IOException("Stream closed");
        }
        if (len == 0) {
            return;
        }
        nativeWriteBytes(owner, b, off, len);
    }

    public void flush() throws IOException {
        if (closed) {
            throw new IOException("Stream closed");
        }
        nativeFlush(owner);
    }

    public void close() throws IOException {
        if (!closed) {
            closed = true;
            while (!nativeClose(owner)) {
                try {
                    Thread.sleep(2);
                } catch (InterruptedException e) {
                    throw new IOException("Interrupted");
                }
            }
        }
    }

    private static native void nativeWriteByte(HttpConnection owner, int b) throws IOException;
    private static native void nativeWriteBytes(
        HttpConnection owner,
        byte[] b,
        int off,
        int len
    ) throws IOException;
    private static native void nativeFlush(HttpConnection owner) throws IOException;
    private static native boolean nativeClose(HttpConnection owner) throws IOException;
}
