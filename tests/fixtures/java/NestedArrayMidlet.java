// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class NestedArrayMidlet extends MIDlet {
    private short[][] matrix;
    private byte[][][] cube;
    private Object opaque;
    static int stage;

    protected void startApp() {
        // Leave just two free object slots before allocating the three matrix objects.
        for (int i = 0; i < 61; i++) {
            byte[] temporary = new byte[1];
            temporary[0] = (byte)i;
        }

        matrix = new short[2][3];
        matrix[0][1] = -32768;
        System.arraycopy(matrix, 0, matrix, 1, 1);
        cube = new byte[2][][];
        cube[1] = (new byte[1][1][])[0];
        if (cube[1][0] != null) return;
        cube[1][0] = new byte[2];
        cube[1][0][1] = -7;
        opaque = new boolean[1][1];

        Object[][] strings = new String[1][1];
        try {
            strings[0] = new Object[1];
            return;
        } catch (ArrayStoreException expected) {
        }

        int negative = -1;
        try {
            Object unused = new short[0][negative];
            return;
        } catch (NegativeArraySizeException expected) {
            stage = 1;
            if (expected == null) return;
        }
        if (verify(matrix, cube)) stage = 2;
    }

    private static boolean verify(short[][] values, byte[][][] bytes) {
        return values.length == 2 && values[0] == values[1] && values[1][1] == -32768
            && bytes[0] == null && bytes[1][0][0] == 0 && bytes[1][0][1] == -7;
    }

    protected void pauseApp() {
        Object root = matrix;
        short[][] restored = (short[][]) root;
        restored[1][0] = -1234;
        if (matrix[0][0] == -1234 && verify(restored, cube)) stage = 3;
    }

    protected void destroyApp(boolean unconditional) {}
}
