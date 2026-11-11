// SPDX-License-Identifier: GPL-3.0-only
// Original primitive-array scenarios for the bounded guest interpreter.
public final class PrimitiveArrayProof {
    private static int[] savedInts;
    private static int[] savedDefaultInts;
    private static byte[] savedBytes;
    private static PrimitiveArrayProof savedHolder;
    private int[] instanceInts;

    public PrimitiveArrayProof() {
        super();
    }

    private static int[] newInts(int length) {
        return new int[length];
    }

    private static byte[] newBytes(int length) {
        return new byte[length];
    }

    private static int[] sameInts(int[] values) {
        return values;
    }

    private static byte[] sameBytes(byte[] values) {
        return values;
    }

    private static int[] nullInts() {
        return null;
    }

    private static byte[] nullBytes() {
        return null;
    }

    private static int readOutOfBounds(int[] values) {
        return values[2];
    }

    private static int afterCaughtFault(int[] values) {
        int count = 0;
        while (count < 20) {
            count++;
        }
        values[1] = 1;
        return values[0] + values[1];
    }

    private static int square(int side) {
        return side * side;
    }

    public static int aliasesAndFields() {
        int[] first = newInts(2);
        int[] alias = sameInts(first);
        alias[0] = 41;
        savedInts = alias;

        PrimitiveArrayProof holder = new PrimitiveArrayProof();
        holder.instanceInts = sameInts(savedInts);
        savedHolder = holder;
        return holder.instanceInts[0] + savedInts[0];
    }

    public static int zeroLengthAndDefaults() {
        int[] empty = newInts(0);
        int[] defaults = newInts(1);
        byte[] byteDefaults = newBytes(1);
        savedInts = empty;
        savedDefaultInts = defaults;
        savedBytes = byteDefaults;
        return empty.length + defaults[0] + byteDefaults[0];
    }

    public static int byteAlias() {
        byte[] first = newBytes(2);
        byte[] alias = sameBytes(first);
        alias[0] = (byte) 255;
        savedBytes = alias;
        return first[0];
    }

    public static int byteNarrowing() {
        byte[] values = newBytes(3);
        values[0] = (byte) 128;
        values[1] = (byte) 257;
        values[2] = (byte) -129;
        savedBytes = values;
        return values[0] + values[1] + values[2];
    }

    public static int intToSignedByte() {
        int[] values = newInts(1);
        values[0] = 257;
        return (byte) values[0];
    }

    public static int intWrapping() {
        int value = -32768;
        value = value * value;
        value += value;
        value -= 1;
        int[] values = newInts(1);
        values[0] = value;
        savedInts = values;
        return values[0] + 1;
    }

    public static int pixelBuffer() {
        int width = 240;
        int height = 320;
        int length = width * height;
        int[] pixels = newInts(length);
        pixels[length - 1] = 42;
        savedInts = pixels;
        return pixels.length + pixels[length - 1];
    }

    public static int caughtNullLoad() {
        int[] values = nullInts();
        try {
            return values[0];
        } catch (NullPointerException error) {
            return 71;
        }
    }

    public static int caughtNullLength() {
        byte[] values = nullBytes();
        try {
            return values.length;
        } catch (RuntimeException error) {
            return 72;
        }
    }

    public static int caughtArrayBounds() {
        int[] values = newInts(1);
        try {
            return values[1];
        } catch (ArrayIndexOutOfBoundsException error) {
            return 81;
        } catch (IndexOutOfBoundsException error) {
            return 82;
        } catch (RuntimeException error) {
            return 83;
        }
    }

    public static int caughtBoundsSuperclass() {
        byte[] values = newBytes(1);
        try {
            return values[-1];
        } catch (IndexOutOfBoundsException error) {
            return 84;
        }
    }

    public static int caughtNegativeSize() {
        try {
            int[] values = newInts(-1);
            return values.length;
        } catch (NegativeArraySizeException error) {
            return 91;
        } catch (RuntimeException error) {
            return 92;
        }
    }

    public static int checkpointBeforeArrayFault() {
        int[] values = newInts(2);
        values[0] = 41;
        savedInts = values;
        try {
            return readOutOfBounds(values);
        } catch (ArrayIndexOutOfBoundsException error) {
            return afterCaughtFault(values);
        }
    }

    public static int perArrayLimit() {
        int length = square(1024) + 1;
        return newInts(length).length;
    }

    public static int maximumArray() {
        int length = square(1024);
        savedInts = newInts(length);
        return savedInts.length;
    }

    public static int aggregateLimit() {
        int length = square(1024);
        savedInts = newInts(length);
        return newInts(1).length;
    }

    public static int checkpointArray() {
        int[] values = newInts(2);
        values[0] = 41;
        savedInts = values;
        int count = 0;
        while (count < 20) {
            count++;
        }
        values[1] = 1;
        return values[0] + values[1];
    }
}
