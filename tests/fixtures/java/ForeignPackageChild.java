// SPDX-License-Identifier: GPL-3.0-only
package org.j2mevm.packageproof.other;
import org.j2mevm.packageproof.PackageBase;

public final class ForeignPackageChild extends PackageBase {
    public int score() { return 9; }
    public int sealed() { return 99; }

    public static int instanceProbe() { return new PackageBase().publicProbe(); }
    public static int staticProbe() { return PackageBase.publicStatic(); }
    public static int constructorProbe() {
        return new PackageBase(5L).publicProbe();
    }
}
