// SPDX-License-Identifier: GPL-3.0-only
package assets;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.midlet.MIDlet;

public final class ResourceMidlet extends MIDlet implements Runnable {
    private static final int LARGE_LENGTH = 1738360;
    static int phase;
    static int result;
    static int largePhase;
    static int largeResult;
    static Class retainedType;
    static InputStream retained;
    static InputStream independent;

    protected void startApp() {
        try {
            retainedType = this.getClass();
            Class object = Class.forName("java.lang.Object");
            Class runnable = Class.forName("java.lang.Runnable");
            Class bytes = new byte[0].getClass();
            if (retainedType != Class.forName("assets.ResourceMidlet") ||
                retainedType != super.getClass() ||
                !"assets.ResourceMidlet".equals(retainedType.getName()) ||
                !"interface java.lang.Runnable".equals(runnable.toString()) ||
                !runnable.isInterface() || retainedType.isInterface() ||
                !bytes.isArray() || !"[B".equals(bytes.getName()) ||
                !"[Lassets.ResourceMidlet;".equals(new ResourceMidlet[0].getClass().getName()) ||
                !object.isAssignableFrom(retainedType) || !runnable.isInstance(this) ||
                runnable.isInstance(null) || bytes.isInstance(this)) {
                result = -1;
                return;
            }
            try {
                Class.forName("assets.Missing");
                result = -2;
                return;
            } catch (ClassNotFoundException expected) {}
            try {
                retainedType.getResourceAsStream(null);
                result = -3;
                return;
            } catch (NullPointerException expected) {}

            if (retainedType.getResourceAsStream("/assets/ResourceMidlet.class") != null ||
                retainedType.getResourceAsStream("../../root.bin") != null ||
                retainedType.getResourceAsStream("Data.bin") != null ||
                retainedType.getResourceAsStream("absent.bin") != null ||
                retainedType.getResourceAsStream("../root.bin").read() != 41 ||
                retainedType.getResourceAsStream("/META-INF/MANIFEST.MF").read() != 'M' ||
                new ResourceMidlet[0].getClass().getResourceAsStream("data.bin").read() != 2) {
                result = -4;
                return;
            }
            retained = retainedType.getResourceAsStream("nested/.././data.bin");
            independent = retainedType.getResourceAsStream("/assets/data.bin");
            if (retained == independent || retained.read() != 2) {
                result = -5;
                return;
            }
            retained.mark(3);
            phase = 1;
            if (retainedType != this.getClass() || retained.read() != 5 ||
                independent.read() != 2 || retained.skip(1L) != 1L ||
                retained.read() != -1) {
                result = -6;
                return;
            }
            retained.reset();
            result = retained.read() + retained.read() + independent.read();
            retained.close();
            independent.close();
            phase = 2;
            verifyLargeResource();
        } catch (IOException error) {
            result = -7;
        } catch (ClassNotFoundException error) {
            result = -8;
        }
    }

    private static int largeByte(int index) {
        return (index * 73 + (index >>> 8) * 11 + (index >>> 16) * 37) & 255;
    }

    private void verifyLargeResource() throws IOException {
        InputStream first = retainedType.getResourceAsStream("/assets/large.bin");
        if (first == null) {
            largePhase = 2;
            return;
        }
        InputStream second = retainedType.getResourceAsStream("large.bin");
        if (first == second || first.available() != LARGE_LENGTH ||
            second.available() != LARGE_LENGTH || first.read() != largeByte(0)) {
            largeResult = -1;
            largePhase = 2;
            return;
        }

        byte[] window = new byte[12];
        for (int i = 0; i < window.length; i++) {
            window[i] = (byte) 99;
        }
        if (first.read(window, 2, 8) != 8 || window[0] != 99 ||
            window[1] != 99 || window[10] != 99 || window[11] != 99) {
            largeResult = -2;
            largePhase = 2;
            return;
        }
        for (int i = 0; i < 8; i++) {
            if ((window[i + 2] & 255) != largeByte(i + 1)) {
                largeResult = -3;
                largePhase = 2;
                return;
            }
        }
        if (first.available() != LARGE_LENGTH - 9 || second.read() != largeByte(0) ||
            second.available() != LARGE_LENGTH - 1 || first.skip(-1L) != 0L ||
            !first.markSupported()) {
            largeResult = -4;
            largePhase = 2;
            return;
        }

        first.mark(2);
        if (first.read() != largeByte(9) || first.read() != largeByte(10) ||
            first.read() != largeByte(11) || first.available() != LARGE_LENGTH - 12) {
            largeResult = -5;
            largePhase = 2;
            return;
        }
        largePhase = 1;

        if (first.read() != largeByte(12) || first.available() != LARGE_LENGTH - 13) {
            largeResult = -6;
            largePhase = 2;
            return;
        }
        first.reset();
        if (first.available() != LARGE_LENGTH - 9 || first.read() != largeByte(9) ||
            first.read() != largeByte(10)) {
            largeResult = -7;
            largePhase = 2;
            return;
        }
        first.close();
        if (first.read() != largeByte(11) ||
            first.skip(Long.MAX_VALUE) != LARGE_LENGTH - 12L ||
            first.available() != 0 || first.read() != -1 ||
            second.available() != LARGE_LENGTH - 1 || second.read() != largeByte(1) ||
            second.skip(Long.MAX_VALUE) != LARGE_LENGTH - 2L ||
            second.available() != 0 || second.read() != -1) {
            largeResult = -8;
            largePhase = 2;
            return;
        }
        second.close();
        largeResult = 42;
        largePhase = 2;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
    public void run() {}
}
