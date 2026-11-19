// SPDX-License-Identifier: GPL-3.0-only
// Original non-subclass caller for public/protected access mutations.
package org.j2mevm.protectedproof.other;

import org.j2mevm.protectedproof.ProtectedBase;

public final class UnrelatedProbe {
    public UnrelatedProbe() {
    }

    public static int unrelatedProbe() {
        return new ProtectedBase().publicProbe();
    }
}
