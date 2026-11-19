// SPDX-License-Identifier: GPL-3.0-only
// Original same-runtime-package protected access fixture.
package org.j2mevm.protectedproof;

public final class ProtectedPeer {
    public ProtectedPeer() {
    }

    public static int callProtected(ProtectedBase receiver, int value) {
        return receiver.protectedValue(value);
    }

    public static int callProtectedStatic(int value) {
        return ProtectedBase.protectedStaticValue(value);
    }
}
