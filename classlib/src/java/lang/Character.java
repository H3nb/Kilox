// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Clean-room CLDC 1.1 Character wrapper and ASCII/Latin-1 helpers. */
public final class Character {
    public static final char MIN_VALUE = '\u0000';
    public static final char MAX_VALUE = '\uffff';
    public static final int MIN_RADIX = 2;
    public static final int MAX_RADIX = 36;

    private final char value;

    public Character(char value) {
        this.value = value;
    }

    public char charValue() {
        return this.value;
    }

    public int hashCode() {
        return (int) this.value;
    }

    public boolean equals(Object obj) {
        return (obj instanceof Character) && ((Character) obj).value == this.value;
    }

    public String toString() {
        StringBuffer sb = new StringBuffer(1);
        sb.append(this.value);
        return sb.toString();
    }

    public static boolean isDigit(char ch) {
        return ch >= '0' && ch <= '9';
    }

    public static boolean isLowerCase(char ch) {
        return (ch >= 'a' && ch <= 'z')
                || (ch >= '\u00df' && ch <= '\u00f6')
                || (ch >= '\u00f8' && ch <= '\u00ff');
    }

    public static boolean isUpperCase(char ch) {
        return (ch >= 'A' && ch <= 'Z')
                || (ch >= '\u00c0' && ch <= '\u00d6')
                || (ch >= '\u00d8' && ch <= '\u00de');
    }

    public static char toLowerCase(char ch) {
        if ((ch >= 'A' && ch <= 'Z')
                || (ch >= '\u00c0' && ch <= '\u00d6')
                || (ch >= '\u00d8' && ch <= '\u00de')) {
            return (char) (ch + 32);
        }
        return ch;
    }

    public static char toUpperCase(char ch) {
        if ((ch >= 'a' && ch <= 'z')
                || (ch >= '\u00e0' && ch <= '\u00f6')
                || (ch >= '\u00f8' && ch <= '\u00fe')) {
            return (char) (ch - 32);
        }
        return ch;
    }

    public static int digit(char ch, int radix) {
        if (radix < MIN_RADIX || radix > MAX_RADIX) {
            return -1;
        }
        int val = -1;
        if (ch >= '0' && ch <= '9') {
            val = ch - '0';
        } else if (ch >= 'a' && ch <= 'z') {
            val = 10 + (ch - 'a');
        } else if (ch >= 'A' && ch <= 'Z') {
            val = 10 + (ch - 'A');
        }
        return val < radix ? val : -1;
    }
}
