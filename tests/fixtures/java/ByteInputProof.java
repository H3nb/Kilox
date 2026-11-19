// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;

public final class ByteInputProof extends ByteArrayInputStream {
    private static InputStream retained;

    public ByteInputProof(byte[] source) {
        super(source, 1, 3);
    }

    public static int answer() throws IOException {
        byte[] bytes = {1, -1, 3, 4, 5};
        ByteInputProof input = new ByteInputProof(bytes);
        if (input.buf != bytes || input.pos != 1 || input.mark != 0 || input.count != 4) {
            return -1;
        }
        input.reset();
        if (input.read() != 1 || input.skip(1L) != 1L) {
            return -2;
        }
        input.mark(0);
        bytes[2] = (byte) 231;
        retained = input;

        if (!retained.markSupported() || retained.available() != 2 || retained.read() != 231) {
            return -3;
        }
        retained.reset();
        byte[] destination = new byte[2];
        if (retained.read(destination) != 2 || destination[0] != (byte) 231
                || destination[1] != 4 || retained.read(destination, 0, 0) != -1
                || retained.read(new byte[0]) != 0) {
            return -4;
        }
        retained.close();
        retained.reset();
        if (retained.read(bytes, 3, 2) != 2 || bytes[3] != (byte) 231 || bytes[4] != 4) {
            return -5;
        }
        retained.reset();
        if (retained.skip(-1L) != 0L || retained.skip(4294967296L) != 2L || retained.read() != -1) {
            return -6;
        }
        try {
            retained.read(destination, 1, 2);
            return -7;
        } catch (IndexOutOfBoundsException expected) {
            if (retained.available() != 0) return -8;
        }
        try {
            new ByteArrayInputStream(bytes, Integer.MAX_VALUE, 1);
            return -9;
        } catch (IndexOutOfBoundsException expected) {
            return new ByteArrayInputStream(bytes).read() == 1 ? 42 : -10;
        }
    }

    public static int observer() {
        return 17;
    }
}
