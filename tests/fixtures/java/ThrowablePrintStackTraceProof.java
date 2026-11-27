// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;

public final class ThrowablePrintStackTraceProof {
    public static IOException retained;

    public static int answer() {
        try {
            raise();
            return -1;
        } catch (IOException error) {
            retained = error;
            error.printStackTrace();
            return 42;
        }
    }

    private static void raise() throws IOException {
        throw new IOException("broken");
    }
}
