// SPDX-License-Identifier: GPL-3.0-only

public final class StringBufferCapacityProof {
    private static String source;
    private static String saved;
    private static StringBuffer copied;
    private static StringBuffer zero;
    private static StringBuffer small;
    private static NullPointerException nullArgument;
    private static NegativeArraySizeException negativeCapacity;

    public static int answer() {
        source = "\u00e9\ud83d\ude00";
        copied = new StringBuffer(source);
        zero = new StringBuffer(0);
        small = new StringBuffer(3);
        saved = copied.toString();
        try {
            new StringBuffer((String) null);
            return -1;
        } catch (NullPointerException expected) {
            nullArgument = expected;
        }
        try {
            new StringBuffer(-1);
            return -2;
        } catch (NegativeArraySizeException expected) {
            negativeCapacity = expected;
        }
        return continueAfterCheckpoint();
    }

    private static int continueAfterCheckpoint() {
        if (copied.length() != 3 || copied.capacity() != 19
                || !saved.equals(source) || saved == source
                || zero.length() != 0 || zero.capacity() != 0
                || small.length() != 0 || small.capacity() != 3) return -3;
        zero.append('x');
        small.ensureCapacity(-1);
        small.ensureCapacity(3);
        if (zero.length() != 1 || zero.capacity() != 2 || small.capacity() != 3) return -4;
        small.ensureCapacity(4);
        if (small.capacity() != 8 || small.length() != 0) return -5;
        small.ensureCapacity(80);
        copied.append('!');
        if (small.capacity() != 80 || small.length() != 0
                || copied.length() != 4 || copied.capacity() != 19
                || !copied.toString().equals("\u00e9\ud83d\ude00!")
                || !saved.equals("\u00e9\ud83d\ude00")) return -6;
        return 42;
    }

    public static int observer() {
        return 0;
    }
}
