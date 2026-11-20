// SPDX-License-Identifier: GPL-3.0-only

public final class ObjectMethodsProof {
    public static int answer() {
        PlainKey first = new PlainKey();
        Object asObject = first;
        Object second = new PlainKey();
        if (!first.equals(first) || asObject.equals(second) || asObject.equals(null)
                || asObject.hashCode() != System.identityHashCode(first)) {
            return -1;
        }

        Object[] array = new String[1];
        Object otherArray = new String[1];
        if (!array.equals(array) || array.equals(otherArray)
                || array.hashCode() != System.identityHashCode(array)) {
            return -2;
        }
        int[][] nested = new int[1][1];
        if (!nested.equals(nested) || nested.equals(new int[1][1])) {
            return -3;
        }

        Object a = new ValueKey(42);
        Object b = new ValueKey(42);
        Object c = new ValueKey(17);
        if (a == b || !a.equals(b) || a.equals(c) || a.hashCode() != b.hashCode()) {
            return -4;
        }
        if (!((ValueKey) a).isIdentical(a) || ((ValueKey) a).isIdentical(b)
                || ((ValueKey) a).identityHash() != System.identityHashCode(a)) {
            return -5;
        }

        Object text = new String(new char[] {'x', 'y'});
        Object textLiteral = "xy";
        if (text == textLiteral || !text.equals(textLiteral)
                || text.hashCode() != textLiteral.hashCode() || text.equals(c)) {
            return -6;
        }

        Object integer = new Integer(-3);
        Object wide = new Long(-3L);
        if (integer.equals(wide) || !integer.equals(new Integer(-3))
                || !wide.equals(new Long(-3L)) || integer.hashCode() != -3
                || wide.hashCode() != 2) {
            return -7;
        }

        try {
            Object absent = null;
            return absent.hashCode();
        } catch (NullPointerException expected) {
            return 42;
        }
    }

    public static int idle() {
        return 17;
    }
}

final class PlainKey {
}

final class ValueKey {
    private final int value;

    ValueKey(int value) {
        this.value = value;
    }

    public boolean equals(Object other) {
        return other instanceof ValueKey && value == ((ValueKey) other).value;
    }

    public int hashCode() {
        return value * 31;
    }

    boolean isIdentical(Object other) {
        return super.equals(other);
    }

    int identityHash() {
        return super.hashCode();
    }
}
