// SPDX-License-Identifier: GPL-3.0-only

public final class BoxedLongProof {
    private static Object payload;
    private static Long[] aliases;
    private static NumberFormatException fault;

    private static boolean invalid(String value, int radix) {
        try {
            Long.parseLong(value, radix);
        } catch (NumberFormatException expected) {
            fault = expected;
            return true;
        }
        return false;
    }

    public static int parseOnly() {
        return invalid("invalid", 10) ? completed() : -1;
    }

    public static int answer() {
        Long minimum = new Long(-9223372036854775808L);
        payload = minimum;
        aliases = new Long[2];
        aliases[0] = minimum;
        aliases[1] = new Long(minimum.longValue());
        if (!invalid(null, 10) || !invalid("+1", 10) || !invalid("-", 10)
                || !invalid("9223372036854775808", 10)
                || !invalid("-9223372036854775809", 10)
                || !invalid("2", 2) || !invalid("1", 37)) {
            return -1;
        }
        return verify();
    }

    private static int verify() {
        Long minimum = (Long) payload;
        if (minimum != aliases[0] || minimum == aliases[1] || !minimum.equals(aliases[1])
                || minimum.equals(null) || minimum.equals("not a Long")
                || minimum.longValue() != -9223372036854775808L
                || minimum.hashCode() != -2147483648
                || minimum.floatValue() != -9223372036854775808.0f
                || new Long(9223372036854775807L).doubleValue() != 9223372036854775808.0
                || !minimum.toString().equals("-9223372036854775808")
                || !Long.toString(9223372036854775807L).equals("9223372036854775807")
                || !Long.toString(-255L, 16).equals("-ff")
                || !Long.toString(36L, 1).equals("36")
                || Long.parseLong("-9223372036854775808") != -9223372036854775808L
                || Long.parseLong("7FFFFFFFFFFFFFFF", 16) != 9223372036854775807L
                || Long.parseLong("L", 36) != 21L
                || Long.parseLong("-0") != 0L
                || fault == null) {
            return -2;
        }
        try {
            Long missing = null;
            missing.longValue();
        } catch (NullPointerException expected) {
            return completed();
        }
        return -3;
    }

    private static int completed() {
        return 42;
    }
}
