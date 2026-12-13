// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class ByteArrayOutputStream extends OutputStream {
    protected byte[] buf;
    protected int count;
    private boolean closed;

    public ByteArrayOutputStream() { this(32); }

    public ByteArrayOutputStream(int size) {
        if (size < 0) throw new IllegalArgumentException();
        buf = new byte[boundedCapacity(0, size)];
    }

    private static native int boundedCapacity(int current, long required);
    private static native void closedWrite();

    private byte[] bufferFor(int length) {
        if (closed) closedWrite();
        long end = (long) count + length;
        if (end <= buf.length) return buf;

        int capacity = boundedCapacity(buf.length, end);
        byte[] expanded = new byte[capacity];
        System.arraycopy(buf, 0, expanded, 0, buf.length);
        return expanded;
    }

    public synchronized void write(int value) {
        if (!closed && count < buf.length) {
            buf[count++] = (byte) value;
            return;
        }
        byte[] dst = bufferFor(1);
        dst[count] = (byte) value;
        buf = dst;
        count++;
    }

    public synchronized void write(byte[] src, int offset, int length) {
        int size = src.length;
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
        if (!closed && count >= 0 && count <= buf.length && length <= buf.length - count) {
            System.arraycopy(src, offset, buf, count, length);
            count += length;
            return;
        }
        byte[] dst = bufferFor(length);
        System.arraycopy(src, offset, dst, count, length);
        buf = dst;
        count += length;
    }

    public synchronized void reset() { count = 0; }
    public synchronized int size() { return count; }

    public synchronized byte[] toByteArray() {
        byte[] copy = new byte[count];
        System.arraycopy(buf, 0, copy, 0, count);
        return copy;
    }

    public synchronized String toString() { return new String(buf, 0, count); }
    public synchronized void close() throws IOException { closed = true; }
}
