// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStreamReader;

public class InputStreamReaderSkipProof {
    public static int verify() {
        int mask = 0;
        try {
            byte[] utf8 = new byte[] { 0x41, (byte) 0xC3, (byte) 0xA9, 0x5A };
            InputStreamReader reader = new InputStreamReader(new ByteArrayInputStream(utf8), "UTF-8");

            if (!reader.markSupported()) {
                mask |= 1;
            }
            try {
                reader.mark(4);
            } catch (IOException expected) {
                mask |= 2;
            }
            try {
                reader.reset();
            } catch (IOException expected) {
                mask |= 4;
            }
            try {
                reader.skip(-1L);
            } catch (IllegalArgumentException expected) {
                mask |= 8;
            }
            if (reader.skip(0L) == 0L) {
                mask |= 16;
            }
            if (reader.skip(2L) == 2L && reader.read() == 'Z') {
                mask |= 32;
            }
            if (reader.skip(5L) == 0L) {
                mask |= 64;
            }
            reader.close();
            try {
                reader.skip(0L);
            } catch (IOException expected) {
                mask |= 128;
            }
        } catch (IOException unexpected) {
            return -1;
        }
        return mask;
    }

    public static int idle() {
        return 0;
    }
}
