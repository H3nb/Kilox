// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class Util3D {
    private Util3D() {}

    public static final int sqrt(int value) {
        return (int) Math.sqrt(Math.abs((double) value));
    }

    static double radians(int angle) { return (angle & 4095) * (Math.PI / 2048); }

    static int fixed(double value) { return (int) Math.floor(value * 4096 + 0.5); }

    public static final int sin(int angle) { return (int) Math.floor(Math.sin(radians(angle)) * 1024 + 0.5); }
    public static final int cos(int angle) { return sin(angle + 1024); }
}
