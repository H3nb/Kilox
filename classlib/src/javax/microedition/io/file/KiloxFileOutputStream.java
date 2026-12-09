// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

import java.io.IOException;
import java.io.OutputStream;

/**
 * Buffered, positional OutputStream over Kilox's sandboxed VirtualFileSystem.
 */
final class KiloxFileOutputStream extends OutputStream {
    private static final int BUFFER_SIZE = 4096;

    private final KiloxFileConnection owner;
    private final String url;
    private final boolean closeOwnerOnClose;
    private final byte[] buffer = new byte[BUFFER_SIZE];
    private int bufLen = 0;
    private long fileOffset;
    private boolean closed = false;

    KiloxFileOutputStream(
        KiloxFileConnection owner,
        String url,
        long initialOffset,
        boolean closeOwnerOnClose
    ) {
        this.owner = owner;
        this.url = url;
        this.fileOffset = initialOffset;
        this.closeOwnerOnClose = closeOwnerOnClose;
    }

    public void write(int b) throws IOException {
        ensureOpen();
        if (bufLen >= BUFFER_SIZE) {
            flushBuffer();
        }
        buffer[bufLen++] = (byte) b;
    }

    public void write(byte[] b, int off, int len) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        if (off < 0 || len < 0 || off > b.length || b.length - off < len) {
            throw new IndexOutOfBoundsException();
        }
        ensureOpen();
        if (len == 0) {
            return;
        }
        if (bufLen + len <= BUFFER_SIZE) {
            System.arraycopy(b, off, buffer, bufLen, len);
            bufLen += len;
            return;
        }
        flushBuffer();
        int written = 0;
        while (written < len) {
            int chunk = len - written;
            if (chunk > BUFFER_SIZE) {
                chunk = BUFFER_SIZE;
            }
            int n = KiloxFileConnection.nativeWriteAt(url, fileOffset, b, off + written, chunk);
            fileOffset += (long) n;
            written += n;
        }
    }

    public void flush() throws IOException {
        ensureOpen();
        flushBuffer();
        KiloxFileConnection.nativeSync(url);
    }

    public void close() throws IOException {
        if (!closed) {
            try {
                flushBuffer();
                KiloxFileConnection.nativeSync(url);
            } finally {
                closed = true;
                owner.onOutputClosed(this);
                if (closeOwnerOnClose) {
                    owner.close();
                }
            }
        }
    }

    void flushAndForceClose() throws IOException {
        if (!closed) {
            try {
                flushBuffer();
                KiloxFileConnection.nativeSync(url);
            } finally {
                closed = true;
            }
        }
    }

    private void flushBuffer() throws IOException {
        if (bufLen > 0) {
            int n = KiloxFileConnection.nativeWriteAt(url, fileOffset, buffer, 0, bufLen);
            fileOffset += (long) n;
            bufLen = 0;
        }
    }

    private void ensureOpen() throws IOException {
        if (closed || !owner.isOpen()) {
            throw new IOException("Stream closed");
        }
    }
}
