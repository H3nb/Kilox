// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

public class Vector3D {
    public int x, y, z;

    public Vector3D() {}
    public Vector3D(Vector3D vector) { set(vector); }
    public Vector3D(int x, int y, int z) { set(x, y, z); }

    public final int getX() { return x; }
    public final int getY() { return y; }
    public final int getZ() { return z; }
    public final void setX(int x) { this.x = x; }
    public final void setY(int y) { this.y = y; }
    public final void setZ(int z) { this.z = z; }
    public final void set(Vector3D vector) { set(vector.x, vector.y, vector.z); }
    public final void set(int x, int y, int z) { this.x = x; this.y = y; this.z = z; }

    public final void unit() {
        double length = length(x, y, z);
        if (length != 0) set(Util3D.fixed(x / length), Util3D.fixed(y / length), Util3D.fixed(z / length));
    }

    static double length(double x, double y, double z) { return Math.sqrt(x * x + y * y + z * z); }

    public final int innerProduct(Vector3D vector) { return innerProduct(this, vector); }
    public static final int innerProduct(Vector3D a, Vector3D b) {
        return dot(a.x, a.y, a.z, b.x, b.y, b.z);
    }

    static int dot(int ax, int ay, int az, int bx, int by, int bz) {
        return (int) (((long) ax * bx + (long) ay * by + (long) az * bz) >> 12);
    }

    public final void outerProduct(Vector3D vector) { set(outerProduct(this, vector)); }
    public static final Vector3D outerProduct(Vector3D a, Vector3D b) {
        return new Vector3D(cross(a.y, a.z, b.y, b.z), cross(a.z, a.x, b.z, b.x),
                cross(a.x, a.y, b.x, b.y));
    }

    private static int cross(int a, int b, int c, int d) {
        return (int) (((long) a * d - (long) b * c) >> 12);
    }
}
