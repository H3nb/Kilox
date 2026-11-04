/* SPDX-License-Identifier: GPL-3.0-only */
public final class LongValueProof {
    private static long staticValue;
    private static LongValueProof shared;
    private long payload;

    public LongValueProof() {
    }

    private static long identity(long value) {
        return value;
    }

    private static long oddSlot(int marker, long value) {
        return value + (long) marker;
    }

    private static long mixed(int marker, LongValueProof object, long value) {
        return value + (long) marker + object.payload;
    }

    private static int lowInt(long value) {
        return (int) value;
    }

    private static int dropLong() {
        identity(5L);
        return 7;
    }

    private static long assigned() {
        long value = 0L;
        return value = identity(value + 9L);
    }

    private static int compare(long left, long right) {
        return left < right ? -1 : left == right ? 0 : 1;
    }

    public static int arithmetic() {
        long maximum = 9223372036854775807L;
        long minimum = -9223372036854775808L;
        if (maximum + 1L != minimum) return 1;
        if (-minimum != minimum) return 2;
        if (maximum - minimum != -1L) return 3;
        if (identity(minimum) != minimum) return 4;
        if (oddSlot(7, 10L) != 17L) return 5;
        if (oddSlot(-7, 10L) != 3L) return 12;

        LongValueProof object = new LongValueProof();
        object.payload = 3L;
        if (mixed(2, object, 5L) != 10L) return 6;
        if (lowInt(0x1122334455667788L) != lowInt(0x55667788L)) return 7;
        if (compare(minimum, maximum) >= 0) return 8;
        if (compare(maximum, minimum) <= 0) return 9;
        if (dropLong() != 7) return 10;
        if (assigned() != 9L) return 11;
        return 42;
    }

    private static long checkpointHold(long argument) {
        long saved = argument;
        int count = 0;
        while (count < 40) {
            count++;
        }
        return saved;
    }

    public static int checkpointRoot() {
        LongValueProof object = new LongValueProof();
        object.payload = 0x1122334455667788L;
        shared = object;
        if (shared == null) return -1;
        staticValue = 7L;
        long local = object.payload;
        return (int) (local + checkpointHold(staticValue));
    }

}
