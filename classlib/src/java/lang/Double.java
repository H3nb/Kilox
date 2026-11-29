// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room CLDC 1.1 Double wrapper. */
public final class Double {
    public static final double POSITIVE_INFINITY = 1.0 / 0.0;
    public static final double NEGATIVE_INFINITY = -1.0 / 0.0;
    public static final double NaN = 0.0d / 0.0;
    public static final double MAX_VALUE = 1.7976931348623157e+308;
    public static final double MIN_VALUE = 4.9e-324;

    private final double value;

    public Double(double value) {
        this.value = value;
    }

    public static String toString(double d) {
        // Lowered directly to Op::DoubleText by the VM bytecode preparer.
        return "";
    }

    public static Double valueOf(String s) throws NumberFormatException {
        return new Double(parseDouble(s));
    }

    public static double parseDouble(String s) throws NumberFormatException {
        // Lowered directly to Op::DoubleText by the VM bytecode preparer.
        return 0.0;
    }

    public static boolean isNaN(double v) {
        return v != v;
    }

    public static boolean isInfinite(double v) {
        return (v == POSITIVE_INFINITY) || (v == NEGATIVE_INFINITY);
    }

    public boolean isNaN() {
        return isNaN(this.value);
    }

    public boolean isInfinite() {
        return isInfinite(this.value);
    }

    public String toString() {
        return toString(this.value);
    }

    public byte byteValue() {
        return (byte) this.value;
    }

    public short shortValue() {
        return (short) this.value;
    }

    public int intValue() {
        return (int) this.value;
    }

    public long longValue() {
        return (long) this.value;
    }

    public float floatValue() {
        return (float) this.value;
    }

    public double doubleValue() {
        return this.value;
    }

    public int hashCode() {
        long bits = doubleToLongBits(this.value);
        return (int) (bits ^ (bits >>> 32));
    }

    public boolean equals(Object obj) {
        return (obj instanceof Double)
                && (doubleToLongBits(((Double) obj).value) == doubleToLongBits(this.value));
    }

    public static long doubleToLongBits(double value) {
        // Lowered directly to Op::ScalarBits by the VM bytecode preparer.
        return 0L;
    }

    public static double longBitsToDouble(long bits) {
        // Lowered directly to Op::ScalarBits by the VM bytecode preparer.
        return 0.0;
    }
}
