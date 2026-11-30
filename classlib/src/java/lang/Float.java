// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room CLDC 1.1 Float wrapper. */
public final class Float {
    public static final float POSITIVE_INFINITY = 1.0f / 0.0f;
    public static final float NEGATIVE_INFINITY = -1.0f / 0.0f;
    public static final float NaN = 0.0f / 0.0f;
    public static final float MAX_VALUE = 3.4028235e+38f;
    public static final float MIN_VALUE = 1.4e-45f;

    private final float value;

    public Float(float value) {
        this.value = value;
    }

    public Float(double value) {
        this.value = (float) value;
    }

    public static String toString(float f) {
        // Lowered directly to Op::FloatText by the VM bytecode preparer.
        return "";
    }

    public static Float valueOf(String s) throws NumberFormatException {
        return new Float(parseFloat(s));
    }

    public static float parseFloat(String s) throws NumberFormatException {
        return nativeParseFloat(s);
    }

    private static native float nativeParseFloat(String s);

    public static boolean isNaN(float v) {
        return v != v;
    }

    public static boolean isInfinite(float v) {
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
        return this.value;
    }

    public double doubleValue() {
        return (double) this.value;
    }

    public int hashCode() {
        return floatToIntBits(this.value);
    }

    public boolean equals(Object obj) {
        return (obj instanceof Float)
                && (floatToIntBits(((Float) obj).value) == floatToIntBits(this.value));
    }

    public static int floatToIntBits(float value) {
        // Lowered directly to Op::ScalarBits by the VM bytecode preparer.
        return 0;
    }

    public static float intBitsToFloat(int bits) {
        // Lowered directly to Op::ScalarBits by the VM bytecode preparer.
        return 0.0f;
    }
}
