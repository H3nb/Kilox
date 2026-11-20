// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;

public final class InputStreamReaderProof {
    public static int idle() {
        return 1;
    }

    public static int run() {
        try {
            return exercise();
        } catch (IOException unexpected) {
            return -100;
        }
    }

    private static int exercise() throws IOException {
        try {
            new InputStreamReader((InputStream) null);
            return -1;
        } catch (NullPointerException expected) {}

        CountingInput input = new CountingInput(false);
        InputStreamReader converted = new InputStreamReader(input);
        Reader reader = converted;
        char[] chars = new char[5];
        if (!reader.ready() || reader.read(chars, 1, 0) != 0 || input.calls() != 0) {
            return -2;
        }
        try {
            reader.read(chars, -1, 1);
            return -3;
        } catch (IndexOutOfBoundsException expected) {}
        try {
            reader.read(chars, 4, 2);
            return -4;
        } catch (IndexOutOfBoundsException expected) {}
        try {
            reader.read(null, 0, 0);
            return -5;
        } catch (NullPointerException expected) {}
        if (reader.read(chars, 1, 2) != 2 || chars[1] != 0 || chars[2] != 0x80
                || reader.read() != 0xff || reader.read() != -1 || reader.ready()
                || input.calls() != 4) {
            return -6;
        }
        reader.close();
        reader.close();
        if (input.closeCalls() != 1) {
            return -7;
        }
        try {
            reader.read();
            return -8;
        } catch (IOException expected) {}
        try {
            reader.ready();
            return -13;
        } catch (IOException expected) {}
        if (input.calls() != 4) {
            return -9;
        }

        CountingInput failing = new CountingInput(true);
        Reader partial = new InputStreamReader(failing);
        char[] prefix = new char[2];
        if (partial.read(prefix, 0, 2) != 1 || prefix[0] != 'A') {
            return -10;
        }
        try {
            partial.read();
            return -11;
        } catch (IOException expected) {}
        partial.close();
        return failing.closeCalls() == 1 ? 42 : -12;
    }
}

final class CountingInput extends InputStream {
    private int position;
    private int readCalls;
    private int closeCalls;
    private boolean closed;
    private final boolean failAfterOne;

    CountingInput(boolean failAfterOne) {
        this.failAfterOne = failAfterOne;
    }

    int calls() {
        return readCalls;
    }

    int closeCalls() {
        return closeCalls;
    }

    public int read() throws IOException {
        readCalls++;
        if (closed || failAfterOne && position == 1) {
            throw new IOException();
        }
        if (position == 3) {
            return -1;
        }
        int value;
        if (failAfterOne) {
            value = 'A';
        } else if (position == 0) {
            value = 0;
        } else if (position == 1) {
            value = 0x80;
        } else {
            value = 0xff;
        }
        position++;
        return value;
    }

    public int available() {
        if (closed || position == 3) {
            return 0;
        }
        return 3 - position;
    }

    public void close() {
        closeCalls++;
        closed = true;
    }
}
