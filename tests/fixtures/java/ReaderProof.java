// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.Reader;

public final class ReaderProof {
    public static int idle() {
        return 1;
    }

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
        if (!skipContract()) {
            return -9;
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

    private static boolean skipContract() throws IOException {
        FixtureReader empty = new FixtureReader();
        if (empty.skip(0L) != 0L || empty.readCalls() != 0) {
            return false;
        }
        try {
            empty.skip(-1L);
            return false;
        } catch (IllegalArgumentException expected) {}
        if (empty.read() != 0xffff) {
            return false;
        }

        FixtureReader longSkip = new FixtureReader();
        if (longSkip.skip(0x100000000L) != 3L || longSkip.read() != -1) {
            return false;
        }

        FixtureReader failing = new FixtureReader(new Object(), true);
        try {
            failing.skip(1L);
            return false;
        } catch (IOException expected) {}
        if (failing.readCalls() != 1) {
            return false;
        }

        FixtureReader oversized = new FixtureReader(new Object(), false, true);
        try {
            oversized.skip(1L);
            return false;
        } catch (IOException expected) {}
        if (oversized.readCalls() != 1) {
            return false;
        }

        FixtureReader nullLock = new FixtureReader();
        nullLock.clearLock();
        try {
            nullLock.skip(1L);
            return false;
        } catch (NullPointerException expected) {}

        FixtureReader constructor = new FixtureReader(true);
        return constructor.constructorSkipped() == 1L;
    }
}

final class FixtureReader extends Reader {
    private int position;
    private int reads;
    private boolean failReads;
    private boolean overRead;
    private boolean closed;
    private long constructorSkipped;
    private char[] chars = { '\uffff', '\ud800', 'z' };

    FixtureReader() {
        super();
    }

    FixtureReader(Object lock) {
        super(lock);
    }

    FixtureReader(Object lock, boolean fail) {
        super(lock);
        failReads = fail;
    }

    FixtureReader(Object lock, boolean fail, boolean overRead) {
        super(lock);
        failReads = fail;
        this.overRead = overRead;
    }

    FixtureReader(boolean skipInConstructor) throws IOException {
        super();
        if (skipInConstructor) {
            constructorSkipped = skip(1L);
        }
    }

    int readCalls() {
        return reads;
    }

    long constructorSkipped() {
        return constructorSkipped;
    }

    void clearLock() {
        lock = null;
    }

    boolean usesLock(Object expected) {
        return lock == expected;
    }

    public int read(char[] dest, int offset, int length) throws IOException {
        reads++;
        if (closed) {
            throw new IOException();
        }
        if (failReads) {
            throw new IOException();
        }
        if (overRead) {
            return length + 1;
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
