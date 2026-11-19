// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.io.InputStream;

public final class DefaultInputProof extends InputStream {
    private int remaining;
    private boolean fail;

    public DefaultInputProof(int remaining, boolean fail) {
        this.remaining = remaining;
        this.fail = fail;
    }

    public int read() throws IOException {
        if (remaining > 0) {
            remaining -= 1;
            return 255;
        }
        if (fail) throw new IOException();
        return -1;
    }

    public static int answer() throws IOException {
        byte[] bytes = new byte[3];
        InputStream first = new DefaultInputProof(0, true);
        try {
            first.read(bytes, 0, 1);
            return -1;
        } catch (IOException expected) {
            if (bytes[0] != 0) return -2;
        }
        InputStream later = new DefaultInputProof(1, true);
        if (later.read(bytes, 1, 2) != 1 || bytes[1] != -1 || bytes[2] != 0) return -3;
        InputStream skipping = new DefaultInputProof(270, false);
        if (skipping.skip(-2L) != 0L || skipping.skip(260L) != 260L
                || skipping.skip(20L) != 10L || skipping.read() != -1) return -4;
        if (skipping.markSupported() || skipping.available() != 0) return -5;
        skipping.close();
        skipping.mark(1);
        try {
            skipping.reset();
            return -6;
        } catch (IOException expected) {
            return 42;
        }
    }
}
