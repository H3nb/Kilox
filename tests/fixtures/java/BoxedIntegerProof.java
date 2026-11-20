// SPDX-License-Identifier: GPL-3.0-only

public final class BoxedIntegerProof {
    private static Object payload;
    private static Integer[] aliases;
    private static NumberFormatException fault;

    public static int answer() {
        Integer minimum = Integer.valueOf("-80000000", 16);
        payload = minimum;
        aliases = new Integer[] {minimum, Integer.valueOf("-2147483648")};
        if (!invalid(null, 10) || !invalid("", 10) || !invalid("+1", 10)
                || !invalid("-", 10) || !invalid(" 1", 10) || !invalid("²", 10)
                || !invalid("2", 2) || !invalid("1", 37)
                || !invalid("-2147483649", 10) || !invalid("80000000", 16)) {
            return -1;
        }
        try {
            Integer.valueOf("2147483648");
            return -2;
        } catch (NumberFormatException expected) {
            fault = expected;
        }
        return verify();
    }

    private static boolean invalid(String input, int radix) {
        try {
            Integer.parseInt(input, radix);
            return false;
        } catch (NumberFormatException expected) {
            return true;
        }
    }

    private static int verify() {
        Integer minimum = (Integer) payload;
        Integer narrowed = new Integer(65534);
        if (minimum != aliases[0] || minimum == aliases[1] || !minimum.equals(aliases[1])
                || minimum.equals(null) || minimum.equals(new Long(-2147483648L))
                || minimum.intValue() != -2147483648 || minimum.longValue() != -2147483648L
                || minimum.doubleValue() != -2147483648.0
                || new Integer(2147483647).floatValue() != 2147483648.0f
                || minimum.hashCode() != -2147483648
                || narrowed.byteValue() != -2 || narrowed.shortValue() != -2
                || !minimum.toString().equals("-2147483648")
                || !Integer.toString(2147483647).equals("2147483647")
                || !Integer.toString(-255, 16).equals("-ff")
                || !Integer.toString(36, 37).equals("36")
                || !Integer.toBinaryString(-1).equals("11111111111111111111111111111111")
                || !Integer.toHexString(-1).equals("ffffffff")
                || !Integer.toOctalString(-1).equals("37777777777")
                || Integer.parseInt("2147483647") != 2147483647
                || Integer.parseInt("-2147483648") != -2147483648
                || Integer.parseInt("Z", 36) != 35 || Integer.parseInt("-0") != 0
                || fault == null) {
            return -3;
        }
        try {
            Integer missing = null;
            missing.intValue();
        } catch (NullPointerException expected) {
            return completed();
        }
        return -4;
    }

    private static int completed() {
        return 42;
    }
}
