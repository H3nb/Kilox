// SPDX-License-Identifier: GPL-3.0-only
package org.j2mevm.packageproof;

public class PackageBase {
    private int value;

    public PackageBase() { this(7); }
    public PackageBase(long value) { this((int) value); }
    PackageBase(int value) { this.value = value; }
    private PackageBase(boolean ignored) { this(3); }

    int score() { return value; }
    final int sealed() { return 2; }
    static int staticProbe() { return 4; }
    static int privateFactory() { return new PackageBase(false).score(); }

    public int publicProbe() { return 6; }
    public static int publicStatic() { return 6; }
}
