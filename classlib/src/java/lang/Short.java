// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room CLDC 1.1 Short wrapper. */
public final class Short {
    public static final short MIN_VALUE = -32768;
    public static final short MAX_VALUE = 32767;

    private final short value;

    public Short(short value) {
        this.value = value;
    }

    public short shortValue() {
        return this.value;
    }

    public int hashCode() {
        return (int) this.value;
    }

    public boolean equals(Object obj) {
        return (obj instanceof Short) && ((Short) obj).value == this.value;
    }

    public String toString() {
        return Integer.toString((int) this.value);
    }

    public static short parseShort(String s) {
        return parseShort(s, 10);
    }

    public static short parseShort(String s, int radix) {
        int val = Integer.parseInt(s, radix);
        if (val < MIN_VALUE || val > MAX_VALUE) {
            throw new NumberFormatException();
        }
        return (short) val;
    }
}
