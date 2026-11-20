// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.Reader;

public final class ReaderProof {
    public static int run() throws IOException {
        Object lock = new Object();
        FixtureReader source = new FixtureReader(lock);
        if (!source.usesLock(lock) || source.ready() || source.markSupported()) {
            return -2;
        }
        Reader reader = source;
        if (reader.read() != 0xffff) {
            return -3;
        }
        char[] chars = new char[4];
        if (reader.read(chars) != 2 || chars[0] != 0xd800 || chars[1] != 'z'
                || chars[2] != 0 || chars[3] != 0 || reader.read() != -1) {
            return -4;
        }
        try {
            reader.mark(4);
            return -5;
        } catch (IOException expected) {}
        try {
            reader.reset();
            return -6;
        } catch (IOException expected) {}
        reader.close();
        try {
            reader.read();
            return -7;
        } catch (IOException expected) {}
        FixtureReader self = new FixtureReader();
        return self.usesLock(self) ? 1 : -8;
    }
}

final class FixtureReader extends Reader {
    private int position;
    private boolean closed;
    private char[] chars = { '\uffff', '\ud800', 'z' };

    FixtureReader() {
        super();
    }

    FixtureReader(Object lock) {
        super(lock);
    }

    boolean usesLock(Object expected) {
        return lock == expected;
    }

    public int read(char[] dest, int offset, int length) throws IOException {
        if (closed) {
            throw new IOException();
        }
        if (position == chars.length) {
            return -1;
        }
        int count = 0;
        while (count < length && position < chars.length) {
            dest[offset + count] = chars[position];
            count++;
            position++;
        }
        return count;
    }

    public void close() {
        closed = true;
    }
}
