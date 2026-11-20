// SPDX-License-Identifier: GPL-3.0-only
import java.util.Enumeration;
import java.util.NoSuchElementException;

public final class EnumerationProof implements Enumeration {
    private static Enumeration values;
    private static Object first;
    private static NoSuchElementException exhausted;
    private int cursor;

    public boolean hasMoreElements() {
        return cursor < 2;
    }

    public Object nextElement() {
        if (cursor == 0) {
            cursor++;
            return first;
        }
        if (cursor == 1) {
            cursor++;
            return null;
        }
        throw new NoSuchElementException("exhausted");
    }

    public static int answer() {
        first = new Object();
        values = new EnumerationProof();
        if (!values.hasMoreElements() || values.nextElement() != first) return -1;
        if (!values.hasMoreElements() || values.nextElement() != null) return -2;
        try {
            values.nextElement();
            return -3;
        } catch (NoSuchElementException fault) {
            exhausted = fault;
        }
        return afterCheckpoint();
    }

    private static int afterCheckpoint() {
        if (values.hasMoreElements() || exhausted.getMessage() != "exhausted") return -4;
        if (new NoSuchElementException().getMessage() != null) return -5;
        return 42;
    }
}
