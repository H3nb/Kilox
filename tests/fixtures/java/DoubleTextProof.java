// SPDX-License-Identifier: GPL-3.0-only
// Original fixture for CLDC 1.1 scalar floating conversion contracts.
public final class DoubleTextProof {
    private static String formatted;
    private static String formattedFloat;
    private static Object parseFault;

    public DoubleTextProof() {
    }

    public static int observer() {
        if (formattedFloat == null && !floatText()) {
            return 0;
        }
        return formattedFloat != null && same(formattedFloat, "1.0000001") ? 17 : 0;
    }

    private static boolean same(String actual, String expected) {
        return expected.equals(actual);
    }

    private static boolean floatText() {
        float positiveZero = Float.intBitsToFloat(0x00000000);
        float negativeZero = Float.intBitsToFloat(0x80000000);
        float positiveInfinity = 1.0f / positiveZero;
        float negativeInfinity = 1.0f / negativeZero;
        float notANumber = positiveZero / positiveZero;
        float previousToOne = Float.intBitsToFloat(0x3f7fffff);
        float nextToOne = Float.intBitsToFloat(0x3f800001);
        float belowDecimalThreshold = Float.intBitsToFloat(0x3a83126e);
        float aboveScientificThreshold = Float.intBitsToFloat(0x4b189681);
        float minimumSubnormal = Float.intBitsToFloat(0x00000001);
        float evenLowerTie = 1.000000059604644775390625f;
        float evenUpperTie = 1.000000178813934326171875f;

        formattedFloat = Float.toString(nextToOne);
        return same(Float.toString(positiveZero), "0.0")
                && same(String.valueOf(negativeZero), "-0.0")
                && same(Float.toString(positiveInfinity), "Infinity")
                && same(String.valueOf(negativeInfinity), "-Infinity")
                && same(Float.toString(notANumber), "NaN")
                && same(Float.toString(0.001f), "0.001")
                && same(Float.toString(belowDecimalThreshold), "9.999999E-4")
                && same(String.valueOf(0.0001f), "1.0E-4")
                && same(Float.toString(9999999.0f), "9999999.0")
                && same(String.valueOf(10000000.0f), "1.0E7")
                && same(String.valueOf(aboveScientificThreshold), "1.0000001E7")
                && same(Float.toString(previousToOne), "0.99999994")
                && same(formattedFloat, "1.0000001")
                && same(Float.toString(minimumSubnormal), "1.4E-45")
                && same(Float.toString(Float.MAX_VALUE), "3.4028235E38")
                && Float.floatToIntBits(evenLowerTie) == 0x3f800000
                && Float.floatToIntBits(evenUpperTie) == 0x3f800002
                && same(Float.toString(evenLowerTie), "1.0")
                && same(String.valueOf(evenUpperTie), "1.0000002");
    }

    private static boolean bitConversions() {
        if (Float.floatToIntBits(Float.intBitsToFloat(0x00000001)) != 0x00000001
                || Float.floatToIntBits(Float.intBitsToFloat(0x3f800000)) != 0x3f800000
                || Float.floatToIntBits(Float.intBitsToFloat(0x7f800000)) != 0x7f800000
                || Float.floatToIntBits(Float.intBitsToFloat(0xff800000)) != 0xff800000
                || Float.floatToIntBits(Float.intBitsToFloat(0)) != 0
                || Float.floatToIntBits(Float.intBitsToFloat(0x80000000)) != 0x80000000
                || Float.floatToIntBits(Float.intBitsToFloat(0x7fc00001)) != 0x7fc00000
                || Float.floatToIntBits(Float.intBitsToFloat(0xff800001)) != 0x7fc00000) {
            return false;
        }
        return Double.doubleToLongBits(Double.longBitsToDouble(0x0000000000000001L))
                    == 0x0000000000000001L
                && Double.doubleToLongBits(Double.longBitsToDouble(0x3ff0000000000000L))
                    == 0x3ff0000000000000L
                && Double.doubleToLongBits(Double.longBitsToDouble(0x7ff0000000000000L))
                    == 0x7ff0000000000000L
                && Double.doubleToLongBits(Double.longBitsToDouble(0xfff0000000000000L))
                    == 0xfff0000000000000L
                && Double.doubleToLongBits(Double.longBitsToDouble(0L)) == 0L
                && Double.doubleToLongBits(Double.longBitsToDouble(0x8000000000000000L))
                    == 0x8000000000000000L
                && Double.doubleToLongBits(Double.longBitsToDouble(0x7ff8000000000001L))
                    == 0x7ff8000000000000L
                && Double.doubleToLongBits(Double.longBitsToDouble(0xfff0000000000001L))
                    == 0x7ff8000000000000L;
    }

    public static int bitAnswer() {
        return bitConversions() ? 42 : 0;
    }

    public static int answer() {
        if (bitAnswer() != 42 || !floatText()) {
            return 0;
        }
        double signed = Double.parseDouble("-12.5");
        double dottedExponent = Double.parseDouble("  +.5e+2D  ");
        double suffix = Double.parseDouble("6.25f");
        double trailingPoint = Double.parseDouble("5.");
        if (signed != -12.5d || dottedExponent != 50.0d
                || suffix != 6.25d || trailingPoint != 5.0d) {
            return 0;
        }

        double positiveZero = Double.parseDouble("0.0");
        double negativeZero = Double.parseDouble("-0.0");
        double one = Double.parseDouble("1.0");
        double positiveInfinity = one / positiveZero;
        double maximumFinite = Double.parseDouble("1.7976931348623157E308");
        double overflow = Double.parseDouble("1.7976931348623159E308");
        double minimumSubnormal = Double.parseDouble("4.9E-324");
        double positiveUnderflow = Double.parseDouble("1.0E-324");
        double negativeUnderflow = Double.parseDouble("-1.0E-324");
        if (positiveZero != negativeZero
                || !(one / negativeZero < positiveZero)
                || !(maximumFinite < positiveInfinity)
                || overflow != positiveInfinity
                || !(minimumSubnormal > positiveZero)
                || positiveUnderflow != positiveZero
                || negativeUnderflow != negativeZero
                || !(one / negativeUnderflow < positiveZero)) {
            return 0;
        }

        double negativeInfinity = -positiveInfinity;
        double notANumber = positiveZero / positiveZero;
        formatted = Double.toString(maximumFinite);
        if (!same(formatted, "1.7976931348623157E308")
                || !same(Double.toString(minimumSubnormal), "4.9E-324")
                || !same(Double.toString(12.5d), "12.5")
                || !same(Double.toString(0.001d), "0.001")
                || !same(Double.toString(0.0001d), "1.0E-4")
                || !same(Double.toString(9999999.0d), "9999999.0")
                || !same(Double.toString(10000000.0d), "1.0E7")
                || !same(Double.toString(positiveZero), "0.0")
                || !same(Double.toString(negativeZero), "-0.0")
                || !same(Double.toString(notANumber), "NaN")
                || !same(Double.toString(positiveInfinity), "Infinity")
                || !same(Double.toString(negativeInfinity), "-Infinity")) {
            return 0;
        }

        int caught = 0;
        try {
            Double.parseDouble("12x");
        } catch (NumberFormatException expected) {
            parseFault = expected;
            caught++;
        }
        if (caught != 1) {
            return 0;
        }
        try {
            Double.parseDouble(null);
        } catch (NullPointerException expected) {
            caught++;
        }
        if (caught != 2) {
            return 0;
        }
        return 42;
    }
}
