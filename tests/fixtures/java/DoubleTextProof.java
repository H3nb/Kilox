// SPDX-License-Identifier: GPL-3.0-only
// Original fixture for the CLDC 1.1 Double string conversion contract.
public final class DoubleTextProof {
    private static String formatted;
    private static Object parseFault;

    public DoubleTextProof() {
    }

    public static int observer() {
        return 17;
    }

    private static boolean same(String actual, String expected) {
        return expected.equals(actual);
    }

    public static int answer() {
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
