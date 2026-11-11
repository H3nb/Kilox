// SPDX-License-Identifier: GPL-3.0-only
public final class BitwiseProof {
    private static int intSeed;
    private static int intOther;
    private static long longSeed;
    private static long longOther;

    private static long checkpointLong;
    private static long checkpointResult;
    private static int checkpointState;

    public BitwiseProof() {
    }

    public static int intAnd(int left, int right) {
        return left & right;
    }

    public static int intOr(int left, int right) {
        return left | right;
    }

    public static int intXor(int left, int right) {
        return left ^ right;
    }

    public static int intLeft(int value, int distance) {
        return value << distance;
    }

    public static int intRight(int value, int distance) {
        return value >> distance;
    }

    public static int intUnsigned(int value, int distance) {
        return value >>> distance;
    }

    public static long longAnd(long left, long right) {
        return left & right;
    }

    public static long longOr(long left, long right) {
        return left | right;
    }

    public static long longXor(long left, long right) {
        return left ^ right;
    }

    public static long longLeft(long value, int distance) {
        return value << distance;
    }

    public static long longRight(long value, int distance) {
        return value >> distance;
    }

    public static long longUnsigned(long value, int distance) {
        return value >>> distance;
    }

    public static int intCheck() {
        intSeed = 0x89abcdef;
        intOther = 0x0ff00ff0;
        int value = intSeed;
        int other = intOther;

        if (intAnd(value, other) != 0x09a00de0 || intAnd(value, 0) != 0) return 1;
        if (intOr(value, other) != 0x8ffbcfff || intXor(value, other) != 0x865bc21f) return 2;
        if (intXor(value, -1) != 0x76543210) return 3;

        if (intLeft(3, 0) != 3 || intLeft(1, 31) != 0x80000000) return 4;
        if (intLeft(1, 32) != 1 || intLeft(1, 33) != 2) return 5;
        if (intLeft(1, -1) != 0x80000000 || intLeft(1, 63) != 0x80000000) return 6;
        if (intLeft(1, 64) != 1 || intLeft(1, 65) != 2 || intLeft(1, 0x40000021) != 2) return 7;

        if (intRight(-13, 0) != -13 || intRight(-13, 31) != -1 || intRight(-13, 33) != -7) return 8;
        if (intUnsigned(value, 1) != 0x44d5e6f7 || intUnsigned(value, 31) != 1) return 9;
        if (intUnsigned(value, 32) != value || intUnsigned(value, -1) != 1) return 10;
        if ((long) intRight(-8, 1) != -4L || (long) intUnsigned(-8, 1) != 2147483644L) return 11;
        return 42;
    }

    public static int longCheck() {
        longSeed = 0x8123456789abcdefL;
        longOther = 0x00ff00ff00ff00ffL;
        long value = longSeed;
        long other = longOther;

        if (longAnd(value, other) != 0x0023006700ab00efL || longAnd(value, 0L) != 0L) return 1;
        if (longOr(value, other) != 0x81ff45ff89ffcdffL || longXor(value, other) != 0x81dc45988954cd10L) return 2;
        if (longXor(value, -1L) != 0x7edcba9876543210L) return 3;

        if (longLeft(3L, 0) != 3L || longLeft(1L, 31) != 0x0000000080000000L) return 4;
        if (longLeft(1L, 32) != 0x0000000100000000L || longLeft(1L, 33) != 0x0000000200000000L) return 5;
        if (longLeft(1L, 63) != 0x8000000000000000L || longLeft(3L, 64) != 3L) return 6;
        if (longLeft(3L, 65) != 6L || longLeft(1L, -1) != 0x8000000000000000L) return 7;
        if (longLeft(3L, 0x40000041) != 6L) return 8;

        if (longRight(-13L, 0) != -13L || longRight(0x8000000000000000L, 1) != 0xc000000000000000L) return 9;
        if (longRight(0x8000000000000000L, 63) != -1L || longRight(0x8000000000000000L, 64) != 0x8000000000000000L) return 10;
        if (longRight(-13L, 65) != -7L || longUnsigned(0x8000000000000000L, 1) != 0x4000000000000000L) return 11;
        if (longUnsigned(0x8000000000000000L, 33) != 0x0000000040000000L || longUnsigned(0x8000000000000000L, 63) != 1L) return 12;
        if (longUnsigned(0x8000000000000000L, 64) != 0x8000000000000000L || longUnsigned(-1L, -1) != 1L) return 13;
        if (longUnsigned(0x8000000000000000L, 0x40000041) != 0x4000000000000000L) return 14;
        return 42;
    }

    private static long checkpointHelper(long value, int distance) {
        checkpointState += 7;
        int count = 0;
        while (count < 40) {
            count++;
        }
        return longXor(longLeft(value, distance), 15L);
    }

    public static int checkpointRoot() {
        checkpointLong = 0x1122334455667788L;
        checkpointResult = 0L;
        checkpointState = 3;
        checkpointResult = checkpointLong + checkpointHelper(1L, 3);
        return checkpointResult == 0x112233445566778fL && checkpointState == 10 ? 42 : -1;
    }
}
