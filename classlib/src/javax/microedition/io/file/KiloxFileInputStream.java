// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

import java.io.IOException;
import java.io.InputStream;

/**
 * Buffered, positional InputStream over Kilox's sandboxed VirtualFileSystem.
 */
final class KiloxFileInputStream extends InputStream {
    private static final int BUFFER_SIZE = 4096;

    private final KiloxFileConnection owner;
    private final String url;
    private final boolean closeOwnerOnClose;
    private final byte[] buffer = new byte[BUFFER_SIZE];
    private int bufPos = 0;
    private int bufLen = 0;
    private long fileOffset = 0L;
    private boolean closed = false;

    KiloxFileInputStream(KiloxFileConnection owner, String url, boolean closeOwnerOnClose) {
        this.owner = owner;
        this.url = url;
        this.closeOwnerOnClose = closeOwnerOnClose;
    }

    public int read() throws IOException {
        ensureOpen();
        if (bufPos >= bufLen && !refill()) {
            return -1;
        }
        return buffer[bufPos++] & 0xFF;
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
        if (bufPos < bufLen) {
            int count = bufLen - bufPos;
            if (count > len) {
                count = len;
            }
            System.arraycopy(buffer, bufPos, b, off, count);
            bufPos += count;
            return count;
        }
        if (len >= BUFFER_SIZE) {
            int n = KiloxFileConnection.nativeReadAt(url, fileOffset, b, off, len);
            if (n <= 0) {
                return -1;
            }
            fileOffset += (long) n;
            return n;
        }
        if (!refill()) {
            return -1;
        }
        int count = bufLen;
        if (count > len) {
            count = len;
        }
        System.arraycopy(buffer, 0, b, off, count);
        bufPos = count;
        return count;
    }

    public long skip(long n) throws IOException {
        ensureOpen();
        if (n <= 0L) {
            return 0L;
        }
        int buffered = bufLen - bufPos;
        if (n <= (long) buffered) {
            bufPos += (int) n;
            return n;
        }
        long currentLogical = fileOffset - (long) buffered;
        long total = KiloxFileConnection.nativeStatLong(url, KiloxFileConnection.STAT_SIZE);
        if (total < 0L || currentLogical >= total) {
            bufPos = 0;
            bufLen = 0;
            return 0L;
        }
        long remain = total - currentLogical;
        long advance = n < remain ? n : remain;
        bufPos = 0;
        bufLen = 0;
        fileOffset = currentLogical + advance;
        return advance;
    }

    public int available() throws IOException {
        ensureOpen();
        int buffered = bufLen - bufPos;
        if (buffered > 0) {
            return buffered;
        }
        long total = KiloxFileConnection.nativeStatLong(url, KiloxFileConnection.STAT_SIZE);
        if (total <= fileOffset) {
            return 0;
        }
        long rem = total - fileOffset;
        return rem > (long) Integer.MAX_VALUE ? Integer.MAX_VALUE : (int) rem;
    }

    public void close() throws IOException {
        if (!closed) {
            closed = true;
            owner.onInputClosed(this);
            if (closeOwnerOnClose) {
                owner.close();
            }
        }
    }

    void forceClose() {
        closed = true;
    }

    private boolean refill() throws IOException {
        bufPos = 0;
        int n = KiloxFileConnection.nativeReadAt(url, fileOffset, buffer, 0, BUFFER_SIZE);
        if (n <= 0) {
            bufLen = 0;
            return false;
        }
        bufLen = n;
        fileOffset += (long) n;
        return true;
    }

    private void ensureOpen() throws IOException {
        if (closed || !owner.isOpen()) {
            throw new IOException("Stream closed");
        }
    }
}
