// SPDX-License-Identifier: GPL-3.0-only

public final class StringBufferCapacityProof {
    private static String source;
    private static String saved;
    private static StringBuffer copied;
    private static StringBuffer zero;
    private static StringBuffer small;
    private static StringBuffer inserted;
    private static NullPointerException nullArgument;
    private static NegativeArraySizeException negativeCapacity;
    private static IndexOutOfBoundsException invalidInsertion;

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
        inserted = new StringBuffer(2);
        if (inserted.insert(0, "xy") != inserted || inserted.capacity() != 2) return -7;
        if (inserted.insert(1, source) != inserted || inserted.capacity() != 6) return -8;
        inserted.insert(2, "");
        inserted.insert(inserted.length(), (String) null);
        try {
            inserted.insert(-1, (String) null);
            return -9;
        } catch (IndexOutOfBoundsException expected) {
            invalidInsertion = expected;
        }
        try {
            inserted.insert(inserted.length() + 1, "");
            return -10;
        } catch (StringIndexOutOfBoundsException expected) {
            // Even an empty source requires a valid offset.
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
        if (inserted.capacity() != 14 || inserted.length() != 9
                || !inserted.toString().equals("x\u00e9\ud83d\ude00ynull")) return -11;
        return 42;
    }

    public static int observer() {
        return 0;
    }
}
