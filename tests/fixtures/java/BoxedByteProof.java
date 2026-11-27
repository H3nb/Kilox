// SPDX-License-Identifier: GPL-3.0-only

public final class BoxedByteProof {
    private static Object payload;
    private static Byte[] aliases;
    private static NumberFormatException fault;

    public static int answer() {
        Byte minimum = new Byte((byte) -128);
        payload = minimum;
        aliases = new Byte[] {minimum, new Byte(Byte.parseByte("-128"))};
        if (!invalid(null, 10) || !invalid("", 10) || !invalid("+1", 10)
                || !invalid("-", 10) || !invalid(" 1", 10) || !invalid("²", 10)
                || !invalid("2", 2) || !invalid("1", 37)
                || !invalid("128", 10) || !invalid("-129", 10)
                || !invalid("80", 16)) {
            return -1;
        }
        try {
            Byte.parseByte("128");
            return -2;
        } catch (NumberFormatException expected) {
            fault = expected;
        }
        return verify();
    }

    private static boolean invalid(String input, int radix) {
        try {
            Byte.parseByte(input, radix);
            return false;
        } catch (NumberFormatException expected) {
            return true;
        }
    }

    private static int verify() {
        Byte minimum = (Byte) payload;
        Byte maximum = new Byte((byte) 127);
        if (minimum != aliases[0] || minimum == aliases[1] || !minimum.equals(aliases[1])
                || minimum.equals(null) || minimum.equals(new Integer(-128))
                || minimum.byteValue() != -128 || maximum.byteValue() != 127
                || minimum.hashCode() != -128 || maximum.hashCode() != 127
                || !minimum.toString().equals("-128") || !maximum.toString().equals("127")
                || Byte.MIN_VALUE != -128 || Byte.MAX_VALUE != 127
                || Byte.parseByte("-128") != -128 || Byte.parseByte("127") != 127
                || Byte.parseByte("-80", 16) != -128 || Byte.parseByte("7f", 16) != 127
                || Byte.parseByte("-0") != 0 || fault == null) {
            return -3;
        }
        try {
            Byte missing = null;
            missing.byteValue();
        } catch (NullPointerException expected) {
            return completed();
        }
        return -4;
    }

    private static int completed() {
        return 42;
    }
}
