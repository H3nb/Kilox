// SPDX-License-Identifier: GPL-3.0-only
// Original cross-package subclass protected access fixture.
package org.j2mevm.protectedproof.other;

import org.j2mevm.protectedproof.ProtectedBase;

public class ProtectedChild extends ProtectedBase {
    public ProtectedChild() {
    }

    protected int protectedValue(int value) {
        return value + 10;
    }

    public int inheritedOnThis(int value) {
        return protectedValue(value);
    }

    public int inheritedOnChild(ProtectedChild receiver, int value) {
        return receiver.protectedValue(value);
    }

    public int superProtectedValue(int value) {
        return super.protectedValue(value);
    }

    public static int receiverProbe() {
        ProtectedBase receiver = new ProtectedBase();
        return receiver.publicProbe();
    }
}
