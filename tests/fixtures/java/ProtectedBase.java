// SPDX-License-Identifier: GPL-3.0-only
// Original declaring class for protected invocation fixtures.
package org.j2mevm.protectedproof;

public class ProtectedBase {
    public ProtectedBase() {
    }

    protected int protectedValue(int value) {
        return value + 1;
    }

    protected static int protectedStaticValue(int value) {
        return value + 2;
    }

    public int publicProbe() {
        return 42;
    }

    public int ownProtectedCalls(int value) {
        return protectedValue(value) + protectedStaticValue(value);
    }
}
