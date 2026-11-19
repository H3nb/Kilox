// SPDX-License-Identifier: GPL-3.0-only
// Original JVM protected method access and dispatch fixture.
package org.j2mevm.protectedproof;

import org.j2mevm.protectedproof.other.ProtectedChild;
import org.j2mevm.protectedproof.other.UnrelatedProbe;

public final class ProtectedAccessProof {
    public ProtectedAccessProof() {
    }

    public static int answer() {
        ProtectedBase base = new ProtectedBase();
        int ownCalls = base.ownProtectedCalls(10);
        int peerCalls = ProtectedPeer.callProtected(base, 10)
                + ProtectedPeer.callProtectedStatic(10);

        ProtectedChild child = new ProtectedChild();
        int inheritedOnThis = child.inheritedOnThis(10);
        int inheritedOnChild = child.inheritedOnChild(child, 10);
        int superCall = child.superProtectedValue(10);
        int polymorphic = ProtectedPeer.callProtected(child, 10);

        if (base.publicProbe() == 42 && ownCalls == 23 && peerCalls == 23
                && inheritedOnThis == 20 && inheritedOnChild == 20
                && superCall == 11 && polymorphic == 20
                && ProtectedChild.receiverProbe() == 42
                && UnrelatedProbe.unrelatedProbe() == 42) {
            return 42;
        }
        return 0;
    }
}
