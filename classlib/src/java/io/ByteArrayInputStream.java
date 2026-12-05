// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class ByteArrayInputStream extends InputStream {
    protected byte[] buf;
    protected int pos;
    protected int mark;
    protected int count;

    public ByteArrayInputStream(byte[] buf) {
        this(buf, 0, buf.length);
    }

    public ByteArrayInputStream(byte[] buf, int offset, int length) {
        int size = buf.length;
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
        this.buf = buf;
        pos = offset;
        count = offset + length;
    }

    public synchronized int read() {
        return pos < count ? buf[pos++] & 255 : -1;
    }

    public synchronized int read(byte[] dst, int offset, int length) {
        int size = dst.length;
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
        if (pos >= count) return -1;
        int remaining = count - pos;
        int copied = length < remaining ? length : remaining;
        System.arraycopy(buf, pos, dst, offset, copied);
        pos += copied;
        return copied;
    }

    public synchronized long skip(long amount) {
        if (amount <= 0) return 0;
        int remaining = count - pos;
        int skipped = amount < remaining ? (int) amount : remaining;
        pos += skipped;
        return skipped;
    }

    public synchronized int available() { return count - pos; }
    public boolean markSupported() { return true; }
    public synchronized void mark(int limit) { mark = pos; }
    public synchronized void reset() { pos = mark; }
    public void close() throws IOException {}
}
