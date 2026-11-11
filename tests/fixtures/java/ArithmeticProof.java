// SPDX-License-Identifier: GPL-3.0-only
public final class ArithmeticProof {
    private static ArithmeticException caughtFault;
    private static int caughtBefore;
    private static int caughtAfter;
    private static int caughtLoop;
    private static int uncaughtBefore;

    public ArithmeticProof() {
    }

    private static int negateInt(int value) {
        return -value;
    }

    private static int divideInt(int dividend, int divisor) {
        return dividend / divisor;
    }

    private static int remainderInt(int dividend, int divisor) {
        return dividend % divisor;
    }

    private static long divideLong(long dividend, long divisor) {
        return dividend / divisor;
    }

    private static long remainderLong(long dividend, long divisor) {
        return dividend % divisor;
    }

    private static long multiplyLong(long left, long right) {
        return left * right;
    }

    private static int toCharValue(int value) {
        return (char) value;
    }

    private static int toShortValue(int value) {
        return (short) value;
    }

    private static int faultCase(int kind) {
        int zero = 0;
        try {
            if (kind == 0) return divideInt(7, zero);
            if (kind == 1) return (int) divideLong(7L, (long) zero);
            if (kind == 2) return remainderInt(7, zero);
            return (int) remainderLong(7L, (long) zero);
        } catch (ArithmeticException fault) {
            return 100 + kind;
        } catch (RuntimeException fault) {
            return 200 + kind;
        } catch (Exception fault) {
            return 300 + kind;
        }
    }

    public static int arithmetic() {
        int negative = -13;
        int positive = 13;
        int five = 5;
        int minusFive = -5;
        int minimum = -2147483648;
        long longMinimum = -9223372036854775808L;
        long longMaximum = 9223372036854775807L;

        if (negateInt(minimum) != minimum) return 1;
        if (divideInt(negative, five) != -2 || remainderInt(negative, five) != -3) return 2;
        if (divideInt(positive, minusFive) != -2 || remainderInt(positive, minusFive) != 3) return 3;
        if (divideInt(minimum, -1) != minimum || remainderInt(minimum, -1) != 0) return 4;

        if (divideLong(-13L, 5L) != -2L || remainderLong(-13L, 5L) != -3L) return 5;
        if (divideLong(13L, -5L) != -2L || remainderLong(13L, -5L) != 3L) return 6;
        if (divideLong(longMinimum, -1L) != longMinimum || remainderLong(longMinimum, -1L) != 0L) return 7;
        if (multiplyLong(longMaximum, 2L) != -2L) return 8;

        if (toCharValue(0x1234abcd) != 0xabcd) return 9;
        if (toCharValue(-1) != 65535) return 10;
        if (toShortValue(0x1234abcd) != -21555) return 11;
        if (toShortValue(-1) != -1) return 12;

        if (faultCase(0) != 100 || faultCase(1) != 101) return 13;
        if (faultCase(2) != 102 || faultCase(3) != 103) return 14;
        return 42;
    }

    private static int finishCaughtRoot() {
        int count = 0;
        while (count < 3) {
            caughtLoop = caughtLoop + 1;
            count++;
        }
        caughtAfter = caughtAfter + 7;
        return caughtAfter == 49 && caughtLoop == 3 ? 42 : -1;
    }

    public static int caughtRoot() {
        caughtFault = null;
        caughtBefore = 0;
        caughtAfter = 0;
        caughtLoop = 0;
        caughtBefore = 41;
        try {
            caughtAfter = divideInt(73, 0);
            return -1;
        } catch (ArithmeticException fault) {
            caughtFault = fault;
            caughtAfter = 42;
            return finishCaughtRoot();
        } catch (RuntimeException fault) {
            caughtAfter = 20;
            return -2;
        } catch (Exception fault) {
            caughtAfter = 30;
            return -3;
        }
    }

    public static int uncaughtRoot() {
        uncaughtBefore = 73;
        return divideInt(23, 0);
    }
}
