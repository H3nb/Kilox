// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.Writer;

public final class WriterProof {
    public static int idle() {
        return 1;
    }

    public static int run() throws IOException {
            FixtureWriter sink = new FixtureWriter();
            Writer writer = sink;
            if (!sink.usesLock(sink)) {
                return -1;
            }

            Object suppliedLock = new Object();
            FixtureWriter supplied = new FixtureWriter(suppliedLock);
            if (!supplied.usesLock(suppliedLock)) {
                return -2;
            }

            writer.write(0x11f041);
            char[] chars = { 'a', 'b', 'c' };
            writer.write(chars, 1, 2);
            writer.write(chars);
            writer.write("Q\000\ud800\uffffZ");
            writer.write("X\000\ud800\uffffY", 1, 3);
            if (sink.length() != 14 || sink.at(0) != 0xf041
                    || sink.at(1) != 'b' || sink.at(2) != 'c'
                    || sink.at(3) != 'a' || sink.at(4) != 'b' || sink.at(5) != 'c'
                    || sink.at(6) != 'Q' || sink.at(7) != 0 || sink.at(8) != 0xd800
                    || sink.at(9) != 0xffff || sink.at(10) != 'Z'
                    || sink.at(11) != 0 || sink.at(12) != 0xd800 || sink.at(13) != 0xffff) {
                return -3;
            }

            char[] full = { 'x' };
            try {
                writer.write((char[]) null);
                return -4;
            } catch (NullPointerException expected) {}
            try {
                writer.write((String) null);
                return -5;
            } catch (NullPointerException expected) {}
            try {
                writer.write("abc", 2, 2);
                return -6;
            } catch (IndexOutOfBoundsException expected) {}
            try {
                writer.write("abc", 0x7fffffff, 1);
                return -7;
            } catch (IndexOutOfBoundsException expected) {}
            try {
                writer.write(full, -1, 1);
                return -8;
            } catch (IndexOutOfBoundsException expected) {}
            try {
                writer.write((char[]) null, 0, 0);
                return -9;
            } catch (NullPointerException expected) {}

            writer.flush();
            writer.close();
            if (sink.flushCount() != 1 || sink.closeCount() != 1) {
                return -10;
            }

            IOException writeFailure = new IOException();
            sink.failWriteWith(writeFailure);
            try {
                writer.write(65);
                return -11;
            } catch (IOException actual) {
                if (actual != writeFailure) {
                    return -12;
                }
            }
            IOException flushFailure = new IOException();
            sink.failFlushWith(flushFailure);
            try {
                writer.flush();
                return -13;
            } catch (IOException actual) {
                if (actual != flushFailure) {
                    return -14;
                }
            }
            IOException closeFailure = new IOException();
            sink.failCloseWith(closeFailure);
            try {
                writer.close();
                return -15;
            } catch (IOException actual) {
                if (actual != closeFailure) {
                    return -16;
                }
            }

            FixtureWriter nullLock = new FixtureWriter();
            nullLock.clearLock();
            try {
                nullLock.write(new char[] { 'n' }, 0, 1);
                return -17;
            } catch (NullPointerException expected) {}
            return 42;
    }
}

final class FixtureWriter extends Writer {
    private char[] output = new char[32];
    private int length;
    private int flushes;
    private int closes;
    private IOException writeFailure;
    private IOException flushFailure;
    private IOException closeFailure;

    FixtureWriter() {
        super();
    }

    FixtureWriter(Object lock) {
        super(lock);
    }

    boolean usesLock(Object expected) {
        return lock == expected;
    }

    void clearLock() {
        lock = null;
    }

    int length() {
        return length;
    }

    int at(int index) {
        return output[index];
    }

    int flushCount() {
        return flushes;
    }

    int closeCount() {
        return closes;
    }

    void failWriteWith(IOException failure) {
        writeFailure = failure;
    }

    void failFlushWith(IOException failure) {
        flushFailure = failure;
    }

    void failCloseWith(IOException failure) {
        closeFailure = failure;
    }

    public void write(char[] chars, int offset, int count) throws IOException {
        if (chars == null) {
            throw new NullPointerException();
        }
        if (offset < 0 || count < 0 || count > chars.length - offset) {
            throw new IndexOutOfBoundsException();
        }
        if (writeFailure != null) {
            throw writeFailure;
        }
        synchronized (lock) {
            for (int index = 0; index < count; index++) {
                output[length++] = chars[offset + index];
            }
        }
    }

    public void flush() throws IOException {
        if (flushFailure != null) {
            throw flushFailure;
        }
        flushes++;
    }

    public void close() throws IOException {
        if (closeFailure != null) {
            throw closeFailure;
        }
        closes++;
    }
}
