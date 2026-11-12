// SPDX-License-Identifier: GPL-3.0-only
public final class CharArrayProof {
    private static char[] retained;
    private static char[] copied;

    private CharArrayProof() {
        super();
    }

    private static int readAt(char[] units, int index) {
        return units[index];
    }

    private static void writeAt(char[] units, int index, int value) {
        units[index] = (char) value;
    }

    public static int aliasAndCopy() {
        char[] source = new char[4];
        if (source[0] != 0 || source[1] != 0 || source[2] != 0 || source[3] != 0) {
            return -1;
        }
        writeAt(source, 1, -1);
        writeAt(source, 2, -10240);
        writeAt(source, 3, -8193);
        retained = source;
        char[] alias = retained;
        copied = new char[4];
        System.arraycopy(alias, 0, copied, 0, 4);
        writeAt(alias, 1, 4660);
        if (alias != retained || alias == copied || readAt(retained, 0) != 0
                || readAt(retained, 1) != 4660 || readAt(copied, 1) != 65535
                || readAt(retained, 2) != 55296 || readAt(retained, 3) != 57343) {
            return -2;
        }
        return readAt(retained, 0) + readAt(retained, 1)
                + readAt(retained, 2) + readAt(retained, 3)
                + readAt(copied, 0) + readAt(copied, 1)
                + readAt(copied, 2) + readAt(copied, 3);
    }

    public static int overlappingCopy() {
        char[] units = new char[4];
        writeAt(units, 0, 1);
        writeAt(units, 1, 2);
        writeAt(units, 2, 3);
        writeAt(units, 3, 4);
        System.arraycopy(units, 0, units, 1, 3);
        System.arraycopy(units, 1, units, 0, 3);
        if (readAt(units, 0) != 1 || readAt(units, 1) != 2
                || readAt(units, 2) != 3 || readAt(units, 3) != 3) {
            return -1;
        }
        return 42;
    }

    private static int copyFailure(Object source, int sourceOffset,
            Object destination, int destinationOffset, int length) {
        try {
            System.arraycopy(source, sourceOffset, destination, destinationOffset, length);
            return 0;
        } catch (ArrayStoreException error) {
            return 1;
        } catch (IndexOutOfBoundsException error) {
            return 2;
        }
    }

    public static int copyFailuresAreAtomic() {
        char[] destination = new char[3];
        writeAt(destination, 0, 7);
        writeAt(destination, 1, 8);
        writeAt(destination, 2, 9);
        int[] wrongKind = new int[1];
        if (copyFailure(wrongKind, 0, destination, 0, 1) != 1) {
            return -1;
        }
        if (readAt(destination, 0) != 7 || readAt(destination, 1) != 8
                || readAt(destination, 2) != 9) {
            return -2;
        }
        char[] source = new char[2];
        writeAt(source, 0, 3);
        writeAt(source, 1, 4);
        if (copyFailure(source, 0, destination, 2, 2) != 2) {
            return -3;
        }
        if (readAt(destination, 0) != 7 || readAt(destination, 1) != 8
                || readAt(destination, 2) != 9) {
            return -4;
        }
        return 42;
    }

    private static char[] large(int iteration) {
        char[] units = new char[1048576];
        writeAt(units, 0, iteration);
        return units;
    }

    public static int payloadPressure() {
        copied = null;
        retained = null;
        retained = large(0);
        retained = large(1);
        retained = large(2);
        retained = large(3);
        copied = retained;
        return readAt(retained, 0) + retained.length;
    }

    public static int nullCharLoad() {
        char[] absent = null;
        return readAt(absent, 0);
    }

    public static int nullCharStore() {
        char[] absent = null;
        writeAt(absent, 0, 1);
        return 0;
    }

    public static int negativeCharLoad() {
        return readAt(new char[1], -1);
    }

    public static int upperCharStore() {
        writeAt(new char[1], 1, 1);
        return 0;
    }
}
