// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class InputStreamReader extends Reader {
    private static final int LATIN1 = 0;
    private static final int NEED_BYTE = -2;

    private InputStream in;
    private int encoding;
    private int pendingChar = -1;

    public InputStreamReader(InputStream in) {
        super(in);
        this.in = in;
    }

    public InputStreamReader(InputStream in, String name) throws UnsupportedEncodingException {
        super(in);
        encoding = encodingCode(name);
        if (encoding < 0) throw new UnsupportedEncodingException(name);
        this.in = in;
    }

    private static native int encodingCode(String name);
    private static native long decodeStep(int encoding, int state, int next);

    public int read() throws IOException {
        synchronized (lock) {
            requireOpen();
            if (encoding == LATIN1) return in.read();
            int next = NEED_BYTE;
            for (;;) {
                long result = decodeStep(encoding, pendingChar, next);
                pendingChar = (int) (result >> 32);
                int unit = (int) result;
                if (unit != NEED_BYTE) return unit;
                next = in.read();
            }
        }
    }

    public int read(char[] dst, int offset, int length) throws IOException {
        int size = dst.length;
        if (offset < 0 || length < 0 || offset > size || length > size - offset) {
            throw new IndexOutOfBoundsException();
        }
        synchronized (lock) {
            requireOpen();
            int count = 0;
            while (count < length) {
                int unit;
                try {
                    unit = encoding == LATIN1 ? in.read() : read();
                } catch (IOException fault) {
                    if (count == 0) throw fault;
                    return count;
                }
                if (unit < 0) return count == 0 ? -1 : count;
                dst[offset + count++] = (char) unit;
            }
            return count;
        }
    }

    public long skip(long n) throws IOException {
        if (n < 0L) {
            throw new IllegalArgumentException();
        }
        synchronized (lock) {
            requireOpen();
            long skipped = 0L;
            while (skipped < n) {
                if (read() < 0) {
                    break;
                }
                skipped++;
            }
            return skipped;
        }
    }

    public boolean ready() throws IOException {
        synchronized (lock) {
            requireOpen();
            return (encoding != LATIN1 && (int) decodeStep(encoding, pendingChar, NEED_BYTE) >= 0)
                    || in.available() > 0;
        }
    }

    public boolean markSupported() {
        return false;
    }

    public void mark(int readAheadLimit) throws IOException {
        throw new IOException();
    }

    public void reset() throws IOException {
        throw new IOException();
    }

    public void close() throws IOException {
        synchronized (lock) {
            InputStream source = in;
            if (source != null) {
                in = null;
                source.close();
            }
        }
    }

    private void requireOpen() throws IOException {
        if (in == null) throw new IOException();
    }
}
