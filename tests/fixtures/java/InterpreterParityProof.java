// SPDX-License-Identifier: GPL-3.0-only
public final class InterpreterParityProof {
    public static long[] results;
    public static int exceptions;
    public static int progress;

    public static int numeric() {
        results = new long[32];
        ints(0x80000000, -1, 65);
        longs(0x8000000000000000L, -1L, 129);
        conversions(Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY, 0x1p65f,
                Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, -0x1p80, -7.25);
        compare(Float.NaN, Double.NaN, Long.MIN_VALUE, Long.MAX_VALUE);
        results[26] = dense(2);
        results[27] = sparse(-1000);
        results[28] = sparse(99);
        return 42;
    }

    private static void ints(int min, int negative, int shift) {
        results[0] = min / negative;
        results[1] = min % negative;
        results[2] = negative << shift;
        results[3] = min >> shift;
        results[4] = min >>> shift;
        results[5] = (byte) (min | 0x80) + (short) min + (char) negative;
        results[6] = min - 1;
    }

    private static void longs(long min, long negative, int shift) {
        results[7] = min / negative;
        results[8] = min % negative;
        results[9] = negative << shift;
        results[10] = min >> shift;
        results[11] = min >>> shift;
        results[12] = min - 1;
        results[13] = (int) min;
        results[29] = Float.floatToIntBits((float) (min - 1));
        results[30] = Double.doubleToLongBits((double) (min - 1));
    }

    private static void conversions(float fnan, float fpos, float fneg, float flarge,
            double dnan, double dpos, double dneg, double dlarge, double finite) {
        results[14] = (int) fnan;
        results[15] = (long) dnan;
        results[16] = (int) fpos;
        results[17] = (long) fneg;
        results[18] = (long) dpos;
        results[19] = (int) dneg;
        results[20] = (long) flarge;
        results[21] = (int) dlarge;
        results[22] = Double.doubleToLongBits((double) (float) finite);
        results[31] = (int) finite;
    }

    private static void compare(float f, double d, long lo, long hi) {
        results[23] = (f < 0f ? 1 : 0) + (f > 0f ? 2 : 0) + (f != 0f ? 4 : 0);
        results[24] = (d < 0d ? 1 : 0) + (d > 0d ? 2 : 0) + (d != 0d ? 4 : 0);
        results[25] = lo < hi ? 1 : -1;
    }

    private static int dense(int input) {
        switch (input) {
            case 1: return 11;
            case 2: return 12;
            case 3: return 13;
            default: return -1;
        }
    }

    private static int sparse(int input) {
        switch (input) {
            case -1000: return 20;
            case 3000: return 21;
            default: return -1;
        }
    }

    public static int faults() {
        int[] array = new int[1];
        int total = 0;
        try { total += divide(7, 0); } catch (ArithmeticException expected) { exceptions |= 1; }
        try { total += (int) remainder(7L, 0L); } catch (ArithmeticException expected) { exceptions |= 2; }
        try { total += read(null, 0); } catch (NullPointerException expected) { exceptions |= 4; }
        try { total += read(array, 1); } catch (ArrayIndexOutOfBoundsException expected) { exceptions |= 8; }
        try { total += (int) divideLong(7L, 0L); } catch (ArithmeticException expected) { exceptions |= 16; }
        try { total += remainderInt(7, 0); } catch (ArithmeticException expected) { exceptions |= 32; }
        for (int i = 0; i < 200; i++) {
            array = new int[1];
            array[0] = i;
            total += read(array, 0);
        }
        return total;
    }

    private static int divide(int a, int b) { return a / b; }
    private static long divideLong(long a, long b) { return a / b; }
    private static int remainderInt(int a, int b) { return a % b; }
    private static long remainder(long a, long b) { return a % b; }
    private static int read(int[] array, int index) { return array[index]; }

    public static int slices() {
        for (int i = 0; i < 20000; i++) {
            progress = (progress + i) ^ (i >>> 1);
        }
        return progress;
    }
}
