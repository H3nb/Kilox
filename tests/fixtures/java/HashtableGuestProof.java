// SPDX-License-Identifier: GPL-3.0-only
import java.util.Hashtable;

public final class HashtableGuestProof {
    static int hashes;
    static int comparisons;
    static Hashtable clearDuringCompare;

    private HashtableGuestProof() {}

    public static int answer() {
        Hashtable table = new CountingHashtable();
        HashtableGuestKey first = new HashtableGuestKey(17);
        HashtableGuestKey equalFirst = new HashtableGuestKey(17);
        HashtableGuestKey second = new HashtableGuestKey(29);
        HashtableGuestKey absent = new HashtableGuestKey(91);
        Object firstValue = new Object();
        Object secondValue = new Object();
        Object replacement = new Object();

        if (!table.isEmpty() || table.size() != 0
                || table.get(absent) != null || table.containsKey(absent)) {
            return -1;
        }
        if (table.put(first, firstValue) != null
                || table.put(second, secondValue) != null || table.size() != 2) {
            return -2;
        }
        if (!table.containsKey(equalFirst) || table.get(equalFirst) != firstValue
                || table.get(second) != secondValue || table.get(absent) != null
                || hashes == 0 || comparisons == 0 || CountingHashtable.rehashes != 1) {
            return -3;
        }
        if (table.put(equalFirst, replacement) != firstValue
                || table.size() != 2 || table.get(first) != replacement) {
            return -4;
        }
        if (table.remove(absent) != null || table.remove(equalFirst) != replacement
                || table.containsKey(first) || table.get(second) != secondValue
                || table.size() != 1) {
            return -5;
        }
        table.clear();
        return table.isEmpty() && table.size() == 0 && table.get(second) == null ? 42 : -6;
    }

    public static int reentrantLookup() {
        Hashtable table = new Hashtable();
        table.put(new HashtableGuestKey(17), new Object());
        clearDuringCompare = table;
        Object result = table.get(new HashtableGuestKey(17));
        return result == null && table.size() == 0 && clearDuringCompare == null ? 42 : -1;
    }

    public static int idle() {
        return 0;
    }

    public static int invalidArguments() {
        Object value = new Object();
        try {
            new Hashtable(-1);
            return -1;
        } catch (IllegalArgumentException expected) {
            Hashtable table = new Hashtable();
            try {
                table.put(null, value);
                return -2;
            } catch (NullPointerException nullKey) {
                try {
                    table.put("present", null);
                    return -3;
                } catch (NullPointerException nullValue) {
                    return table.isEmpty() ? 42 : -4;
                }
            }
        }
    }
}

final class HashtableGuestKey {
    private final int id;

    HashtableGuestKey(int id) {
        this.id = id;
    }

    public int hashCode() {
        HashtableGuestProof.hashes++;
        return -3;
    }

    public boolean equals(Object value) {
        HashtableGuestProof.comparisons++;
        Hashtable table = HashtableGuestProof.clearDuringCompare;
        if (table != null) {
            HashtableGuestProof.clearDuringCompare = null;
            table.clear();
        }
        return value instanceof HashtableGuestKey && ((HashtableGuestKey) value).id == id;
    }
}

final class CountingHashtable extends Hashtable {
    static int rehashes;

    CountingHashtable() {
        super(1);
    }

    protected void rehash() {
        rehashes++;
        super.rehash();
    }
}
