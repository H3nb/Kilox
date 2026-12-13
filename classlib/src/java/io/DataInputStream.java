// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class DataInputStream extends InputStream implements DataInput {
    protected InputStream in;

    public DataInputStream(InputStream in) { this.in = in; }

    public int read() throws IOException { return in.read(); }
    public final int read(byte[] dst) throws IOException { return in.read(dst); }
    public final int read(byte[] dst, int offset, int length) throws IOException {
        return in.read(dst, offset, length);
    }
    public long skip(long n) throws IOException { return in.skip(n); }
    public int available() throws IOException { return in.available(); }
    public void close() throws IOException { in.close(); }
    public void mark(int limit) { in.mark(limit); }
    public boolean markSupported() { return in.markSupported(); }
    public void reset() throws IOException { in.reset(); }

    public final void readFully(byte[] dst) throws IOException {
        readFully(dst, 0, dst.length);
    }

    public final void readFully(byte[] dst, int offset, int length) throws IOException {
        int size = dst.length;
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
        while (length > 0) {
            int got = in.read(dst, offset, length);
            if (got < 0) throw new EOFException();
            if (got == 0) {
                dst[offset] = (byte) readUnsignedByte();
                got = 1;
            }
            offset += got;
            length -= got;
        }
    }

    public final int skipBytes(int n) throws IOException {
        int skipped = 0;
        try {
            while (skipped < n) {
                long count = in.skip(n - skipped);
                if (count <= 0) break;
                skipped += (int) count;
            }
        } catch (EOFException end) {
            return skipped;
        }
        return skipped;
    }

    public final int readUnsignedByte() throws IOException {
        int value = in.read();
        if (value < 0) throw new EOFException();
        return value;
    }

    public final boolean readBoolean() throws IOException {
        int value = in.read();
        if (value < 0) throw new EOFException();
        return value != 0;
    }

    public final byte readByte() throws IOException {
        int value = in.read();
        if (value < 0) throw new EOFException();
        return (byte) value;
    }

    public final char readChar() throws IOException {
        int b1 = in.read();
        if (b1 < 0) throw new EOFException();
        int b2 = in.read();
        if (b2 < 0) throw new EOFException();
        return (char) ((b1 << 8) | b2);
    }

    public final short readShort() throws IOException {
        int b1 = in.read();
        if (b1 < 0) throw new EOFException();
        int b2 = in.read();
        if (b2 < 0) throw new EOFException();
        return (short) ((b1 << 8) | b2);
    }

    public final int readUnsignedShort() throws IOException {
        int b1 = in.read();
        if (b1 < 0) throw new EOFException();
        int b2 = in.read();
        if (b2 < 0) throw new EOFException();
        return (b1 << 8) | b2;
    }

    public final int readInt() throws IOException {
        int b1 = in.read();
        if (b1 < 0) throw new EOFException();
        int b2 = in.read();
        if (b2 < 0) throw new EOFException();
        int b3 = in.read();
        if (b3 < 0) throw new EOFException();
        int b4 = in.read();
        if (b4 < 0) throw new EOFException();
        return (b1 << 24) | (b2 << 16) | (b3 << 8) | b4;
    }
    public final long readLong() throws IOException {
        return ((long) readInt() << 32) | (readInt() & 0xffffffffL);
    }
    public final float readFloat() throws IOException { return Float.intBitsToFloat(readInt()); }
    public final double readDouble() throws IOException { return Double.longBitsToDouble(readLong()); }

    public final String readUTF() throws IOException { return readUTF(this); }

    public static final String readUTF(DataInput source) throws IOException {
        byte[] bytes = new byte[source.readUnsignedShort() & 0xffff];
        source.readFully(bytes);
        char[] units = new char[bytes.length];
        int pos = 0;
        int count = 0;
        while (pos < bytes.length) {
            int first = bytes[pos++] & 255;
            int value;
            if (first < 0x80) {
                value = first;
            } else if ((first & 0xe0) == 0xc0) {
                value = ((first & 0x1f) << 6) | continuation(bytes, pos++);
            } else if ((first & 0xf0) == 0xe0) {
                value = ((first & 0x0f) << 12) | (continuation(bytes, pos++) << 6)
                        | continuation(bytes, pos++);
            } else {
                throw new UTFDataFormatException();
            }
            units[count++] = (char) value;
        }
        return new String(units, 0, count);
    }

    private static int continuation(byte[] bytes, int pos) throws UTFDataFormatException {
        if (pos >= bytes.length || (bytes[pos] & 0xc0) != 0x80) {
            throw new UTFDataFormatException();
        }
        return bytes[pos] & 0x3f;
    }
}
