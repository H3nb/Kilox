// SPDX-License-Identifier: GPL-3.0-only
package org.j2mevm.packageproof;
import org.j2mevm.packageproof.other.ForeignPackageChild;

public final class PackageAccessProof {
    public static int answer() {
        PackageBase ordinary = new PackageBase(5);
        PackageBase local = new PackageChild();
        ForeignPackageChild unrelatedMethod = new ForeignPackageChild();
        PackageBase foreign = unrelatedMethod;
        PackageTask task = new PackageTaskImpl();
        return ordinary.score() + local.score() + foreign.score() + unrelatedMethod.score()
                + foreign.sealed() + PackageBase.staticProbe() + PackageBase.privateFactory()
                + task.read();
    }
}

final class PackageChild extends PackageBase {
    protected int score() { return super.score() + 1; }
}

abstract class PackageTask {
    abstract int read();
}

final class PackageTaskImpl extends PackageTask {
    int read() { return 4; }
}
