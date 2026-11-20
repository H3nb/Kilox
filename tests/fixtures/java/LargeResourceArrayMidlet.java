// SPDX-License-Identifier: GPL-3.0-only
package assets;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.midlet.MIDlet;

public final class LargeResourceArrayMidlet extends MIDlet {
    private static final int RESOURCE_LENGTH = 1738360;
    static byte[] resourceBytes;
    static int phase;
    static int result;

    private static int expectedByte(int index) {
        return (index * 73 + (index >>> 8) * 11 + (index >>> 16) * 37) & 255;
    }

    protected void startApp() {
        try {
            InputStream input = this.getClass().getResourceAsStream("/assets/large.bin");
            if (input == null) {
                result = -1;
                phase = 2;
                return;
            }
            byte[] bytes = new byte[RESOURCE_LENGTH];
            int offset = 0;
            while (offset < RESOURCE_LENGTH) {
                int count = input.read(bytes, offset, RESOURCE_LENGTH - offset);
                if (count <= 0) {
                    result = -2;
                    phase = 2;
                    return;
                }
                offset += count;
            }
            if (input.available() != 0 || input.read() != -1) {
                result = -3;
                phase = 2;
                return;
            }
            resourceBytes = bytes;
            phase = 1;
            if ((bytes[0] & 255) != expectedByte(0) ||
                (bytes[1] & 255) != expectedByte(1) ||
                (bytes[65535] & 255) != expectedByte(65535) ||
                (bytes[RESOURCE_LENGTH - 1] & 255) != expectedByte(RESOURCE_LENGTH - 1)) {
                result = -4;
                phase = 2;
                return;
            }
            input.close();
            result = 42;
            phase = 2;
        } catch (IOException error) {
            result = -5;
            phase = 2;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
