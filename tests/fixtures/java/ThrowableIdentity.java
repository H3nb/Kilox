// SPDX-License-Identifier: GPL-3.0-only
// Original WP02-W11 diagnostic fixture: Throwable identity only.
public final class ThrowableIdentity {
    public static int evaluate() {
        Object first = makeThrowable();
        Object alias = echo(first);
        Object second = makeThrowable();
        Object none = echo(null);

        if (first != alias) return 1;
        if (first == second) return 2;
        if (none == first) return 3;
        if (none == second) return 4;
        if (none != null) return 5;
        return 0;
    }

    private static Object makeThrowable() {
        return new Throwable();
    }

    private static Object echo(Object value) {
        return value;
    }
}
