// SPDX-License-Identifier: GPL-3.0-only
import java.util.Vector;

public final class VectorSearchProof {
    private static Vector shared;
    private static int ready;

    public static int answer() {
        Vector vector = new Vector();
        SearchKey first = new SearchKey(42);
        SearchKey last = new SearchKey(42);
        SearchKey key = new SearchKey(42);
        vector.addElement(first);
        vector.addElement(null);
        vector.addElement(last);

        if (!vector.contains(key) || vector.indexOf(key) != 0 || vector.indexOf(key, 1) != 2
                || vector.lastIndexOf(key) != 2 || vector.lastIndexOf(key, 1) != 0
                || vector.lastIndexOf(key, 0) != 0 || vector.indexOf(key, 3) != -1
                || vector.lastIndexOf(key, -1) != -1) {
            return -1;
        }
        if (!vector.removeElement(key) || vector.size() != 2
                || vector.firstElement() != null || vector.lastElement() != last
                || !vector.removeElement(null) || vector.firstElement() != last) {
            return -2;
        }
        vector.addElement(new String(new char[] {'o', 'k'}));
        if (vector.indexOf("ok") != 1 || vector.contains(new SearchKey(43))) {
            return -3;
        }

        try {
            vector.lastIndexOf(key, 2);
            return -4;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            vector.indexOf(key, -1);
            return -5;
        } catch (ArrayIndexOutOfBoundsException expected) {
        }
        try {
            vector.removeElement(new SearchKey(-7));
            return -6;
        } catch (NumberFormatException expected) {
        }

        key.target = vector;
        if (vector.removeElement(key) || vector.size() != 2
                || ((SearchKey) vector.firstElement()).value != 100) {
            return -7;
        }
        shared = vector;
        ready = 1;
        return 42;
    }

    public static int checkMonitorAfterThrow() {
        while (ready == 0) {
            Thread.yield();
        }
        return shared.size();
    }
}

final class SearchKey {
    final int value;
    Vector target;

    SearchKey(int value) {
        this.value = value;
    }

    public boolean equals(Object other) {
        if (value == -7) {
            throw new NumberFormatException();
        }
        if (!(other instanceof SearchKey)) {
            return false;
        }
        boolean match = value == ((SearchKey) other).value;
        if (match && target != null) {
            target.setElementAt(new SearchKey(100), 0);
        }
        return match;
    }

    public int hashCode() {
        return value;
    }
}
