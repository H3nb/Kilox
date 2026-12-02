// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.DirectUtils;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class AllocationRecoveryMidlet extends MIDlet {
    static int results;
    static byte[] survived;
    static Object[] retained;
    static Image image;
    static OutOfMemoryError saved;

    protected void startApp() {
        byte[] released = new byte[6000];
        released[0] = 1;
        released = null;

        // The caller's pending arguments must survive the allocation safepoint.
        survived = keep(new byte[] { 42 }, new byte[6000]);
        if (survived[0] == 42) results |= 1;

        try {
            int[] tooLarge = new int[3000];
            results = tooLarge.length;
        } catch (OutOfMemoryError exhausted) {
            saved = exhausted;
            results |= 2;
        }
        try {
            int[][] tooLarge = new int[2][3000];
            results = tooLarge.length;
        } catch (VirtualMachineError exhausted) {
            if (saved == exhausted) results |= 4;
        }
        try {
            int[][] negative = new int[0][-1];
            results = negative.length;
        } catch (NegativeArraySizeException expected) {
            results |= 8;
        }
        try {
            image = DirectUtils.createImage(24, 24, 0xff123456);
        } catch (Error exhausted) {
            if (saved == exhausted) results |= 16;
        }
        image = DirectUtils.createImage(2, 2, 0xff123456);

        retained = new Object[40];
        try {
            for (int i = 0; i < retained.length; i++) retained[i] = new Object();
        } catch (OutOfMemoryError exhausted) {
            if (saved == exhausted && retained[0] != null) results |= 32;
        }
        retained = null;
        retained = new Object[] { new Object() };
        if (retained[0] != null && survived[0] == 42) results |= 64;
        Runtime memory = Runtime.getRuntime();
        long free = memory.freeMemory();
        if (free >= 0L && free <= memory.totalMemory()) results |= 128;
    }

    private static byte[] keep(byte[] first, byte[] second) {
        return second.length == 6000 ? first : second;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
